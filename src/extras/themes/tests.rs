//! Theme packages: the zip reader, the manifest checks with their JSON paths, the fallback to the last good version, hot
//! reload of a development folder, installing from a staged download, and `--lint-ui`.
use super::*;
use crate::extras::plugin_repo::store::Installed;
use serde_json::json;

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("webox-themes-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn png() -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    image::RgbaImage::new(4, 3).write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}

/// A layout that moves the rail to the right: the built-in one with `"dock": "right"` for the rail.
fn layout() -> String { crate::ui::layout::DEFAULT_LAYOUT.replacen("\"dock\": \"left\"", "\"dock\": \"right\"", 1) }

fn manifest(id: &str, extra: serde_json::Value) -> String {
    let mut m = json!({ "schema": "webox-ui/1", "id": id, "name": "Nord", "version": "1.0.0", "layout": "layout.json",
        "tokens": { "text-primary": "#ECEFF4" },
        "values": { "card.radius": 14, "chat_header.call_button.background": "#A3BE8C" },
        "light": { "tokens": { "text-primary": "#2E3440" } },
        "images": { "preview": "images/preview.png" } });
    for (k, v) in extra.as_object().unwrap() { m[k] = v.clone(); }
    m.to_string()
}

fn write_dir(d: &Path, manifest: &str) {
    std::fs::create_dir_all(d.join("images")).unwrap();
    std::fs::write(d.join(package::MANIFEST), manifest).unwrap();
    std::fs::write(d.join("layout.json"), layout()).unwrap();
    std::fs::write(d.join("images/preview.png"), png()).unwrap();
}

#[test]
fn zip_round_trip_and_unsafe_names() {
    let z = zip::write(&[("webox-ui.json", b"{}"), ("images/a.png", b"xyz")]);
    let m = zip::read(&z).unwrap();
    assert_eq!(m["images/a.png"], b"xyz");
    assert_eq!(m.len(), 2);
    for bad in ["../evil", "/abs", "a\\b", "c:/x", "a//b", "./a"] {
        assert!(!zip::safe_path(bad), "{bad}");
        assert!(zip::read(&zip::write(&[(bad, b"x")])).is_err(), "{bad}");
    }
    assert!(zip::read(b"PK not a zip").is_err());
}

#[test]
fn a_good_package_loads_with_its_modes() {
    let d = tmp("good");
    write_dir(&d, &manifest("dev.example.nord", json!({ "fonts": { "body": "../../../assets/fonts/selawk.ttf" } })));
    // The font path above leaves the package: refused.
    let (p, f) = package::load(&Source::Dir(d.clone()));
    assert!(p.is_none() && f.iter().any(|f| f.error && f.path == "fonts.body"), "{f:?}");
    std::fs::create_dir_all(d.join("fonts")).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/selawk.ttf"), d.join("fonts/body.ttf")).unwrap();
    write_dir(&d, &manifest("dev.example.nord", json!({ "fonts": { "body": "fonts/body.ttf" } })));
    let (p, f) = package::load(&Source::Dir(d));
    assert!(f.is_empty(), "{f:?}");
    let p = p.unwrap();
    assert_eq!(p.dark.tokens, vec![("text-primary", package::colour("#ECEFF4").unwrap())]);
    assert_eq!(p.light.tokens, vec![("text-primary", package::colour("#2E3440").unwrap())]);
    assert_eq!(p.light.values.len(), 2, "the top level applies to both modes");
    assert!(p.layout.is_some() && p.fonts[0].is_some() && p.fonts[1].is_none());
    assert!(matches!(p.image("preview"), Some(Image::Bundled(_))));
}

#[test]
fn findings_name_file_and_json_path() {
    let d = tmp("bad");
    write_dir(&d, &manifest("dev.example.bad", json!({
        "colour": 1,
        "tokens": { "text-primary": "blue", "no-such-token": "#FFFFFF" },
        "values": { "font.nope": 3, "card.radius": "#FFFFFF" },
        "fonts": { "body": "https://example.com/inter.ttf" },
        "images": { "a": "http://example.com/a.png", "b": "https://user:pw@example.com/b.png", "c": "https://example.com/{me}.png", "d": "https://example.com/d.png" },
        "minWebox": "999.0.0" })));
    std::fs::write(d.join("layout.json"), layout().replacen("\"slot\": \"rail\"", "\"slot\": \"raill\"", 1)).unwrap();
    let (p, f) = package::load(&Source::Dir(d.clone()));
    assert!(p.is_none());
    let has = |error: bool, file: &str, path: &str| f.iter().any(|x| x.error == error && x.file == file && x.path == path);
    for path in ["colour", "tokens.text-primary", "values.font.nope", "values.card.radius", "fonts.body", "images.a", "images.b", "images.c", "minWebox"] {
        assert!(has(true, package::MANIFEST, path), "{path}: {f:?}");
    }
    assert!(has(false, package::MANIFEST, "tokens.no-such-token"), "an unknown core token is a warning");
    assert!(!f.iter().any(|x| x.path == "images.d"), "a static https image is fine");
    assert!(has(true, "layout.json", "surfaces.main.rest.child.slot"), "the layout validator's path: {f:?}");
    assert!(f.iter().find(|x| x.path == "tokens.text-primary").unwrap().to_string().starts_with("error: webox-ui.json: tokens.text-primary: "));
    // Broken JSON: line and column.
    std::fs::write(d.join(package::MANIFEST), "{ \"schema\": ").unwrap();
    let (_, f) = package::load(&Source::Dir(d));
    assert!(f[0].error && f[0].file == package::MANIFEST && f[0].path.contains(' '), "line and column: {f:?}");
}

#[test]
fn a_broken_version_keeps_the_last_good_one_and_reloads_on_change() {
    let d = tmp("dev");
    let dev = d.join("nord");
    write_dir(&dev, &manifest("dev.example.nord", json!({})));
    let mut t = Themes::new(&d, &d.join("plugins"), false);
    let id = t.set_dev(Some(dev.clone()), None).unwrap();
    assert_eq!(id, "dev.example.nord");
    t.select(Some(&id)).unwrap();
    assert!(t.active_pkg().is_some());
    let gen = t.gen;
    // An edit that breaks it: the window is told, the last good version stays applied.
    std::fs::write(dev.join("layout.json"), "{").unwrap();
    t.watch = Some((Arc::new(AtomicBool::new(true)), Arc::new(AtomicBool::new(false))));
    assert_eq!(t.tick().as_deref(), Some("dev.example.nord"));
    assert!(t.active_pkg().is_some_and(|p| p.layout.is_some()));
    assert!(t.entries[&id].findings.iter().any(|f| f.error && f.file == "layout.json"));
    assert!(t.gen > gen);
    // Fixed again, with a new name: applied.
    write_dir(&dev, &manifest("dev.example.nord", json!({ "name": "Nord 2" })));
    t.watch.as_ref().unwrap().0.store(true, Ordering::Relaxed);
    assert_eq!(t.tick(), None);
    assert_eq!(t.active_pkg().unwrap().name, "Nord 2");
    assert_eq!(t.tick(), None, "nothing changed");
    // A package that never loaded is not applied: the built-in look.
    let mut t = Themes::new(&d, &d.join("plugins"), false);
    std::fs::write(dev.join("layout.json"), "{").unwrap();
    let id = t.set_dev(Some(dev), None).unwrap();
    assert_eq!(t.select(Some(&id)), Err(id));
    assert!(t.active.is_none() && t.active_pkg().is_none());
}

#[test]
fn install_checks_the_package_and_uninstall_removes_it() {
    let d = tmp("install");
    let mut t = Themes::new(&d, &d.join("plugins"), false);
    let files = |id: &str| zip::write(&[(package::MANIFEST, manifest(id, json!({})).as_bytes()), ("layout.json", layout().as_bytes()), ("images/preview.png", &png())]);
    let stage = |z: &[u8], id: &str| {
        let s = store::stage_dir(&t_root(&d), id).unwrap().join("theme.zip");
        std::fs::write(&s, z).unwrap();
        let sha = net::hex(&<sha2::Sha256 as sha2::Digest>::digest(z));
        (Installed { pkg: id.into(), name: "Nord".into(), version: "1.0.0".into(), file: "theme.zip".into(), sha256: sha, repo: "https://example.com/i.json".into() }, s)
    };
    // The manifest's id must be the repository's package id.
    let (i, s) = stage(&files("dev.example.other"), "dev.example.nord");
    assert!(t.install(i, &s).is_err() && !s.exists());
    // A package with an error is refused.
    let broken = zip::write(&[(package::MANIFEST, b"{}")]);
    let (i, s) = stage(&broken, "dev.example.nord");
    assert!(t.install(i, &s).is_err());
    let (i, s) = stage(&files("dev.example.nord"), "dev.example.nord");
    t.install(i, &s).unwrap();
    assert_eq!(t.installed.len(), 1);
    t.select(Some("dev.example.nord")).unwrap();
    assert!(t.active_pkg().unwrap().layout.is_some());
    // A changed file on disk is not loaded (the pinned SHA-256).
    let z = t.root.join("dev.example.nord/1.0.0/theme.zip");
    std::fs::write(&z, b"PK changed").unwrap();
    t.load("dev.example.nord");
    assert!(t.entries["dev.example.nord"].findings.iter().any(|f| f.error && f.msg.contains("SHA-256")));
    t.uninstall("dev.example.nord").unwrap();
    assert!(t.installed.is_empty() && t.active.is_none() && !t.root.join("dev.example.nord").exists());
}

fn t_root(d: &Path) -> PathBuf { d.join("themes") }

#[test]
fn a_package_added_in_code_is_selected_by_id() {
    let d = tmp("add");
    write_dir(&d, &manifest("dev.example.night", json!({})));
    let p = package::load(&Source::Dir(d.clone())).0.unwrap();
    let mut t = Themes::new(&d, &d.join("plugins"), false);
    t.add(p);
    t.select(Some("dev.example.night")).unwrap();
    assert!(t.active_pkg().is_some() && t.entries["dev.example.night"].findings.is_empty());
}

#[test]
fn lint_cli_exit_codes() {
    let d = tmp("lint");
    write_dir(&d, &manifest("dev.example.nord", json!({})));
    assert_eq!(lint_cli(Some(d.to_str().unwrap())), 0);
    assert_eq!(lint_cli(Some(d.join(package::MANIFEST).to_str().unwrap())), 0);
    assert_eq!(lint_cli(Some(d.join("layout.json").to_str().unwrap())), 0, "a layout file alone");
    std::fs::write(d.join("broken.json"), "{\"schema\": \"webox-ui-layout/1\"}").unwrap();
    assert_eq!(lint_cli(Some(d.join("broken.json").to_str().unwrap())), 1);
    std::fs::write(d.join("t.zip"), zip::write(&[(package::MANIFEST, b"{}")])).unwrap();
    assert_eq!(lint_cli(Some(d.join("t.zip").to_str().unwrap())), 1);
    assert_eq!(lint_cli(Some(d.join("missing.json").to_str().unwrap())), 2);
    assert_eq!(lint_cli(None), 2);
}
