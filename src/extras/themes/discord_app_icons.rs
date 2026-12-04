//! The Discord theme's app icons: the alternative app icons Discord offers (Appearance > App Icon), read on this computer from
//! Discord's web client by the importer ([`super::import_discord`]) and kept in the theme's user-assets folder as
//! `app-icons/<id>.png` with the list `app-icons.json`. Neither Webox nor its repository contain them.
//!
//! The main script lists them as `{id:….PIRATE,iconSource:"/assets/9af4….webp",…}` (`DEFAULT` for the standard icon). Each
//! picture is fetched from Discord's origin (size-capped), must decode to a square picture of 32 to 1024 pixels, and is kept
//! as a PNG of at most 256 pixels a side. While the Discord theme is active the chosen one is Webox's window and taskbar icon
//! (`ui/settings/themes_page.rs`); none found: the section is not shown.
use std::path::Path;

/// The list the importer writes, and the folder of the pictures.
pub const FILE: &str = "app-icons.json";
pub const DIR: &str = "app-icons";
/// The largest picture the importer fetches, how many it takes, and the side it keeps them at.
pub const PICTURE_MAX: usize = 512 << 10;
pub const COUNT_MAX: usize = 48;
const SIDE: u32 = 256;
/// The largest `app-icons.json` Webox reads.
const FILE_MAX: usize = 64 << 10;

/// One app icon: its id (lower case, `pirate`), its name ("Pirate") and its picture (PNG).
#[derive(Clone, Debug, PartialEq)]
pub struct AppIcon { pub id: String, pub name: String, pub png: std::sync::Arc<Vec<u8>> }

/// The app icons a script lists: (id as the script has it, `PIRATE`; the picture's URL on Discord's origin). Each id once,
/// at most [`COUNT_MAX`].
pub fn find(js: &str) -> Vec<(String, String)> {
    let key = ",iconSource:\"";
    let mut out: Vec<(String, String)> = vec![];
    let mut from = 0;
    while let Some(i) = js[from..].find(key) {
        let at = from + i;
        from = at + key.len();
        let Some(path) = js[from..].split('"').next() else { continue };
        // `{id:a.Ic.PIRATE` right before
        let mut start = at.saturating_sub(80);
        while !js.is_char_boundary(start) { start += 1 }
        let head = &js[start..at];
        let Some(id_expr) = head.rsplit("{id:").next().filter(|_| head.contains("{id:")) else { continue };
        let id = id_expr.rsplit('.').next().unwrap_or("").trim();
        if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') { continue }
        let Some(url) = super::import_discord::resolve(path).filter(|u| u.ends_with(".webp") || u.ends_with(".png")) else { continue };
        if !out.iter().any(|x| x.0 == id) && out.len() < COUNT_MAX { out.push((id.to_string(), url)) }
    }
    out
}

/// A fetched picture as the PNG Webox keeps: it must decode (WebP or PNG) to a square picture of 32 to 1024 pixels; larger
/// than [`SIDE`] is scaled down.
pub fn picture(b: &[u8]) -> Option<Vec<u8>> {
    if b.len() > PICTURE_MAX { return None }
    let img = image::load_from_memory(b).ok()?;
    let (w, h) = (img.width(), img.height());
    if w != h || !(32..=1024).contains(&w) { return None }
    let img = if w > SIDE { img.resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3) } else { img };
    let mut out = vec![];
    img.to_rgba8().write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(out)
}

/// The file an icon is kept as, relative to the user-assets folder.
pub fn file_of(id: &str) -> String { format!("{DIR}/{}.png", id.to_ascii_lowercase()) }

/// The list (`app-icons.json`) for the ids that were kept, in the script's order.
pub fn to_json(ids: &[String]) -> serde_json::Value {
    serde_json::json!(ids.iter().map(|id| serde_json::json!({ "id": id.to_ascii_lowercase(), "name": super::discord_schemes::name_of(id) })).collect::<Vec<_>>())
}

/// The app icons in the theme's user-assets folder `dir`: those of the list whose picture is there and decodes. A missing or
/// odd list gives none.
pub fn load(dir: &Path) -> Vec<AppIcon> {
    let Ok(b) = std::fs::read(dir.join(FILE)) else { return vec![] };
    if b.len() > FILE_MAX { return vec![] }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) else { return vec![] };
    let mut out: Vec<AppIcon> = vec![];
    for e in v.as_array().into_iter().flatten().take(COUNT_MAX) {
        let (Some(id), Some(name)) = (e["id"].as_str(), e["name"].as_str()) else { continue };
        if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') || name.len() > 64 { continue }
        let Ok(png) = std::fs::read(dir.join(file_of(id))) else { continue };
        if png.len() > PICTURE_MAX || image::load_from_memory_with_format(&png, image::ImageFormat::Png).is_err() { continue }
        if !out.iter().any(|x| x.id == id) { out.push(AppIcon { id: id.into(), name: name.into(), png: std::sync::Arc::new(png) }) }
    }
    out
}

/// Removes the pictures in the folder (all `*.png` there: what an earlier import kept), and the folder when it is empty.
pub fn clear(dir: &Path) -> usize {
    let d = dir.join(DIR);
    let n = std::fs::read_dir(&d).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "png") && std::fs::remove_file(e.path()).is_ok()).count();
    let _ = std::fs::remove_dir(&d);
    n
}

/// A kept icon as the window's icon.
pub fn icon_data(png: &[u8]) -> Option<eframe::egui::IconData> {
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    Some(eframe::egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

#[cfg(test)]
mod tests;
