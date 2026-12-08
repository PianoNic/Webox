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

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="currentColor" d="M4 4h16v16H4z"/></svg>"##;

#[test]
fn icon_overrides_are_checked_and_a_bad_one_keeps_the_built_in_icon() {
    let d = tmp("icons");
    std::fs::create_dir_all(d.join("icons")).unwrap();
    let put = |f: &str, s: &str| std::fs::write(d.join("icons").join(f), s).unwrap();
    put("good.svg", SVG);
    put("remote.svg", r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 24 24"><use xlink:href="https://example.com/a.svg#x"/></svg>"##);
    put("css.svg", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect fill="url(https://example.com/p)" width="9" height="9"/></svg>"##);
    put("script.svg", r##"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"##);
    put("empty.svg", r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"></svg>"##);
    put("broken.svg", "<svg");
    put("big.svg", &format!("<svg xmlns=\"http://www.w3.org/2000/svg\"><!-- {} --></svg>", "x".repeat(crate::icons::SVG_MAX)));
    put("icon.png", "not an svg");
    write_dir(&d, &manifest("dev.example.icons", json!({ "icons": {
        "chat-filled": "icons/good.svg", "settings-regular": "icons/remote.svg", "search-regular": "icons/css.svg",
        "plus-regular": "icons/script.svg", "more-regular": "icons/empty.svg", "edit-regular": "icons/broken.svg",
        "video-regular": "icons/big.svg", "handset-regular": "icons/icon.png", "link-regular": "../outside.svg",
        "archive-regular": "icons/missing.svg", "no-such-icon-name": "icons/good.svg", "alert-regular": 3 } })));
    let (p, f) = package::load(&Source::Dir(d));
    let p = p.expect("bad icons are warnings, the package still applies");
    assert_eq!(p.icons.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), ["chat-filled"]);
    assert!(f.iter().all(|x| !x.error), "{f:?}");
    for k in ["settings-regular", "search-regular", "plus-regular", "more-regular", "edit-regular", "video-regular", "handset-regular",
        "link-regular", "archive-regular", "no-such-icon-name", "alert-regular"] {
        assert!(f.iter().any(|x| x.path == format!("icons.{k}")), "{k}: {f:?}");
    }
    // Not an object: an error like every other section.
    let d = tmp("icons-bad");
    write_dir(&d, &manifest("dev.example.icons", json!({ "icons": ["x"] })));
    assert!(package::load(&Source::Dir(d)).1.iter().any(|x| x.error && x.path == "icons"));
}

#[test]
fn bundled_fonts_cover_regular_semibold_and_bold() {
    let d = tmp("fonts3");
    std::fs::create_dir_all(d.join("fonts")).unwrap();
    for f in ["selawk.ttf", "selawksb.ttf"] { std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts").join(f), d.join("fonts").join(f)).unwrap(); }
    write_dir(&d, &manifest("dev.example.fonts", json!({ "fonts": { "body": "fonts/selawk.ttf", "semibold": "fonts/selawksb.ttf", "bold": "fonts/selawksb.ttf" } })));
    let (p, f) = package::load(&Source::Dir(d));
    assert!(f.is_empty(), "{f:?}");
    assert!(p.unwrap().fonts.iter().all(Option::is_some));
}

#[test]
fn night_chat_is_a_builtin_package() {
    use crate::ui::layout::Component;
    let all = builtin();
    assert!(all.iter().all(|(p, f)| p.is_some() && f.is_empty()), "built-in packages have no findings: {:?}", all.iter().map(|b| &b.1).collect::<Vec<_>>());
    let p = all.into_iter().find_map(|b| b.0.filter(|p| p.id == NIGHT_CHAT)).unwrap();
    assert_eq!((p.base, p.density, p.presence_dots), (Some(crate::ThemeId::Dark), Some(crate::ui::theme::density::Density::Compact), true));
    assert!(p.dialog_footer, "WebCord's dialogs use the footer look");
    let m = crate::ui::layout::main::Main::new(crate::ui::layout::load(p.layout.as_deref().unwrap()).unwrap().1);
    assert!(m.chooses(Component::SpaceList, "style", "flat") && m.chooses(Component::Conversation, "composer", "box"));
    assert!(m.chooses(Component::Conversation, "header", "pills"));
    // Its palette is the one Night Chat had in code: the greys at 12 / 20 % composited like the built-in themes.
    let mut t = crate::Th::of(crate::ThemeId::Dark);
    for (name, c) in &p.dark.roles { t.set_role(name, *c); }
    let grey = |a: f32| crate::alpha(crate::hex(0x97979F), a);
    assert_eq!((t.win, t.conv, t.composer, t.text1, t.accent), (crate::hex(0x121214), crate::hex(0x1A1A1E), crate::hex(0x222327), crate::hex(0xEFEFF1), crate::hex(0x6E7BF2)));
    assert_eq!((t.selected, t.hover, t.sep, t.toast_bg), (grey(0.20), grey(0.12), grey(0.12), crate::hex(0x2C2D32)));
    let d = tmp("builtin");
    let mut themes = Themes::new(&d, &d.join("plugins"), true);
    assert_eq!(themes.builtin, vec![NIGHT_CHAT.to_string(), DISCORD.to_string()]);
    themes.select(Some(NIGHT_CHAT)).unwrap();
    assert!(themes.active_pkg().is_some());
}

#[test]
fn new_manifest_keys_are_checked() {
    let d = tmp("keys");
    write_dir(&d, &manifest("dev.example.keys", json!({ "extends": "MomentumNope", "density": "tight", "presence": "rings", "dialog": "modal", "scrollbars": "fat",
        "dark": { "roles": { "win": "#121214 @ 50%", "nope": "#000000", "card": "#97979F @ 120%" } } })));
    let (p, f) = package::load(&Source::Dir(d));
    assert!(p.is_none());
    let paths: Vec<&str> = f.iter().filter(|f| f.error).map(|f| f.path.as_str()).collect();
    for want in ["extends", "density", "presence", "dialog", "scrollbars", "dark.roles.nope", "dark.roles.card"] { assert!(paths.contains(&want), "{want} in {paths:?}"); }
    assert_eq!(package::colour("#97979F @ 20%"), Some(crate::alpha(crate::hex(0x97979F), 0.2)));
    assert_eq!(package::colour("#97979F80 @ 20%"), None, "a colour with its own alpha takes no opacity");
}

/// A colour with alpha lands on the pixel CSS gives: egui blends premultiplied colours in gamma space
/// (`dst * (1 - a) + src`), so the parser must premultiply in gamma space too, not in linear light.
#[test]
fn alpha_colours_blend_like_css() {
    let over = |c: eframe::egui::Color32, bg: [u8; 3]| {
        let k = 1.0 - c.a() as f32 / 255.0;
        let px = |s: u8, d: u8| (s as f32 + d as f32 * k).round() as u8;
        [px(c.r(), bg[0]), px(c.g(), bg[1]), px(c.b(), bg[2])]
    };
    let css = |rgba: [u8; 4], bg: [u8; 3]| {
        let a = rgba[3] as f32 / 255.0;
        let px = |s: u8, d: u8| (s as f32 * a + d as f32 * (1.0 - a)).round() as u8;
        [px(rgba[0], bg[0]), px(rgba[1], bg[1]), px(rgba[2], bg[2])]
    };
    // Discord's edge (`#97979F` at 12 %) on its darkest fill: #222225, not the #47474C linear premultiplying gave.
    let edge = package::colour("#97979F1F").unwrap();
    assert_eq!(over(edge, [0x12, 0x12, 0x14]), [0x22, 0x22, 0x25]);
    // its profile ring (white at 8 %) on the conversation's fill: #2C2C30, as measured in Discord
    assert_eq!(over(package::colour("#FFFFFF14").unwrap(), [0x1A, 0x1A, 0x1E]), [0x2C, 0x2C, 0x30]);
    // the hovered message (the Discord theme's `hover` role, Discord's message-background-hover) on the conversation: #29292D
    assert_eq!(over(package::colour("#97979F @ 12%").unwrap(), [0x1A, 0x1A, 0x1E]), [0x29, 0x29, 0x2D]);
    for hex in ["#97979F0A", "#97979F1F", "#FFFFFF14", "#F23F4226", "#000000B3", "#6C6C7A29"] {
        let c = package::colour(hex).unwrap();
        let rgba = u32::from_str_radix(&hex[1..], 16).unwrap().to_be_bytes();
        // the hex written back (the scheme importer's `schemes.json`) is the same colour within a level after blending
        let back = package::unmultiplied(c);
        assert_eq!(back[3], rgba[3]);
        for bg in [[0x12, 0x12, 0x14], [0xFF, 0xFF, 0xFF], [0x1A, 0x1A, 0x1E]] {
            let (a, b) = (over(c, bg), css(rgba, bg));
            assert!(a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1), "{hex} over {bg:?}: {a:?} vs CSS {b:?}");
            assert_eq!(over(package::straight(back[0], back[1], back[2], back[3]), bg), a, "{hex} written back over {bg:?}");
        }
    }
    // `#RRGGBBAA` and `#RRGGBB @ N%` are the same colour
    assert_eq!(package::colour("#97979F33"), package::colour("#97979F @ 20%"));
}

#[test]
fn patches_are_ordered_by_the_person() {
    let pk = |id: &str| id == "dev.example.p1" || id == "dev.example.p2";
    let plugins = vec!["pride".to_string(), "other".to_string()];
    let ids = |v: serde_json::Value| patch_order(&v, pk, &plugins).iter().map(PatchRef::key).collect::<Vec<_>>();
    // Nothing stored: the enabled plugins in plugin order (as before patches existed).
    assert_eq!(ids(json!(null)), ["plugin:pride", "plugin:other"]);
    // Stored order first (unknown, off and repeated entries left out), then the plugins it does not name.
    assert_eq!(ids(json!(["dev.example.p2", "plugin:other", "plugin:gone", "dev.example.nope", "dev.example.p2", "dev.example.p1"])),
        ["dev.example.p2", "plugin:other", "dev.example.p1", "plugin:pride"]);
}

#[test]
fn a_patch_has_only_colours_and_values() {
    let d = tmp("patch");
    write_dir(&d, &manifest("dev.example.patch", json!({ "kind": "patch", "density": "compact" })));
    let (p, f) = package::load(&Source::Dir(d.clone()));
    assert!(p.is_none());
    let paths: Vec<&str> = f.iter().filter(|f| f.error).map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["layout", "density"]);
    let mut m: serde_json::Value = serde_json::from_str(&manifest("dev.example.patch", json!({ "kind": "patch" }))).unwrap();
    m.as_object_mut().unwrap().remove("layout");
    std::fs::write(d.join(package::MANIFEST), m.to_string()).unwrap();
    let (p, f) = package::load(&Source::Dir(d.clone()));
    assert!(p.as_ref().is_some_and(|p| p.patch), "{f:?}");
    // A patch is added to the patch list, never used as the theme.
    let mut t = Themes::new(&d, &d.join("plugins"), true);
    t.add(p.unwrap());
    assert!(t.select(Some("dev.example.patch")).is_err() && t.active.is_none());
    assert!(t.patch_pkg("dev.example.patch").is_some());
}

#[test]
fn user_assets_come_from_the_user_folder_and_fall_back_silently() {
    let d = tmp("user");
    let pkg = d.join("pkg");
    let id = "dev.example.user";
    write_dir(&pkg, &manifest(id, json!({ "userAssets": true,
        "fonts": { "body": "user:fonts/body.ttf", "bold": "user:fonts/bad.ttf" },
        "icons": { "chat-filled": "user:icons/chat.svg", "settings-regular": "user:icons/bad.svg", "more-regular": "user:icons/missing.svg",
                   "plus-regular": "user:../outside.svg" } })));
    // Nothing imported yet: the theme applies, and a missing file is no finding.
    let mut t = Themes::new(&d, &d.join("plugins"), false);
    assert_eq!(t.set_dev(Some(pkg.clone()), None).as_deref(), Some(id));
    t.select(Some(id)).unwrap();
    let p = t.active_pkg().unwrap();
    assert!(p.fonts.iter().all(Option::is_none) && p.icons.is_empty());
    let u = p.user_assets.clone().unwrap();
    assert_eq!((u.found, u.wanted, u.dir), (0, 5, user_root(&d).join(id)));
    let only_outside = |f: &[Finding]| f.len() == 1 && !f[0].error && f[0].path == "icons.plus-regular";
    assert!(only_outside(&t.entries[id].findings), "{:?}", t.entries[id].findings);
    // Imported: read on the next load and checked like bundled files (a bad one is a warning, and Webox's own stays).
    let user = user_root(&d).join(id);
    std::fs::create_dir_all(user.join("fonts")).unwrap();
    std::fs::create_dir_all(user.join("icons")).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/selawk.ttf"), user.join("fonts/body.ttf")).unwrap();
    std::fs::write(user.join("fonts/bad.ttf"), b"not a font").unwrap();
    std::fs::write(user.join("icons/chat.svg"), SVG).unwrap();
    std::fs::write(user.join("icons/bad.svg"), r##"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"##).unwrap();
    let gen = t.gen;
    assert!(t.reload(id));
    assert!(t.gen > gen, "the active theme is applied again");
    let p = t.active_pkg().unwrap();
    assert!(p.fonts[0].is_some() && p.fonts[2].is_none());
    assert_eq!(p.icons.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), ["chat-filled"]);
    assert_eq!(p.user_assets.as_ref().map(|u| (u.found, u.wanted)), Some((2, 5)));
    let f = &t.entries[id].findings;
    assert!(f.iter().all(|x| !x.error), "{f:?}");
    for k in ["fonts.bold", "icons.settings-regular", "icons.plus-regular"] { assert!(f.iter().any(|x| x.path == k), "{k}: {f:?}"); }
    assert!(!f.iter().any(|x| x.path == "icons.more-regular"), "a missing file is no finding");
    // Without a root (`--lint-ui`, `package::load`) user files are simply not there.
    let (p, f) = package::load(&Source::Dir(pkg.clone()));
    assert!(p.unwrap().fonts[0].is_none() && only_outside(&f), "{f:?}");
    // The folder belongs to the person: closing (or uninstalling) the theme leaves it alone.
    t.set_dev(None, None);
    assert!(user.join("fonts/body.ttf").exists());
    assert!(!t.reload(id), "not on disk any more");
}

#[test]
fn user_files_need_user_assets_and_it_is_a_bool() {
    let d = tmp("user-off");
    write_dir(&d, &manifest("dev.example.user", json!({ "fonts": { "body": "user:fonts/body.ttf" }, "icons": { "chat-filled": "user:icons/chat.svg" } })));
    let (p, f) = package::load(&Source::Dir(d.clone()));
    assert!(p.is_none());
    for k in ["fonts.body", "icons.chat-filled"] { assert!(f.iter().any(|x| x.error && x.path == k), "{k}: {f:?}"); }
    write_dir(&d, &manifest("dev.example.user", json!({ "userAssets": "yes" })));
    assert!(package::load(&Source::Dir(d)).1.iter().any(|x| x.error && x.path == "userAssets"));
}

#[test]
fn a_theme_can_name_a_built_in_layout() {
    let d = tmp("night");
    write_dir(&d, &manifest("dev.example.night", json!({ "layout": "webox:night-chat" })));
    let (p, f) = package::load(&Source::Dir(d.clone()));
    assert!(f.is_empty(), "{f:?}");
    let p = p.unwrap();
    assert_eq!(p.layout.as_deref(), Some(BUILTIN_LAYOUTS[0].1), "Night Chat's layout, by name");
    write_dir(&d, &manifest("dev.example.night", json!({ "layout": "webox:discordish" })));
    assert!(package::load(&Source::Dir(d)).1.iter().any(|x| x.error && x.path == "layout"));
}

#[test]
fn the_built_in_discord_theme_brings_no_discord_file() {
    let d = tmp("discord-builtin");
    let mut t = Themes::new(&d, &d.join("plugins"), true);
    t.select(Some(DISCORD)).unwrap();
    let p = t.active_pkg().unwrap();
    assert!(t.entries[DISCORD].findings.is_empty(), "{:?}", t.entries[DISCORD].findings);
    assert_eq!(p.layout.as_deref(), Some(BUILTIN_LAYOUTS[0].1), "WebCord's layout");
    assert!(p.fonts.iter().all(Option::is_none) && p.icons.is_empty() && p.sounds.is_empty(), "nothing imported yet: Webox's own");
    // Every user: file it names is one the importer writes, and every sound id is one Webox plays.
    let m: serde_json::Value = serde_json::from_str(include_str!("../../../themes/discord/webox-ui.json")).unwrap();
    let files = import_discord::all_files();
    for v in m["avatarFallback"].as_array().unwrap() {
        let f = v.as_str().unwrap().strip_prefix("user:").unwrap();
        assert!(files.iter().any(|x| x == f), "avatarFallback: {f}");
    }
    assert_eq!(m["avatarFallback"].as_array().unwrap().len(), import_discord::AVATARS);
    assert!(p.avatar_fallback.is_none(), "not imported yet: initials");
    for k in ["fonts", "icons", "sounds"] {
        for (name, v) in m[k].as_object().unwrap() {
            let f = v.as_str().unwrap().strip_prefix("user:").unwrap();
            assert!(files.iter().any(|x| x == f), "{k}.{name}: {f}");
            if k == "sounds" { assert!(crate::media::sounds::THEME_SOUNDS.iter().any(|e| e.0 == name), "{name}"); }
        }
    }
    let u = p.user_assets.clone().unwrap();
    assert_eq!((u.found, u.dir.clone()), (0, user_root(&d).join(DISCORD)));
    // Imported files (a sound here) are used on the next load.
    std::fs::create_dir_all(u.dir.join("sounds")).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/test_sounds/tone.mp3"), u.dir.join("sounds/message1.mp3")).unwrap();
    assert!(t.reload(DISCORD));
    assert_eq!(t.active_pkg().unwrap().sounds.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["message"]);
    // WebCord is not Discord: its own colours, icons and font, nothing to import.
    let w = t.entries[NIGHT_CHAT].pkg.clone().unwrap();
    assert!(w.name == "WebCord" && w.user_assets.is_none() && w.icons.is_empty() && w.fonts.iter().all(Option::is_none));
    assert!(w.avatar_fallback.is_none(), "WebCord keeps initials");
    // The default avatars, once imported: the set is used only when all six are there.
    std::fs::create_dir_all(u.dir.join("avatars")).unwrap();
    for i in 0..import_discord::AVATARS - 1 { std::fs::write(u.dir.join(import_discord::avatar_file(i)), png()).unwrap(); }
    assert!(t.reload(DISCORD));
    assert!(t.active_pkg().unwrap().avatar_fallback.is_none(), "one missing: initials for everybody");
    std::fs::write(u.dir.join(import_discord::avatar_file(import_discord::AVATARS - 1)), png()).unwrap();
    assert!(t.reload(DISCORD));
    assert_eq!(t.active_pkg().unwrap().avatar_fallback.as_ref().map(|s| s.pictures.len()), Some(import_discord::AVATARS));
}

#[test]
fn an_avatar_fallback_set_is_checked() {
    let d = tmp("avatars");
    std::fs::create_dir_all(d.join("avatars")).unwrap();
    std::fs::write(d.join("avatars/a.png"), png()).unwrap();
    std::fs::write(d.join("avatars/b.png"), png()).unwrap();
    write_dir(&d, &manifest("dev.example.avatars", json!({ "avatarFallback": ["avatars/a.png", "avatars/b.png"] })));
    let (p, f) = package::load(&Source::Dir(d.clone()));
    assert!(f.is_empty(), "{f:?}");
    let set = p.unwrap().avatar_fallback.unwrap();
    assert_eq!(set.pictures.len(), 2);
    // Another picture: another set.
    std::fs::write(d.join("avatars/b.png"), { let mut b = std::io::Cursor::new(vec![]); image::RgbaImage::new(5, 5).write_to(&mut b, image::ImageFormat::Png).unwrap(); b.into_inner() }).unwrap();
    assert_ne!(package::load(&Source::Dir(d.clone())).0.unwrap().avatar_fallback.unwrap().hash, set.hash);
    // A bundled file that is no picture, a URL, an empty list, a big picture: errors.
    std::fs::write(d.join("avatars/bad.png"), b"nope").unwrap();
    let mut big = std::io::Cursor::new(vec![]);
    image::RgbaImage::new(1100, 8).write_to(&mut big, image::ImageFormat::Png).unwrap();
    std::fs::write(d.join("avatars/big.png"), big.into_inner()).unwrap();
    for (v, path) in [(json!(["avatars/bad.png"]), "avatarFallback.0"), (json!(["avatars/a.png", "https://example.com/a.png"]), "avatarFallback.1"),
                      (json!([]), "avatarFallback"), (json!("avatars/a.png"), "avatarFallback"), (json!(["avatars/big.png"]), "avatarFallback.0")] {
        write_dir(&d, &manifest("dev.example.avatars", json!({ "avatarFallback": v })));
        assert!(package::load(&Source::Dir(d.clone())).1.iter().any(|x| x.error && x.path == path), "{v}");
    }
    // `user:` pictures need userAssets, and a patch has none.
    write_dir(&d, &manifest("dev.example.avatars", json!({ "avatarFallback": ["user:a.png"] })));
    assert!(package::load(&Source::Dir(d.clone())).1.iter().any(|x| x.error && x.path == "avatarFallback.0"));
    write_dir(&d, &manifest("dev.example.avatars", json!({ "kind": "patch", "avatarFallback": ["avatars/a.png"] })));
    assert!(package::load(&Source::Dir(d)).1.iter().any(|x| x.error && x.path == "avatarFallback"));
}

#[test]
fn theme_sounds_are_checked_and_a_bad_one_keeps_webox_s() {
    let d = tmp("sounds");
    std::fs::create_dir_all(d.join("sounds")).unwrap();
    for f in ["tone.ogg", "tone.mp3"] { std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/test_sounds").join(f), d.join("sounds").join(f)).unwrap(); }
    std::fs::write(d.join("sounds/big.wav"), vec![0u8; (3 << 20) + 1]).unwrap();
    std::fs::write(d.join("sounds/noise.mp3"), b"not audio").unwrap();
    // 31 s of silence: longer than a theme sound may be
    let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    wav.extend(16u32.to_le_bytes()); wav.extend(1u16.to_le_bytes()); wav.extend(1u16.to_le_bytes()); wav.extend(8000u32.to_le_bytes());
    wav.extend(16000u32.to_le_bytes()); wav.extend(2u16.to_le_bytes()); wav.extend(16u16.to_le_bytes());
    wav.extend(b"data"); wav.extend((31 * 16000u32).to_le_bytes()); wav.extend(vec![0u8; 31 * 16000]);
    std::fs::write(d.join("sounds/long.wav"), wav).unwrap();
    write_dir(&d, &manifest("dev.example.sounds", json!({ "sounds": {
        "message": "sounds/tone.ogg", "call.ringtone": "sounds/tone.mp3", "call.ringback": "sounds/big.wav", "call.muted": "sounds/noise.mp3",
        "call.unmuted": "sounds/long.wav", "call.joined": "sounds/missing.ogg", "call.nope": "sounds/tone.ogg", "call.ended": "https://example.com/a.mp3",
        "call.failed": "sounds/tone.txt" } })));
    let (p, f) = package::load(&Source::Dir(d));
    let p = p.expect("bad sounds are warnings");
    assert!(f.iter().all(|x| !x.error), "{f:?}");
    let mut ids: Vec<&str> = p.sounds.iter().map(|s| s.0.as_str()).collect();
    ids.sort();
    assert_eq!(ids, ["call.ringtone", "message"]);
    for k in ["call.ringback", "call.muted", "call.unmuted", "call.joined", "call.nope", "call.ended", "call.failed"] {
        assert!(f.iter().any(|x| x.path == format!("sounds.{k}")), "{k}: {f:?}");
    }
    assert!(p.sounds[0].1.len() > 10_000, "decoded to 48 kHz mono");
    // A patch has no sounds.
    let d = tmp("sounds-patch");
    write_dir(&d, &manifest("dev.example.p", json!({ "kind": "patch", "sounds": {} })));
    assert!(package::load(&Source::Dir(d)).1.iter().any(|x| x.error && x.path == "sounds"));
}

#[test]
fn both_chat_themes_draw_dialogs_in_the_footer_look_with_their_own_colours() {
    use crate::ui::theme::values::{set, Value};
    let all: Vec<_> = builtin().into_iter().filter_map(|b| b.0).collect();
    let pkg = |id: &str| all.iter().find(|p| p.id == id).unwrap();
    let colour = |p: &package::Package, name: &str| p.dark.values.iter().find(|v| v.0 == name).map(|v| v.1);
    for id in [NIGHT_CHAT, DISCORD] {
        let p = pkg(id);
        assert!(p.dialog_footer && p.scroll_thin && p.popups_flat, "{id}");
        for name in ["menu.background", "menu.item.background:hovered", "menu.separator", "tooltip.background", "select.background", "select.list.background"] {
            let v = p.dark.values.iter().find(|v| v.0 == name).map(|v| v.1).unwrap_or_else(|| panic!("{id}: {name}"));
            assert!(set(name, v), "{id}: {name} is a known colour value");
        }
        for name in ["dialog.background", "dialog.footer.background", "dialog.backdrop", "dialog.input.background", "dialog.button.primary.background", "dialog.button.danger.background", "scroll.thumb", "mention_popup.background"] {
            let v = colour(p, name).unwrap_or_else(|| panic!("{id}: {name}"));
            assert!(set(name, v), "{id}: {name} is a known colour value");
        }
    }
    // Discord's modal palette; WebCord keeps its own greys.
    assert_eq!(colour(pkg(DISCORD), "dialog.background"), Some(Value::Color(crate::hex(0x313338))));
    assert_eq!(colour(pkg(DISCORD), "dialog.footer.background"), Some(Value::Color(crate::hex(0x2B2D31))));
    assert_eq!(colour(pkg(DISCORD), "dialog.button.danger.background"), Some(Value::Color(crate::hex(0xDA373C))));
    assert_ne!(colour(pkg(NIGHT_CHAT), "dialog.background"), colour(pkg(DISCORD), "dialog.background"));
    crate::ui::theme::values::reset();
}
