//! Theme packages (docs/plugins.md, "Themes"; docs/theming-engine.md, phase 7): data-only packages that change the layout,
//! colours, values and fonts. Nothing of a theme runs: it is parsed, checked ([`package::load`]) and applied by Webox.
//!
//! Sources: repository installs (`kind: "theme"`, one `"any"` zip) kept as `<root>/<pkg>/<version>/<file>.zip` with the same
//! store as plugins (staging, SHA-256 pinned in `installed.json`, checked again before every load), and one development folder
//! (`WEBOX_UI_DEV=<dir>` or "Open a theme folder"), which is watched and reloaded when a file changes. `<root>` is the plugin
//! root's sibling `themes/`, so the plugin loader never sees a theme file.
//!
//! Built-in packages ship inside Webox (`themes/` in the repository, embedded at build time) and are loaded like any other:
//! Night Chat (docs/data-api.md §9) is one.
//!
//! A package with an error is never applied: the last good version of it stays (on first load, the built-in look), and its
//! findings show on the Themes page. Remote images (static https URLs declared in the manifest) are fetched once, without
//! cookies, and cached in `<config>/theme-images/`.
//!
//! A theme with `"userAssets": true` reads `user:` fonts and icons from `<config>/themes-user/<id>/` ([`user_root`]). That
//! folder belongs to the person, not to the package: updates, uninstalling and installing again leave it alone. Plugins get
//! its path (`themes.user_assets_dir`) and ask for a reload after filling it (`themes.reload`, [`Themes::reload`]).
pub mod discord_app_icons;
pub mod discord_schemes;
pub mod import_discord;
pub mod package;
pub mod zip;
#[cfg(test)]
mod tests;

use crate::extras::plugin_repo::{net, store};
pub use package::{Finding, Image, Package, Source};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The built-in WebCord theme (docs/data-api.md §9; its code names stay "Night Chat", its former name).
pub const NIGHT_CHAT: &str = "dev.webox.themes.night-chat";
/// The built-in Discord theme: WebCord's layout in Discord's colours, with Discord's font, icons and sounds as user assets that
/// Webox imports from discord.com on this computer ([`import_discord`]).
pub const DISCORD: &str = "dev.webox.themes.discord";

/// The built-in packages' layouts, which a theme can also name as `"layout": "webox:<name>"`.
pub const BUILTIN_LAYOUTS: &[(&str, &str)] = &[("night-chat", include_str!("../../../themes/night-chat/layout.json"))];

/// The built-in packages' files: (id, (manifest, other files by package path)). No Discord file is among them: the Discord theme
/// names its font, icons and sounds as `user:` files.
const BUILTIN: &[(&str, &[(&str, &str)])] = &[
    (NIGHT_CHAT, &[(package::MANIFEST, include_str!("../../../themes/night-chat/webox-ui.json")), ("layout.json", BUILTIN_LAYOUTS[0].1)]),
    (DISCORD, &[(package::MANIFEST, include_str!("../../../themes/discord/webox-ui.json"))]),
];

fn builtin_source(files: &[(&str, &str)]) -> Source { Source::Zip(files.iter().map(|(n, b)| (n.to_string(), b.as_bytes().to_vec())).collect()) }

/// The built-in packages, checked like any other (the tests keep them free of findings), without user assets.
#[cfg_attr(not(test), allow(dead_code))] // the tests check every built-in package
pub fn builtin() -> Vec<(Option<Package>, Vec<Finding>)> { BUILTIN.iter().map(|(_, files)| package::load(&builtin_source(files))).collect() }

/// Settings key: the person's theme patches in order, later ones winning: patch packages by id (listed = on) and design
/// plugins as `"plugin:<key>"` (their switch on the Plugins page turns them on; the list only orders them).
pub const PATCHES: &str = "ui_theme_patches";

/// One entry of the patch order.
#[derive(Clone, Debug, PartialEq)]
pub enum PatchRef { Package(String), Plugin(String) }
impl PatchRef {
    pub fn key(&self) -> String { match self { PatchRef::Package(id) => id.clone(), PatchRef::Plugin(k) => format!("plugin:{k}") } }
}

