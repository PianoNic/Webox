//! A theme package (docs/plugins.md, "Themes"): a folder or zip with the manifest `webox-ui.json`, an optional layout
//! (`webox-ui-layout/1`, checked by the layout validator), core-token and value overrides per mode, optional bundled fonts,
//! images and icon overrides (SVG). Data only: nothing in it runs. [`load`] checks everything and returns the package only when there is no
//! error; every finding names its file and JSON path, so `webox --lint-ui` and the Themes page show the same list.
//!
//! A theme with `"userAssets": true` may also name fonts and icons as `"user:<path>"`: files in its user-assets folder
//! (`<config>/themes-user/<id>/`, [`super::user_root`]), which something on this computer fills (for example a plugin that
//! imports them). They get the same checks as bundled files; a missing one is skipped without a finding and a bad one is a
//! warning, so the theme always applies and Webox's own font or icon stays in its place.
use crate::extras::plugin_repo::index::valid_pkg;
use crate::ui::theme::values::{self, Value};
use crate::ui::theme::TokenId;
use eframe::egui::Color32;
use serde_json::{Map, Value as J};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "webox-ui.json";
pub const SCHEMA: &str = "webox-ui/1";
const JSON_MAX: usize = 1 << 20;
const FONT_MAX: usize = 8 << 20;
const IMAGE_MAX: usize = 4 << 20;
/// Sound files are read up to this size so that a too-large one gets its own message (`media::sounds::THEME_SOUND_MAX_BYTES`).
const SOUND_READ_MAX: usize = 4 << 20;
/// The prefix of a file in the theme's user-assets folder (`"userAssets": true`).
pub const USER: &str = "user:";
/// The prefix of a built-in package's layout (`"layout": "webox:night-chat"`, [`super::BUILTIN_LAYOUTS`]).
pub const BUILTIN: &str = "webox:";

/// One lint finding: an error refuses the package, a warning does not.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding { pub error: bool, pub file: String, pub path: String, pub msg: String }
impl std::fmt::Display for Finding {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}: {}", if self.error { "error" } else { "warning" }, self.file)?;
        if !self.path.is_empty() { write!(f, ": {}", self.path)?; }
        write!(f, ": {}", self.msg)
    }
}

/// Where a package's files come from.
pub enum Source { Dir(PathBuf), Zip(BTreeMap<String, Vec<u8>>) }
impl Source {
    /// A file of the package, at most `max` bytes. `rel` must stay inside the package.
    pub fn read(&self, rel: &str, max: usize) -> Result<Vec<u8>, String> {
        if !super::zip::safe_path(rel) { return Err(crate::trq!("not a path inside the package").into()); }
        let b = match self {
            Source::Dir(d) => std::fs::read(d.join(rel)).map_err(|e| crate::trq!("cannot be read: {{0}}", e))?,
            Source::Zip(m) => m.get(rel).cloned().ok_or_else(|| crate::trq!("missing from the package").into_owned())?,
        };
        if b.len() > max { return Err(crate::trq!("larger than {{0}} MB", (max >> 20).max(1))); }
        Ok(b)
    }
}

/// A picture a theme declares: bundled, or a static https URL that Webox fetches once and caches.
#[derive(Clone, Debug, PartialEq)]
pub enum Image { Bundled(Vec<u8>), Remote(String) }

/// `avatarFallback`: pictures for people without a profile picture; each person gets one, picked by a stable hash of their
/// person id (`assets::photos::fallback`). `hash` identifies the set (its textures are made again when it changes).
#[derive(Clone, Debug, PartialEq)]
pub struct AvatarSet { pub pictures: Vec<Vec<u8>>, pub hash: u64 }
/// Pictures an `avatarFallback` set may have, and the largest side of one.
pub const AVATAR_SET_MAX: usize = 32;
const AVATAR_SIDE_MAX: u32 = 1024;

