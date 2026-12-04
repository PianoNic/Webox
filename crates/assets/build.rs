//! Embeds every icon in assets/icons (Momentum, MIT) and assets/cisco/icons (Webex client icons), every emoji in
//! assets/emoji (Twemoji), all other files of assets/cisco/ (docs/cisco-assets.md) and Webox's own translations
//! (assets/i18n/webox), as sorted tables. The folders are the repository's `assets/`, two levels up from this crate.
use std::{env, fs, path::{Path, PathBuf}};

/// Brand logos that the general name rules below would miss.
const BRAND_MARKS: &[&str] = &["facebook", "webex_16", "webex_log_24", "webexicon_80"];

/// The repository root (this crate is `crates/assets`).
fn repo() -> PathBuf { PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap()).join("../..") }

/// Watches `rel` (relative to the repository root).
fn watch(rel: &str) { println!("cargo:rerun-if-changed=../../{rel}"); }

/// One sorted table of every `.svg` in `dirs` (the first folder wins on equal names). A folder is only watched when it
/// exists: a missing path would rerun this script on every build.
fn table(dirs: &[&str], var: &str, out: &mut String) {
    let mut found: Vec<(String, PathBuf)> = vec![];
    for dir in dirs {
        let root = repo().join(dir);
        if !root.exists() { continue; }
        watch(dir);
        for e in fs::read_dir(&root).into_iter().flatten().flatten() {
            let Some(n) = e.file_name().to_str().and_then(|n| n.strip_suffix(".svg")).map(String::from) else { continue };
            if !is_brand_mark(&n) && !found.iter().any(|f| f.0 == n) { found.push((n, e.path())); }
        }
    }
    found.sort();
    out.push_str(&format!("pub static {var}: &[(&str, &[u8])] = &[\n"));
    for (n, p) in found {
        out.push_str(&format!("    ({n:?}, include_bytes!({:?})),\n", p.display().to_string()));
    }
    out.push_str("];\n");
}

/// Every file under `assets/cisco/` except its icons (those join `ICON_TABLE`), keyed by the path
/// relative to that folder with `/` separators. Empty when the folder is missing: the app then falls back.
/// `assets/` itself is watched (it always exists), so creating or deleting `assets/cisco/` reruns this script.
fn cisco(out: &mut String) {
    let root = repo().join("assets/cisco");
    let mut files: Vec<(String, PathBuf)> = vec![];
    watch("assets");
    if root.exists() {
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
                let p = e.path();
                let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                // The icons join ICON_TABLE (without brand marks); the one exception here is the Webex logo, which only WebCord's
                // home-icon setting draws (ui/settings/themes_page.rs) and which a layout or theme can't name as an icon.
                if rel.starts_with("icons/") && rel != "icons/webex_log_24.svg" { continue; }
                if p.is_dir() { stack.push(p); } else { files.push((rel, p)); }
            }
        }
    }
    files.sort();
    out.push_str("pub static CISCO: &[(&str, &[u8])] = &[\n");
    for (rel, p) in files {
        out.push_str(&format!("    ({rel:?}, include_bytes!({:?})),\n", p.display().to_string()));
    }
    out.push_str("];\n");
}

/// Logos and wordmarks (Webex, Cisco, third parties) are never bundled, even if a copy lands in the folder.
fn is_brand_mark(n: &str) -> bool {
    let l = n.to_lowercase();
    BRAND_MARKS.contains(&n) || ["logo", "wordmark", "lockup", "webexicon", "webex_", "cisco_", "facebook", "google", "microsoft", "onedrive", "googleplay", "fedramp", "box_", "sparklogo", "sparkvdi"]
        .iter().any(|b| l.contains(b))
}

/// Webox's own translations, `assets/i18n/webox/<code>/*.tsv` (src/assets/i18n/overlay.rs): `(code, text)` per file.
fn webox_i18n(out: &mut String) {
    let root = repo().join("assets/i18n/webox");
    let mut files: Vec<(String, PathBuf)> = vec![];
    if root.exists() {
        watch("assets/i18n/webox");
        for lang in fs::read_dir(&root).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
            let code = lang.file_name().to_string_lossy().to_string();
            for f in fs::read_dir(lang.path()).into_iter().flatten().flatten() {
                if f.path().extension().is_some_and(|x| x == "tsv") { files.push((code.clone(), f.path())); }
            }
        }
    }
    files.sort();
    out.push_str("pub static WEBOX_I18N: &[(&str, &str)] = &[\n");
    for (code, p) in files {
        out.push_str(&format!("    ({code:?}, include_str!({:?})),\n", p.display().to_string()));
    }
    out.push_str("];\n");
}

fn main() {
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let write = |name: &str, text: String| fs::write(Path::new(&out_dir).join(name), text).unwrap();
    let mut out = String::new();
    table(&["assets/icons", "assets/cisco/icons"], "ICON_TABLE", &mut out);
    table(&["assets/emoji"], "EMOJI_TABLE", &mut out);
    write("asset_tables.rs", out);
    let mut cis = String::new();
    cisco(&mut cis);
    write("cisco_assets.rs", cis);
    let mut wi = String::new();
    webox_i18n(&mut wi);
    write("webox_i18n.rs", wi);
}