/// The patches in the person's order: the stored list (unknown packages and plugins that are off left out, repeats once),
/// then the enabled plugins it does not name, in plugin order. Plugins without design hooks cost nothing: the adapter gets
/// nothing from them.
pub fn patch_order(stored: &serde_json::Value, is_patch: impl Fn(&str) -> bool, plugins: &[String]) -> Vec<PatchRef> {
    let mut out: Vec<PatchRef> = vec![];
    for s in stored.as_array().into_iter().flatten().filter_map(|v| v.as_str()) {
        let r = match s.strip_prefix("plugin:") {
            Some(k) if plugins.iter().any(|p| p == k) => PatchRef::Plugin(k.to_string()),
            None if is_patch(s) => PatchRef::Package(s.to_string()),
            _ => continue,
        };
        if !out.contains(&r) { out.push(r) }
    }
    for k in plugins { let r = PatchRef::Plugin(k.clone()); if !out.contains(&r) { out.push(r) } }
    out
}

/// A package as last loaded: the last good version (if any) and the findings of the last attempt.
#[derive(Default)]
pub struct Entry { pub pkg: Option<Arc<Package>>, pub findings: Vec<Finding> }

/// Where the themes' user-assets folders live: `<config>/themes-user/<theme id>/`.
pub fn user_root(config: &Path) -> PathBuf { config.join("themes-user") }

pub struct Themes {
    pub root: PathBuf,
    /// [`user_root`].
    pub user_root: PathBuf,
    images_dir: PathBuf,
    /// Repository installs.
    pub installed: Vec<store::Installed>,
    /// The development folder and the id its manifest had at the last load.
    pub dev: Option<(PathBuf, String)>,
    /// Loaded packages by id.
    pub entries: HashMap<String, Entry>,
    /// The ids of the built-in packages, in the order the Themes page lists them.
    pub builtin: Vec<String>,
    /// The enabled plugins whose design hooks gave something at the last theme resolution (listed as patches).
    pub design: Vec<String>,
    /// The id of the applied package; `None` is the built-in look.
    pub active: Option<String>,
    /// Bumped whenever what is applied changes; the window applies layout and fonts when it differs from `applied`.
    pub gen: u64, pub applied: u64,
    /// The window has started the packages (`App::start_themes`); a package's fonts are installed.
    pub started: bool, pub fonts_on: bool,
    watch: Option<(Arc<AtomicBool>, Arc<AtomicBool>)>,
    fetching: HashSet<String>,
    /// The Discord theme's import running in the background (`import_discord`): its answer, and whether to say when it is done.
    pub import: Option<(std::sync::mpsc::Receiver<import_discord::Done>, bool)>,
    /// The import was looked at since the Discord theme became active (once per start and per choice).
    pub import_looked: bool,
    /// The Discord theme's colour schemes (`discord_schemes`), read from its imported files whenever it loads.
    pub discord_schemes: Arc<Vec<discord_schemes::Scheme>>,
    /// The Discord theme's app icons (`discord_app_icons`), read with the schemes.
    pub discord_app_icons: Arc<Vec<discord_app_icons::AppIcon>>,
    sample: bool,
}

impl Themes {
    pub fn new(config: &Path, plugin_root: &Path, sample: bool) -> Themes {
        let root = plugin_root.with_file_name("themes");
        if !sample { store::clean(&root); }
        let mut t = Themes { installed: if sample { vec![] } else { store::read(&root) }, root, user_root: user_root(config), images_dir: config.join("theme-images"), dev: None,
            entries: HashMap::new(), builtin: vec![], design: vec![], active: None, gen: 0, applied: 0, started: false, fonts_on: false, watch: None, fetching: HashSet::new(), sample, import: None, import_looked: false, discord_schemes: Arc::default(), discord_app_icons: Arc::default() };
        // The built-in packages, with their user assets. A repository install of a theme that is built in now (the Discord theme
        // was one) gives way to it; the person's choice and imported files keep their id.
        for (id, _) in BUILTIN {
            t.builtin.push(id.to_string());
            if !sample && t.installed.iter().any(|i| i.pkg == *id) { let _ = store::remove(&t.root, id); t.installed.retain(|i| i.pkg != *id); }
            t.load(id);
        }
        t
    }