/// What a package changes in one mode (dark or light themes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode { pub tokens: Vec<(&'static str, Color32)>, pub values: Vec<(String, Value)>, pub roles: Vec<(&'static str, Color32)> }

/// A theme's user-assets folder and how many of the files it names there were usable at the last load.
#[derive(Clone, Debug, PartialEq)]
pub struct UserAssets { pub dir: PathBuf, pub found: usize, pub wanted: usize }

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub id: String, pub name: String, pub version: String, pub description: String, pub authors: Vec<String>,
    /// The layout file's JSON, validated (compiled again when the theme is applied).
    pub layout: Option<String>,
    /// `"userAssets": true`: the folder `user:` files come from, and how many were found.
    pub user_assets: Option<UserAssets>,
    pub dark: Mode, pub light: Mode,
    /// Regular, semibold and bold font files.
    pub fonts: [Option<Vec<u8>>; 3],
    pub images: Vec<(String, Image)>,
    /// Webox icon name -> a bundled SVG drawn in its place (checked by `icons::check_svg`; a bad one is left out with a warning).
    pub icons: Vec<(String, Vec<u8>)>,
    /// Webox sound id (`media::sounds::THEME_SOUNDS`) -> the sound, decoded to 48 kHz mono (2 MB and 30 s at most; a bad one is
    /// left out with a warning and Webox's own sound stays).
    pub sounds: Vec<(String, std::sync::Arc<Vec<i16>>)>,
    /// `extends`: the Momentum theme always used under this package (the Appearance choice is ignored), e.g. MomentumDark.
    pub base: Option<crate::ThemeId>,
    /// `density`: the package's density, over the person's choice.
    pub density: Option<crate::ui::theme::density::Density>,
    /// `presence: "dots"`: presence as plain coloured dots with a cut-out (`presence.*` colours) instead of the badges.
    pub presence_dots: bool,
    /// `dialog: "footer"`: dialogs in the footer look (`dialog.*` values; ui/menu/dialog.rs) instead of Webex's.
    pub dialog_footer: bool,
    /// `scrollbars: "thin"`: thin scroll bars without track or arrows (`scroll.thumb`) instead of Webex's.
    pub scroll_thin: bool,
    /// `popups: "flat"`: menus, tooltips and popovers in the flat look (`menu.*`, `tooltip.*`; ui/menu/flat.rs), and a person's
    /// card as a small popout next to what was clicked, instead of Webex's.
    pub popups_flat: bool,
    /// `"kind": "patch"`: a theme patch (colours and values only), applied over the base theme in the person's patch order.
    pub patch: bool,
    /// `avatarFallback`, when every picture it names is there and usable (else `None`: initials).
    pub avatar_fallback: Option<AvatarSet>,
}

impl Package {
    pub fn mode(&self, light: bool) -> &Mode { if light { &self.light } else { &self.dark } }
    pub fn image(&self, name: &str) -> Option<&Image> { self.images.iter().find(|i| i.0 == name).map(|i| &i.1) }
    /// The hosts the package's remote images come from (shown on the Themes page).
    pub fn image_hosts(&self) -> Vec<String> {
        let mut v: Vec<String> = self.images.iter().filter_map(|(_, i)| match i { Image::Remote(u) => url::Url::parse(u).ok()?.host_str().map(String::from), _ => None }).collect();
        v.sort();
        v.dedup();
        v
    }
}