    /// A loaded patch package by id.
    pub fn patch_pkg(&self, id: &str) -> Option<Arc<Package>> { self.entries.get(id)?.pkg.clone().filter(|p| p.patch) }

    /// The applied package.
    pub fn active_pkg(&self) -> Option<Arc<Package>> { self.active.as_ref().and_then(|id| self.entries.get(id)?.pkg.clone()) }

    fn source(&self, id: &str) -> Result<Source, String> {
        if let Some((d, _)) = self.dev.as_ref().filter(|d| d.1 == id) { return Ok(Source::Dir(d.clone())); }
        if let Some((_, files)) = BUILTIN.iter().find(|b| b.0 == id) { return Ok(builtin_source(files)); }
        let i = self.installed.iter().find(|i| i.pkg == id).ok_or_else(|| crate::trq!("not installed").into_owned())?;
        let p = store::verify(&self.root, i)?;
        Ok(Source::Zip(zip::read(&std::fs::read(p).map_err(|e| e.to_string())?)?))
    }

    /// (Re)loads `id`. A version with errors keeps the last good one; returns whether a good version is there.
    pub fn load(&mut self, id: &str) -> bool {
        let (pkg, findings) = match self.source(id) {
            Ok(src) => package::load_with(&src, Some(&self.user_root)),
            Err(e) => (None, vec![Finding { error: true, file: package::MANIFEST.into(), path: String::new(), msg: e }]),
        };
        if id == DISCORD {
            self.discord_schemes = Arc::new(discord_schemes::load(&self.user_root.join(DISCORD)));
            self.discord_app_icons = Arc::new(discord_app_icons::load(&self.user_root.join(DISCORD)));
        }
        let e = self.entries.entry(id.to_string()).or_default();
        if let Some(p) = pkg { e.pkg = Some(Arc::new(p)); }
        e.findings = findings;
        e.pkg.is_some()
    }

    /// Loads `id` again if it has files on disk (its user assets may have changed) and re-applies it when it is the active
    /// one. Returns whether it was reloaded.
    pub fn reload(&mut self, id: &str) -> bool {
        if !self.on_disk(id) { return false; }
        self.load(id);
        if self.active.as_deref() == Some(id) { self.gen += 1; }
        true
    }

    /// Adds a package that has no files on disk (a built-in theme, or one made in code). [`Themes::select`] applies it by id.
    #[cfg_attr(not(test), allow(dead_code))] // the hook for packages made in code
    pub fn add(&mut self, p: Package) { self.entries.insert(p.id.clone(), Entry { pkg: Some(Arc::new(p)), findings: vec![] }); }

    /// Whether `id` can be loaded again (the development folder, a repository install or a built-in package, whose user assets
    /// may have changed), unlike one from [`Themes::add`].
    fn on_disk(&self, id: &str) -> bool {
        self.dev.as_ref().is_some_and(|d| d.1 == id) || self.installed.iter().any(|i| i.pkg == id) || BUILTIN.iter().any(|b| b.0 == id)
    }

    /// Applies `id` (`None`: the built-in look), loading it again from disk first. A package that never loaded without errors
    /// is not applied.
    pub fn select(&mut self, id: Option<&str>) -> Result<(), String> {
        let good = |me: &mut Self, id: &str| if me.on_disk(id) { me.load(id) } else { me.entries.get(id).is_some_and(|e| e.pkg.is_some()) };
        let r = match id {
            Some(id) if good(self, id) && self.entries[id].pkg.as_ref().is_some_and(|p| p.patch) => Err(id.to_string()),
            Some(id) if good(self, id) => { self.active = Some(id.to_string()); Ok(()) }
            Some(id) => { self.active = None; Err(id.to_string()) }
            None => { self.active = None; Ok(()) }
        };
        self.gen += 1;
        r
    }

    /// Uses `dir` as the development folder (watched; `None` stops). Returns the id its manifest names, if it has one.
    pub fn set_dev(&mut self, dir: Option<PathBuf>, ctx: Option<&eframe::egui::Context>) -> Option<String> {
        if let Some((_, stop)) = self.watch.take() { stop.store(true, Ordering::Relaxed); }
        if let Some((_, id)) = self.dev.take() {
            self.entries.remove(&id);
            if self.active.as_deref() == Some(id.as_str()) { let _ = self.select(None); }
        }
        let dir = dir?;
        let id = manifest_id(&dir).unwrap_or_else(|| format!("folder:{}", dir.display()));
        self.dev = Some((dir.clone(), id.clone()));
        self.load(&id);
        if let Some(ctx) = ctx { self.watch = Some(watch(dir, ctx.clone())); }
        Some(id)
    }

    /// Per frame: reloads the development folder after a change. Returns its name when the new version has an error.
    pub fn tick(&mut self) -> Option<String> {
        if !self.watch.as_ref().is_some_and(|w| w.0.swap(false, Ordering::Relaxed)) { return None; }
        let (dir, old) = self.dev.clone()?;
        // The edit may have changed the id: the entry (its last good version) and the selection move with it.
        let id = manifest_id(&dir).unwrap_or_else(|| old.clone());
        if id != old {
            if let Some(e) = self.entries.remove(&old) { self.entries.insert(id.clone(), e); }
            if self.active.as_deref() == Some(old.as_str()) { self.active = Some(id.clone()); }
        }
        self.dev = Some((dir, id.clone()));
        let ok = self.load(&id) && self.entries[&id].findings.iter().all(|f| !f.error);
        if self.active.as_deref() == Some(id.as_str()) { self.gen += 1; }
        (!ok).then_some(id)
    }

    /// Moves a verified download into place after checking the package: a theme with errors, or whose manifest id is not the
    /// repository's package id, is refused and the installed version stays.
    pub fn install(&mut self, inst: store::Installed, staged: &Path) -> Result<(), String> {
        let discard = || { if let Some(d) = staged.parent() { let _ = std::fs::remove_dir_all(d); } };
        let checked = std::fs::read(staged).map_err(|e| e.to_string()).and_then(|b| {
            if !store::sha256_file(staged).is_ok_and(|h| h.eq_ignore_ascii_case(&inst.sha256)) { return Err(crate::trq!("Checksum (SHA-256) does not match; not installed").into_owned()); }
            let (pkg, findings) = package::load(&Source::Zip(zip::read(&b)?));
            match pkg {
                Some(p) if p.id == inst.pkg => Ok(()),
                Some(p) => Err(crate::trq!("The theme's id {{0}} is not the repository's {{1}}", p.id, inst.pkg)),
                None => Err(findings.iter().find(|f| f.error).map(|f| f.to_string()).unwrap_or_default()),
            }
        });
        if let Err(e) = checked { discard(); return Err(e); }
        let old = self.installed.iter().find(|i| i.pkg == inst.pkg).cloned();
        let c = store::commit(&self.root, staged, &inst).inspect_err(|_| discard())?;
        store::finish(&self.root, &inst, old.as_ref(), c)?;
        self.installed = store::read(&self.root);
        if self.active.as_deref() == Some(inst.pkg.as_str()) { let _ = self.select(Some(&inst.pkg)); } else { self.entries.remove(&inst.pkg); }
        Ok(())
    }

    pub fn uninstall(&mut self, pkg: &str) -> Result<(), String> {
        store::remove(&self.root, pkg)?;
        self.installed.retain(|i| i.pkg != pkg);
        self.entries.remove(pkg);
        if self.active.as_deref() == Some(pkg) { let _ = self.select(None); }
        Ok(())
    }