struct L<'a> {
    src: &'a Source, out: Vec<Finding>,
    /// The theme's user-assets folder, when it declares `"userAssets": true` and the caller knows the root.
    user: Option<PathBuf>, user_on: bool, found: usize, wanted: usize,
}
impl L<'_> {
    fn err(&mut self, file: &str, path: &str, msg: impl Into<String>) { self.out.push(Finding { error: true, file: file.into(), path: path.into(), msg: msg.into() }) }
    fn warn(&mut self, file: &str, path: &str, msg: impl Into<String>) { self.out.push(Finding { error: false, file: file.into(), path: path.into(), msg: msg.into() }) }
    fn known(&mut self, o: &Map<String, J>, path: &str, keys: &[&str]) {
        for k in o.keys().filter(|k| !keys.contains(&k.as_str())) { self.err(MANIFEST, &join(path, k), crate::trq!("unknown key")) }
    }
    fn file(&mut self, rel: &str, path: &str, max: usize) -> Option<Vec<u8>> {
        match self.src.read(rel, max) { Ok(b) => Some(b), Err(e) => { self.err(MANIFEST, path, format!("{rel}: {e}")); None } }
    }
    /// A `user:` file (`rel` without the prefix). `None` when it is not there (no finding) or unusable (a warning).
    fn user_file(&mut self, rel: &str, path: &str, max: usize) -> Option<Vec<u8>> {
        if !self.user_on { self.err(MANIFEST, path, crate::trq!("\"user:\" files need \"userAssets\": true")); return None; }
        if !super::zip::safe_path(rel) { self.warn(MANIFEST, path, format!("{USER}{rel}: {}", crate::trq!("not a path inside the user-assets folder"))); return None; }
        self.wanted += 1;
        let p = self.user.as_ref()?.join(rel);
        match std::fs::metadata(&p) {
            Err(_) => None,
            Ok(m) if !m.is_file() => None,
            Ok(m) if m.len() > max as u64 => { self.warn(MANIFEST, path, format!("{USER}{rel}: {}", crate::trq!("larger than {{0}} MB", (max >> 20).max(1)))); None }
            Ok(_) => match std::fs::read(&p) {
                Ok(b) => Some(b),
                Err(e) => { self.warn(MANIFEST, path, format!("{USER}{rel}: {}", crate::trq!("cannot be read: {{0}}", e))); None }
            },
        }
    }
}

fn join(path: &str, k: &str) -> String { if path.is_empty() { k.to_string() } else { format!("{path}.{k}") } }