    /// The bytes of an image: bundled ones at once, remote ones from the cache, else fetched once on a worker thread
    /// (the window repaints when it arrives).
    pub fn image(&mut self, img: &Image, ctx: &eframe::egui::Context) -> Option<Vec<u8>> {
        let url = match img { Image::Bundled(b) => return Some(b.clone()), Image::Remote(u) => u };
        let file = self.images_dir.join(net::hex(&<sha2::Sha256 as sha2::Digest>::digest(url.as_bytes())[..16]));
        if let Ok(b) = std::fs::read(&file) { return Some(b); }
        if self.sample || !self.fetching.insert(url.clone()) { return None; }
        let (url, dir, ctx) = (url.clone(), self.images_dir.clone(), ctx.clone());
        std::thread::spawn(move || {
            let got = net::parse_url(&url, net::Policy::strict()).and_then(|u| net::fetch_small(&u, 4 << 20, net::Policy::strict()));
            if let Ok(b) = got.and_then(|b| image::load_from_memory(&b).map(|_| b).map_err(|e| e.to_string())) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = store::write_atomic(&file, &b);
                ctx.request_repaint();
            }
        });
        None
    }
}

/// The id a folder's manifest names, read without checking the rest.
fn manifest_id(dir: &Path) -> Option<String> {
    let b = Source::Dir(dir.to_path_buf()).read(package::MANIFEST, 1 << 20).ok()?;
    serde_json::from_slice::<serde_json::Value>(&b).ok()?["id"].as_str().map(String::from)
}

/// Polls the folder's file times once a second (no new dependency); sets the flag and wakes the window on a change.
fn watch(dir: PathBuf, ctx: eframe::egui::Context) -> (Arc<AtomicBool>, Arc<AtomicBool>) {
    let (changed, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (c, s) = (changed.clone(), stop.clone());
    std::thread::spawn(move || {
        let mut last = stamp(&dir);
        while !s.load(Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let now = stamp(&dir);
            if now != last { last = now; c.store(true, Ordering::Relaxed); ctx.request_repaint(); }
        }
    });
    (changed, stop)
}

/// Every file's path, size and modification time below `dir` (two levels deep, at most 2000 files).
fn stamp(dir: &Path) -> Vec<(PathBuf, u64, Option<std::time::SystemTime>)> {
    let mut out = vec![];
    let mut todo = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten().take(2000) {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { if depth < 2 { todo.push((e.path(), depth + 1)) } } else { out.push((e.path(), m.len(), m.modified().ok())) }
        }
    }
    out.sort();
    out
}

/// `webox --lint-ui <path>`: a package folder, its `webox-ui.json`, a package zip, or a single layout file. Prints every
/// finding with its file and JSON path; the exit code is 1 when there is an error, 2 when the path cannot be read.
pub fn lint_cli(path: Option<&str>) -> i32 {
    let Some(path) = path else { eprintln!("usage: webox --lint-ui <theme folder | webox-ui.json | theme.zip | layout.json>"); return 2 };
    let p = Path::new(path);
    let findings = if p.is_dir() || p.file_name().is_some_and(|n| n == package::MANIFEST) {
        package::load(&Source::Dir(if p.is_dir() { p.to_path_buf() } else { p.parent().unwrap_or(Path::new(".")).to_path_buf() })).1
    } else {
        let Ok(b) = std::fs::read(p) else { eprintln!("{path}: cannot be read"); return 2 };
        if b.starts_with(b"PK") {
            match zip::read(&b) { Ok(m) => package::load(&Source::Zip(m)).1, Err(e) => vec![Finding { error: true, file: path.into(), path: String::new(), msg: e }] }
        } else {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            match crate::ui::layout::load(&String::from_utf8_lossy(&b)) {
                Ok(_) => vec![],
                Err(errs) => errs.into_iter().map(|e| Finding { error: true, file: name.clone(), path: e.path, msg: e.msg }).collect(),
            }
        }
    };
    for f in &findings { println!("{f}"); }
    let errors = findings.iter().filter(|f| f.error).count();
    println!("{errors} error(s), {} warning(s)", findings.len() - errors);
    i32::from(errors > 0)
}