/// `#RRGGBB`, `#RRGGBBAA`, or `#RRGGBB @ N%` (that colour at N % opacity, composited like the built-in themes).
pub fn colour(s: &str) -> Option<Color32> {
    if let Some((c, pct)) = s.split_once(" @ ") {
        let a = pct.strip_suffix('%')?.trim().parse::<f32>().ok().filter(|a| (0.0..=100.0).contains(a))?;
        return colour(c.trim()).filter(|c| c.a() == 255).map(|c| crate::alpha(c, a / 100.0));
    }
    let h = s.strip_prefix('#').filter(|h| (h.len() == 6 || h.len() == 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let v = u32::from_str_radix(h, 16).ok()?;
    let [r, g, b, a] = if h.len() == 6 { (v << 8 | 0xFF).to_be_bytes() } else { v.to_be_bytes() };
    Some(straight(r, g, b, a))
}

/// The CSS colour `rgba(r, g, b, a / 255)` as egui's premultiplied `Color32`, premultiplied in gamma space: egui blends
/// in gamma space like a browser, so it then lands on the pixel CSS gives. (`Color32::from_rgba_unmultiplied`
/// premultiplies in linear light instead, which makes Discord's `#97979F1F` edge about three times as bright.)
pub fn straight(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    let p = |c: u8| ((c as u32 * a as u32 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(p(r), p(g), p(b), a)
}

/// The inverse of [`straight`]: the colour's CSS `[r, g, b, a]`.
pub fn unmultiplied(c: Color32) -> [u8; 4] {
    let a = c.a() as u32;
    if a == 0 || a == 255 { return c.to_array() }
    let u = |v: u8| ((v as u32 * 255 + a / 2) / a).min(255) as u8;
    [u(c.r()), u(c.g()), u(c.b()), c.a()]
}

/// A static image URL: https, no credentials, no placeholders.
fn image_url_ok(u: &str) -> bool {
    url::Url::parse(u).is_ok_and(|p| p.scheme() == "https" && p.host_str().is_some() && p.username().is_empty() && p.password().is_none()) && !u.contains(['{', '}'])
}

/// `tokens` and `values` of the manifest's top level or of a `dark` / `light` block, merged into `m` (a later key wins).
fn overrides(l: &mut L, o: &Map<String, J>, path: &str, m: &mut Mode) {
    if let Some(t) = o.get("tokens") {
        let p = join(path, "tokens");
        match t.as_object() {
            None => l.err(MANIFEST, &p, crate::trq!("expected an object")),
            Some(t) => for (k, v) in t {
                let kp = join(&p, k);
                let Some(c) = v.as_str().and_then(colour) else { l.err(MANIFEST, &kp, crate::trq!("expected a colour (#RRGGBB or #RRGGBBAA)")); continue };
                match TokenId::find(k) {
                    Some(id) => { m.tokens.retain(|x| x.0 != id.name()); m.tokens.push((id.name(), c)) }
                    None => l.warn(MANIFEST, &kp, crate::trq!("unknown core token; it is ignored")),
                }
            },
        }
    }
    if let Some(t) = o.get("roles") {
        let p = join(path, "roles");
        match t.as_object() {
            None => l.err(MANIFEST, &p, crate::trq!("expected an object")),
            Some(t) => for (k, v) in t {
                let kp = join(&p, k);
                let Some(c) = v.as_str().and_then(colour) else { l.err(MANIFEST, &kp, crate::trq!("expected a colour (#RRGGBB, #RRGGBBAA or #RRGGBB @ N%)")); continue };
                match crate::ui::theme::ROLES.iter().find(|r| r.0 == k) {
                    Some(r) => { m.roles.retain(|x| x.0 != r.0); m.roles.push((r.0, c)) }
                    None => l.err(MANIFEST, &kp, crate::trq!("unknown role (the colour names of views: win, card, text1, accent, ...)")),
                }
            },
        }
    }
    if let Some(t) = o.get("values") {
        let p = join(path, "values");
        match t.as_object() {
            None => l.err(MANIFEST, &p, crate::trq!("expected an object")),
            Some(t) => for (k, v) in t {
                let kp = join(&p, k);
                let val = match v { J::Number(n) => n.as_f64().map(|x| Value::Px(x as f32)), J::String(s) => colour(s).map(Value::Color), _ => None };
                match val { Some(x) if values::valid(k, x) => { m.values.retain(|y| y.0 != *k); m.values.push((k.clone(), x)) }
                    _ => l.err(MANIFEST, &kp, crate::trq!("unknown value, or a value of the wrong kind (a number of points or seconds, or a colour)")) }
            },
        }
    }
}

/// Checks and loads a package. The package comes back only when there is no error; warnings come with it. `user:` files
/// are not read (as if none had been imported); [`load_with`] reads them.
pub fn load(src: &Source) -> (Option<Package>, Vec<Finding>) { load_with(src, None) }

/// [`load`], reading `user:` files from `<user_root>/<id>/`.
pub fn load_with(src: &Source, user_root: Option<&Path>) -> (Option<Package>, Vec<Finding>) {
    let mut l = L { src, out: vec![], user: user_root.map(Path::to_path_buf), user_on: false, found: 0, wanted: 0 };
    let pkg = manifest(&mut l);
    let ok = !l.out.iter().any(|f| f.error);
    (pkg.filter(|_| ok), l.out)
}

fn manifest(l: &mut L) -> Option<Package> {
    let bytes = l.file(MANIFEST, "", JSON_MAX)?;
    let v: J = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(e) => { l.err(MANIFEST, &crate::trq!("line {{0}} column {{1}}", e.line(), e.column()), e.to_string()); return None }
    };
    let Some(o) = v.as_object() else { l.err(MANIFEST, "", crate::trq!("expected an object")); return None };
    l.known(o, "", &["schema", "id", "name", "version", "minWebox", "description", "authors", "homepage", "layout", "tokens", "values", "roles", "dark", "light", "fonts", "images", "icons", "sounds", "extends", "density", "presence", "dialog", "scrollbars", "popups", "kind", "userAssets", "avatarFallback"]);
    match o.get("schema").and_then(J::as_str) {
        Some(SCHEMA) => {}
        s => l.err(MANIFEST, "schema", crate::trq!("expected \"{{0}}\", found {{1}}", SCHEMA, s.unwrap_or("nothing"))),
    }
    let s = |k: &str| o.get(k).and_then(J::as_str).map(str::trim).unwrap_or_default().to_string();
    let (id, name, version) = (s("id"), s("name"), s("version"));
    if !valid_pkg(&id) { l.err(MANIFEST, "id", crate::trq!("expected a reverse-DNS id such as dev.example.nord")) }
    match o.get("userAssets") {
        None | Some(J::Bool(false)) => l.user = None,
        Some(J::Bool(true)) => { l.user_on = true; l.user = l.user.take().filter(|_| valid_pkg(&id)).map(|r| r.join(&id)); }
        Some(_) => { l.err(MANIFEST, "userAssets", crate::trq!("expected true or false")); l.user = None }
    }
    if name.is_empty() { l.err(MANIFEST, "name", crate::trq!("missing")) }
    if semver::Version::parse(&version).is_err() { l.err(MANIFEST, "version", crate::trq!("expected a version such as 1.0.0")) }
    if let Some(m) = o.get("minWebox") {
        match m.as_str().and_then(|m| semver::Version::parse(m).ok()) {
            None => l.err(MANIFEST, "minWebox", crate::trq!("expected a version such as 1.0.0")),
            Some(m) if semver::Version::parse(env!("CARGO_PKG_VERSION")).is_ok_and(|have| have < m) => l.err(MANIFEST, "minWebox", crate::trq!("needs Webox {{0}} or newer", m)),
            _ => {}
        }
    }
    let authors = match o.get("authors") {
        Some(J::Array(a)) => a.iter().filter_map(J::as_str).map(String::from).collect(),
        Some(J::String(s)) => vec![s.clone()],
        _ => vec![],
    };
    // The layout: the same pipeline as every layout (parse, validate, compile), its findings under its own file name.
    let layout = o.get("layout").and_then(|f| {
        let Some(rel) = f.as_str() else { l.err(MANIFEST, "layout", crate::trq!("expected a file name")); return None };
        // A built-in package's layout by name: the theme follows it when Webox changes it, instead of keeping a copy.
        let text = match rel.strip_prefix(BUILTIN) {
            Some(name) => match super::BUILTIN_LAYOUTS.iter().find(|b| b.0 == name) {
                Some(b) => b.1.to_string(),
                None => {
                    let known: Vec<&str> = super::BUILTIN_LAYOUTS.iter().map(|b| b.0).collect();
                    l.err(MANIFEST, "layout", crate::trq!("unknown built-in layout (known: {{0}})", known.join(", ")));
                    return None;
                }
            },
            None => String::from_utf8(l.file(rel, "layout", JSON_MAX)?).map_err(|_| l.err(rel, "", crate::trq!("not UTF-8 text"))).ok()?,
        };
        match crate::ui::layout::load(&text) {
            Ok((_, c)) => {
                for n in c.lens.iter().filter(|n| !crate::ui::layout::main::LENS.contains(&n.as_str())) {
                    l.warn(rel, "", crate::trq!("unknown length \"{{0}}\"; it is 0 (known: {{1}})", n, crate::ui::layout::main::LENS.join(", ")));
                }
                Some(text)
            }
            Err(errs) => { for e in errs { l.err(rel, &e.path, e.msg) } None }
        }
    });
    let (mut dark, mut light) = (Mode::default(), Mode::default());
    overrides(l, o, "", &mut dark);
    light.clone_from(&dark);
    for (k, m) in [("dark", &mut dark), ("light", &mut light)] {
        let Some(b) = o.get(k) else { continue };
        match b.as_object() {
            Some(b) => { l.known(b, k, &["tokens", "values", "roles"]); overrides(l, b, k, m) }
            None => l.err(MANIFEST, k, crate::trq!("expected an object")),
        }
    }
    let mut fonts = [None, None, None];
    if let Some(f) = o.get("fonts") {
        match f.as_object() {
            None => l.err(MANIFEST, "fonts", crate::trq!("expected an object")),
            Some(f) => {
                l.known(f, "fonts", &["body", "semibold", "bold"]);
                for (i, k) in ["body", "semibold", "bold"].into_iter().enumerate() {
                    let Some(v) = f.get(k) else { continue };
                    let p = join("fonts", k);
                    match v.as_str() {
                        Some(u) if u.contains("://") => l.err(MANIFEST, &p, crate::trq!("remote fonts are not allowed; bundle the font file")),
                        Some(u) if u.starts_with(USER) => if let Some(b) = l.user_file(&u[USER.len()..], &p, FONT_MAX) {
                            if ab_glyph::FontRef::try_from_slice(&b).is_ok() { fonts[i] = Some(b); l.found += 1 }
                            else { l.warn(MANIFEST, &p, format!("{u}: {}; {}", crate::trq!("not a TrueType or OpenType font"), crate::trq!("Webox's font stays"))) }
                        },
                        Some(rel) => if let Some(b) = l.file(rel, &p, FONT_MAX) {
                            if ab_glyph::FontRef::try_from_slice(&b).is_ok() { fonts[i] = Some(b) } else { l.err(MANIFEST, &p, format!("{rel}: {}", crate::trq!("not a TrueType or OpenType font"))) }
                        },
                        None => l.err(MANIFEST, &p, crate::trq!("expected a file name")),
                    }
                }
            }
        }
    }
    let mut images = vec![];
    if let Some(f) = o.get("images") {
        match f.as_object() {
            None => l.err(MANIFEST, "images", crate::trq!("expected an object")),
            Some(f) => for (k, v) in f {
                let p = join("images", k);
                match v.as_str() {
                    Some(u) if u.contains("://") => {
                        if image_url_ok(u) { images.push((k.clone(), Image::Remote(u.to_string()))) }
                        else { l.err(MANIFEST, &p, crate::trq!("an image address must be a fixed https:// URL without credentials or placeholders")) }
                    }
                    Some(rel) => if let Some(b) = l.file(rel, &p, IMAGE_MAX) {
                        if image::load_from_memory(&b).is_ok() { images.push((k.clone(), Image::Bundled(b))) } else { l.err(MANIFEST, &p, format!("{rel}: {}", crate::trq!("not a PNG, JPEG, GIF or WebP picture"))) }
                    },
                    None => l.err(MANIFEST, &p, crate::trq!("expected a file name or an https:// URL")),
                }
            },
        }
    }
    // Icons: name -> bundled SVG. Any problem with one icon is a warning and the built-in icon stays.
    let mut icons = vec![];
    if let Some(f) = o.get("icons") {
        match f.as_object() {
            None => l.err(MANIFEST, "icons", crate::trq!("expected an object")),
            Some(f) => for (k, v) in f {
                let p = join("icons", k);
                let Some(rel) = v.as_str() else { l.warn(MANIFEST, &p, crate::trq!("expected a file name; the built-in icon stays")); continue };
                if !crate::icons::known(k) { l.warn(MANIFEST, &p, crate::trq!("unknown icon name; it is ignored")); continue }
                if rel.contains("://") || !rel.to_ascii_lowercase().ends_with(".svg") { l.warn(MANIFEST, &p, crate::trq!("expected a bundled .svg file; the built-in icon stays")); continue }
                if let Some(u) = rel.strip_prefix(USER) {
                    let Some(b) = l.user_file(u, &p, IMAGE_MAX) else { continue };
                    match crate::icons::check_svg(&b) {
                        Ok(_) => { icons.push((k.clone(), b)); l.found += 1 }
                        Err(e) => l.warn(MANIFEST, &p, format!("{rel}: {e}; {}", crate::trq!("the built-in icon stays"))),
                    }
                    continue;
                }
                match l.src.read(rel, IMAGE_MAX).and_then(|b| crate::icons::check_svg(&b).map(|_| b)) {
                    Ok(b) => icons.push((k.clone(), b)),
                    Err(e) => l.warn(MANIFEST, &p, format!("{rel}: {e}; {}", crate::trq!("the built-in icon stays"))),
                }
            },
        }
    }
    // Sounds: Webox sound id -> a bundled or user: WAV, MP3, OGG or FLAC file. Any problem is a warning; Webox's sound stays.
    let mut sounds = vec![];
    if let Some(f) = o.get("sounds") {
        match f.as_object() {
            None => l.err(MANIFEST, "sounds", crate::trq!("expected an object")),
            Some(f) => for (k, v) in f {
                let p = join("sounds", k);
                let Some(rel) = v.as_str() else { l.warn(MANIFEST, &p, crate::trq!("expected a file name; Webox's sound stays")); continue };
                if !crate::media::sounds::THEME_SOUNDS.iter().any(|e| e.0 == k) { l.warn(MANIFEST, &p, crate::trq!("unknown sound name; it is ignored")); continue }
                let ext = rel.rsplit('.').next().map(str::to_ascii_lowercase);
                if rel.contains("://") || !matches!(ext.as_deref(), Some("wav" | "mp3" | "ogg" | "flac")) { l.warn(MANIFEST, &p, crate::trq!("expected a .wav, .mp3, .ogg or .flac file; Webox's sound stays")); continue }
                let user = rel.strip_prefix(USER);
                let bytes = match user {
                    Some(u) => match l.user_file(u, &p, SOUND_READ_MAX) { Some(b) => b, None => continue },
                    None => match l.src.read(rel, SOUND_READ_MAX) { Ok(b) => b, Err(e) => { l.warn(MANIFEST, &p, format!("{rel}: {e}; {}", crate::trq!("Webox's sound stays"))); continue } },
                };
                match crate::media::sounds::decode_theme_sound(bytes, ext.as_deref()) {
                    Ok(pcm) => { sounds.push((k.clone(), std::sync::Arc::new(pcm))); if user.is_some() { l.found += 1 } }
                    Err(e) => l.warn(MANIFEST, &p, format!("{rel}: {e}; {}", crate::trq!("Webox's sound stays"))),
                }
            },
        }
    }
    let base = o.get("extends").and_then(|v| {
        let b = v.as_str().and_then(crate::ThemeId::from_key).filter(|b| *b != crate::ThemeId::HighContrast);
        if b.is_none() { l.err(MANIFEST, "extends", crate::trq!("expected a Momentum theme such as MomentumDark or MomentumDefault")) }
        b
    });
    let density = o.get("density").and_then(|v| match v.as_str() {
        Some(d @ ("standard" | "compact")) => Some(crate::ui::theme::density::Density::from_key(d)),
        _ => { l.err(MANIFEST, "density", crate::trq!("expected \"standard\" or \"compact\"")); None }
    });
    let presence_dots = match o.get("presence").map(|v| v.as_str()) {
        None | Some(Some("badges")) => false,
        Some(Some("dots")) => true,
        _ => { l.err(MANIFEST, "presence", crate::trq!("expected \"badges\" or \"dots\"")); false }
    };
    let dialog_footer = match o.get("dialog").map(|v| v.as_str()) {
        None | Some(Some("webex")) => false,
        Some(Some("footer")) => true,
        _ => { l.err(MANIFEST, "dialog", crate::trq!("expected \"webex\" or \"footer\"")); false }
    };
    let scroll_thin = match o.get("scrollbars").map(|v| v.as_str()) {
        None | Some(Some("webex")) => false,
        Some(Some("thin")) => true,
        _ => { l.err(MANIFEST, "scrollbars", crate::trq!("expected \"webex\" or \"thin\"")); false }
    };
    let popups_flat = match o.get("popups").map(|v| v.as_str()) {
        None | Some(Some("webex")) => false,
        Some(Some("flat")) => true,
        _ => { l.err(MANIFEST, "popups", crate::trq!("expected \"webex\" or \"flat\"")); false }
    };
    let patch = match o.get("kind").map(|v| v.as_str()) {
        None | Some(Some("theme")) => false,
        Some(Some("patch")) => true,
        _ => { l.err(MANIFEST, "kind", crate::trq!("expected \"theme\" or \"patch\"")); false }
    };
    if patch {
        // A patch changes colours and values over whatever theme is in use; the rest belongs to a theme.
        for k in ["layout", "fonts", "icons", "sounds", "extends", "density", "presence", "dialog", "scrollbars", "popups", "userAssets", "avatarFallback"] {
            if o.contains_key(k) { l.err(MANIFEST, k, crate::trq!("a theme patch has only tokens, roles and values")) }
        }
    }
    let avatar_fallback = o.get("avatarFallback").and_then(|f| avatar_set(l, f));
    let user_assets = l.user_on.then(|| UserAssets { dir: l.user.clone().unwrap_or_default(), found: l.found, wanted: l.wanted });
    Some(Package { id, name, version, description: s("description"), authors, layout, user_assets, dark, light, fonts, images, icons, sounds, base, density, presence_dots, dialog_footer, scroll_thin, popups_flat, patch, avatar_fallback })
}

/// `avatarFallback`: a list of bundled or `user:` pictures (PNG, JPEG or WebP, 1024 px a side at most). The set is used only
/// when all of them are there, so a person's picture never moves to another while files are missing; a missing `user:` file
/// is no finding, a bad one a warning; a bad bundled one is an error.
fn avatar_set(l: &mut L, f: &J) -> Option<AvatarSet> {
    const KEY: &str = "avatarFallback";
    let Some(list) = f.as_array().filter(|a| !a.is_empty() && a.len() <= AVATAR_SET_MAX) else {
        l.err(MANIFEST, KEY, crate::trq!("expected a list of 1 to {{0}} picture files", AVATAR_SET_MAX));
        return None;
    };
    let mut pictures = vec![];
    for (i, v) in list.iter().enumerate() {
        let p = format!("{KEY}.{i}");
        let Some(rel) = v.as_str() else { l.err(MANIFEST, &p, crate::trq!("expected a file name")); continue };
        if rel.contains("://") { l.err(MANIFEST, &p, crate::trq!("remote pictures are not allowed here; bundle the file")); continue }
        let user = rel.strip_prefix(USER);
        let Some(b) = (match user { Some(u) => l.user_file(u, &p, IMAGE_MAX), None => l.file(rel, &p, IMAGE_MAX) }) else { continue };
        let ok = image::ImageReader::new(std::io::Cursor::new(&b)).with_guessed_format().ok()
            .filter(|r| matches!(r.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP)))
            .and_then(|r| r.into_dimensions().ok())
            .is_some_and(|(w, h)| w.max(h) <= AVATAR_SIDE_MAX && w.min(h) > 0)
            && image::load_from_memory(&b).is_ok();
        let msg = format!("{rel}: {}", crate::trq!("not a PNG, JPEG or WebP picture of at most {{0}} px a side", AVATAR_SIDE_MAX));
        match (ok, user.is_some()) {
            (true, u) => { if u { l.found += 1 } pictures.push(b) }
            (false, true) => l.warn(MANIFEST, &p, format!("{msg}; {}", crate::trq!("initials are shown"))),
            (false, false) => l.err(MANIFEST, &p, msg),
        }
    }
    (pictures.len() == list.len()).then(|| {
        let hash = pictures.iter().fold(0u64, |h, b| h.rotate_left(7) ^ crate::assets::photos::fallback::fnv1a(b));
        AvatarSet { pictures, hash }
    })
}
