//! Plugin repositories (Aniyomi-style extension repos, docs/plugins.md): the official repository plus ones the person adds, each an
//! index URL. Indexes are fetched when the Plugins page opens, on "Refresh", and once a day when "Automatically check for
//! updates" is on; downloads run on worker threads and report progress. Installing itself (moving the verified file into place and
//! loading it) happens on the UI thread through `Plugins::install`. The list of repositories, the auto-check switch and whether the
//! first-install warning was confirmed are kept in `plugin-repos.json` in the config folder; indexes are cached in `plugin-repos/`.
//! Each index's signature (`<index>.minisig`) is checked with the key built into Webox (sign.rs); plugins of an unsigned or
//! badly signed repository are only installed when the person allows unsigned repositories.
//! Theme packages (`"kind": "theme"`) come through the same indexes, checks and downloads; their zip is staged under the
//! themes root and handed to `Themes::install` (extras/themes), never loaded as a library.
pub mod index;
pub mod net;
pub mod sample;
pub mod sign;
pub mod store;
#[cfg(test)]
pub(crate) mod tests;

use index::{FileRef, IndexPlugin, Kind, RepoIndex};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// The official repository. Can be changed in plugin-repos.json (`official`) or with `WEBOX_PLUGIN_REPO`.
pub const OFFICIAL_URL: &str = "https://raw.githubusercontent.com/PianoNic/WeboxPlugins/repo/index.min.json";
const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub official: String,
    pub user: Vec<String>,
    pub auto_update: bool,
    /// Unix seconds of the last automatic check.
    pub last_check: u64,
    /// The "native code" warning was confirmed once (shown before the first install at all).
    pub warned: bool,
    /// Plugins of repositories whose index is not signed with Webox's key (or whose signature is wrong) may be installed.
    pub allow_unsigned: bool,
    /// Packages whose updates are installed without asking (off by default, turned on per plugin).
    pub auto_install: Vec<String>,
}
impl Default for Config {
    fn default() -> Self { Config { official: OFFICIAL_URL.into(), user: vec![], auto_update: true, last_check: 0, warned: false, allow_unsigned: false, auto_install: vec![] } }
}
impl Config {
    pub fn load(p: &Path) -> Config {
        let v: Value = std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let d = Config::default();
        let official = std::env::var("WEBOX_PLUGIN_REPO").ok().or_else(|| v["official"].as_str().map(String::from)).filter(|s| !s.is_empty());
        Config {
            official: official.unwrap_or(d.official),
            user: v["repos"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default(),
            auto_update: v["autoUpdate"].as_bool().unwrap_or(d.auto_update),
            last_check: v["lastCheck"].as_u64().unwrap_or(0),
            warned: v["warned"].as_bool().unwrap_or(false),
            allow_unsigned: v["allowUnsigned"].as_bool().unwrap_or(false),
            auto_install: v["autoInstall"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default(),
        }
    }
    pub fn save(&self, p: &Path) -> Result<(), String> {
        let v = json!({ "official": self.official, "repos": self.user, "autoUpdate": self.auto_update, "lastCheck": self.last_check, "warned": self.warned, "allowUnsigned": self.allow_unsigned, "autoInstall": self.auto_install });
        store::write_atomic(p, serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes())
    }
}

#[derive(Clone, Debug, Default)]
pub struct RepoState { pub url: String, pub index: Option<RepoIndex>, pub error: Option<String>, pub loading: bool,
    /// The index's signature (of the index shown).
    pub trust: sign::Trust }
impl RepoState {
    /// The index's name, else the URL's host and path.
    pub fn title(&self) -> String {
        self.index.as_ref().and_then(|i| i.name.clone()).unwrap_or_else(|| self.url.trim_start_matches("https://").to_string())
    }
}

/// One plugin offered by one repository.
#[derive(Clone, Debug)]
pub struct Avail { pub repo: String, pub repo_title: String, pub official: bool, pub plugin: IndexPlugin, pub compat: Result<FileRef, String>,
    /// The repository index's signature; `installable`: whether that lets it be installed (see `Repos::installable`).
    pub trust: sign::Trust, pub installable: bool }

/// A running download.
pub struct Job { pub pkg: String, pub version: String, pub done: Arc<AtomicU64>, pub total: Arc<AtomicU64> }
impl Job { pub fn fraction(&self) -> Option<f32> { let t = self.total.load(Ordering::Relaxed); (t > 0).then(|| self.done.load(Ordering::Relaxed) as f32 / t as f32) } }

enum Msg { Index(String, Result<(RepoIndex, sign::Trust), String>), Download(String, Kind, Result<(store::Installed, PathBuf), String>) }

/// What the window has to act on after `tick`.
pub enum Event {
    /// A plugin's verified download, for `Plugins::install`.
    Downloaded(store::Installed, PathBuf),
    /// A theme package's verified download, for `Themes::install`.
    ThemeDownloaded(store::Installed, PathBuf),
    Failed(String, String), UpdatesFound(usize),
    /// The index fetches finished: updates of plugins set to update automatically can start (`auto_updates`).
    Settled,
}

pub struct Repos {
    pub cfg: Config, pub states: Vec<RepoState>, pub jobs: Vec<Job>,
    cfg_path: PathBuf, cache_dir: PathBuf, root: PathBuf,
    /// Where theme packages are installed (`themes/` next to `root`, extras/themes).
    theme_root: PathBuf,
    policy: net::Policy,
    /// The public key index signatures are checked with (`sign::OFFICIAL_PUBLIC_KEY`; empty: not checked, warn only).
    key: &'static str,
    tx: Sender<Msg>, rx: Receiver<Msg>,
    /// --sample: offline demo indexes, no network, no installs.
    pub sample: bool,
    last_open: f64, auto_running: bool,
}

pub fn now_secs() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

impl Repos {
    pub fn new(config_dir: &Path, install_root: PathBuf, sample: bool) -> Repos {
        let cfg_path = config_dir.join("plugin-repos.json");
        let (tx, rx) = channel();
        let mut r = Repos { cfg: Config::load(&cfg_path), states: vec![], jobs: vec![], cfg_path, cache_dir: config_dir.join("plugin-repos"),
            theme_root: install_root.with_file_name("themes"), root: install_root, policy: net::Policy::strict(), key: sign::OFFICIAL_PUBLIC_KEY, tx, rx, sample, last_open: f64::NEG_INFINITY, auto_running: false };
        r.sync_states();
        if sample { sample::fill(&mut r); } else { r.load_cached(); }
        r
    }
    #[cfg(test)]
    pub fn with_policy(mut self, p: net::Policy) -> Repos { self.policy = p; self }
    #[cfg(test)]
    pub fn with_key(mut self, key: &'static str) -> Repos { self.key = key; self.load_cached(); self }

    pub fn urls(&self) -> Vec<String> { std::iter::once(self.cfg.official.clone()).chain(self.cfg.user.iter().cloned()).collect() }
    pub fn is_official(&self, url: &str) -> bool { url == self.cfg.official }
    fn save(&self) { if !self.sample { let _ = self.cfg.save(&self.cfg_path); } }

    fn sync_states(&mut self) {
        let urls = self.urls();
        self.states.retain(|s| urls.contains(&s.url));
        for u in urls { if !self.states.iter().any(|s| s.url == u) { self.states.push(RepoState { url: u, ..Default::default() }); } }
        let order = self.urls();
        self.states.sort_by_key(|s| order.iter().position(|u| *u == s.url));
    }
    /// Shows the cached copy of every index at once (before the network answers).
    fn load_cached(&mut self) {
        for s in &mut self.states {
            if let Some(c) = net::read_cache(&self.cache_dir, &s.url) {
                s.index = index::parse(&c.body).ok();
                s.trust = sign::verify(self.key, c.body.as_bytes(), net::read_cached_signature(&self.cache_dir, &s.url).as_deref());
            }
        }
    }

    /// The normalised URL of a repository the person wants to add, or why it can not be added (HTTPS only, an index .json
    /// file, not yet in the list).
    pub fn check_repo_url(&self, url: &str) -> Result<String, String> {
        let p = net::parse_url(url, self.policy)?;
        if !p.path().to_ascii_lowercase().ends_with(".json") { return Err(crate::trq!("The address must point to the index file (ending in .json, e.g. index.min.json)").into_owned()); }
        let u = p.to_string();
        if self.urls().contains(&u) { return Err(crate::trq!("This repository is already in the list").into_owned()); }
        Ok(u)
    }

    pub fn add_repo(&mut self, url: &str) -> Result<(), String> {
        let u = self.check_repo_url(url)?;
        self.cfg.user.push(u.clone());
        self.save();
        self.sync_states();
        self.refresh_one(&u);
        Ok(())
    }
    pub fn remove_repo(&mut self, url: &str) {
        self.cfg.user.retain(|u| u != url);
        self.save();
        self.sync_states();
    }
    pub fn set_auto_update(&mut self, on: bool) { self.cfg.auto_update = on; self.save(); }
    pub fn set_allow_unsigned(&mut self, on: bool) { self.cfg.allow_unsigned = on; self.save(); }
    /// Whether updates of `pkg` are installed without asking.
    pub fn auto_installs(&self, pkg: &str) -> bool { self.cfg.auto_install.iter().any(|p| p == pkg) }
    pub fn set_auto_install(&mut self, pkg: &str, on: bool) {
        self.cfg.auto_install.retain(|p| p != pkg);
        if on { self.cfg.auto_install.push(pkg.to_string()); }
        self.save();
    }
    /// Whether installing `a` shows the native-code warning first: before the first install at all, and before an install from a
    /// repository other than the official one, unless it updates a plugin installed from that same repository.
    pub fn needs_warning(&self, a: &Avail, installed_from: Option<&str>) -> bool {
        !self.cfg.warned || (!a.official && installed_from != Some(a.repo.as_str()))
    }
    /// The update `auto_updates` starts for one plugin: it is set to update automatically, nothing is downloading for it, and the
    /// install needs no warning (those wait for the person).
    fn auto_update_for(&self, pkg: &str, have: &str, from: &str) -> Option<Avail> {
        if !self.auto_installs(pkg) || self.job(pkg).is_some() { return None; }
        self.update_for(pkg, have, from).filter(|a| !self.needs_warning(a, Some(from)))
    }
    /// Updates to start now for the plugins set to update automatically. `installed`: (pkg, version, repo) as for `tick`.
    pub fn auto_updates(&self, installed: &[(String, String, String)]) -> Vec<Avail> {
        installed.iter().filter_map(|(p, v, r)| self.auto_update_for(p, v, r)).collect()
    }
    /// Whether index signatures are checked at all (a key is built in); otherwise only "not checked" is shown.
    pub fn signatures_checked(&self) -> bool { sign::enforced(self.key) }
    /// Whether the plugins of `s` may be installed: signed, or signatures not checked, or unsigned ones allowed.
    fn installable(&self, s: &RepoState) -> bool { s.trust.installable(self.key, self.cfg.allow_unsigned) }
    pub fn confirm_warning(&mut self) { self.cfg.warned = true; self.save(); }

    pub fn refresh(&mut self) { for u in self.urls() { self.refresh_one(&u); } }
    pub fn refresh_one(&mut self, url: &str) {
        if self.sample { return; }
        // Tests stay offline: only the in-process fixture on 127.0.0.1 is ever contacted.
        #[cfg(test)]
        if !url.starts_with("http://127.0.0.1") { return; }
        let Some(s) = self.states.iter_mut().find(|s| s.url == url) else { return };
        if s.loading { return; }
        s.loading = true;
        let (tx, url, dir, p, key) = (self.tx.clone(), url.to_string(), self.cache_dir.clone(), self.policy, self.key);
        std::thread::spawn(move || {
            let r = net::fetch_index(&url, &dir, p).and_then(|t| {
                // the signature is checked against exactly the bytes that are parsed
                let trust = sign::verify(key, t.as_bytes(), net::fetch_signature(&url, &dir, p).as_deref());
                index::parse(&t).map(|i| (i, trust))
            });
            let _ = tx.send(Msg::Index(url, r));
        });
    }
    /// Called when the Plugins page is drawn: refreshes when it was not shown a moment ago (= it was just opened).
    pub fn page_shown(&mut self, now: f64) {
        if now - self.last_open > 2.0 { self.refresh(); }
        self.last_open = now;
    }
    pub fn busy(&self) -> bool { !self.jobs.is_empty() || self.states.iter().any(|s| s.loading) }

    /// Every plugin of every repository, the official one first.
    pub fn available(&self) -> Vec<Avail> { self.offered().map(|(s, p)| self.avail(s, p)).collect() }
    /// Every (repository, plugin) pair, without copying anything.
    fn offered(&self) -> impl Iterator<Item = (&RepoState, &IndexPlugin)> {
        self.states.iter().filter_map(|s| s.index.as_ref().map(|i| (s, i))).flat_map(|(s, i)| i.plugins.iter().map(move |p| (s, p)))
    }
    fn avail(&self, s: &RepoState, p: &IndexPlugin) -> Avail {
        Avail { repo: s.url.clone(), repo_title: s.title(), official: s.url == self.cfg.official, plugin: p.clone(),
            compat: index::compatible(p, env!("CARGO_PKG_VERSION")).cloned(), trust: s.trust.clone(), installable: self.installable(s) }
    }
    /// The newest compatible version of `pkg` newer than `have`; the repository it was installed from wins a tie. Asked every
    /// frame per installed plugin on the Plugins page: only the winner is copied.
    pub fn update_for(&self, pkg: &str, have: &str, from: &str) -> Option<Avail> {
        self.offered().filter(|(s, p)| p.pkg == pkg && index::newer(&p.version, have) && index::compatible(p, env!("CARGO_PKG_VERSION")).is_ok() && self.installable(s))
            .max_by(|(sa, a), (sb, b)| semver::Version::parse(&a.version).ok().cmp(&semver::Version::parse(&b.version).ok()).then((sa.url == from).cmp(&(sb.url == from))))
            .map(|(s, p)| self.avail(s, p))
    }
    pub fn job(&self, pkg: &str) -> Option<&Job> { self.jobs.iter().find(|j| j.pkg == pkg) }

    /// Starts downloading `a` (the caller has shown the warnings). The file is verified on the worker thread.
    pub fn start_install(&mut self, a: &Avail) -> Result<(), String> {
        if self.sample { return Err(crate::trq!("No plugins are installed in sample mode").into_owned()); }
        let kind = a.plugin.kind;
        // The side-loading policy is about native code; a theme is data only.
        if kind == Kind::Plugin && crate::system::side_loading_protection() { return Err(super::plugins::policy_block_reason()); }
        let f = a.compat.clone()?;
        // the repository's current state decides, not the (possibly older) copy in `a`
        if !self.states.iter().find(|s| s.url == a.repo).is_some_and(|s| self.installable(s)) {
            return Err(crate::trq!("The repository's plugin list is not signed or its signature is wrong; it can only be installed when unsigned repositories are allowed (Settings > Plugins).").into_owned());
        }
        if self.job(&a.plugin.pkg).is_some() { return Err(crate::trq!("already downloading").into_owned()); }
        let url = net::resolve(&a.repo, &f.file, self.policy)?;
        let file = url.path_segments().and_then(|mut s| s.next_back()).unwrap_or_default().to_string();
        let ext = if kind == Kind::Theme { "zip" } else { std::env::consts::DLL_EXTENSION };
        if !index::valid_file_name(&file) || !file.ends_with(&format!(".{ext}")) {
            return Err(crate::trq!("unexpected file name '{{0}}'", file));
        }
        let inst = store::Installed { pkg: a.plugin.pkg.clone(), name: a.plugin.name.clone(), version: a.plugin.version.clone(), file,
            sha256: f.sha256.clone(), repo: a.repo.clone() };
        let stage = store::stage_dir(if kind == Kind::Theme { &self.theme_root } else { &self.root }, &inst.pkg)?;
        let job = Job { pkg: inst.pkg.clone(), version: inst.version.clone(), done: Default::default(), total: Arc::new(AtomicU64::new(f.size)) };
        let (done, total, tx, p) = (job.done.clone(), job.total.clone(), self.tx.clone(), self.policy);
        self.jobs.push(job);
        std::thread::spawn(move || {
            let dest = stage.join(&inst.file);
            let r = net::download(&url, &f, &dest, p, &done, &total).map(|_| (inst.clone(), dest));
            if r.is_err() { let _ = std::fs::remove_dir_all(&stage); }
            let _ = tx.send(Msg::Download(inst.pkg, kind, r));
        });
        Ok(())
    }

    /// Collects finished work; starts the daily check when it is due. `installed`: (pkg, version, repo) of repository plugins.
    pub fn tick(&mut self, installed: &[(String, String, String)]) -> Vec<Event> {
        let mut ev = vec![];
        let mut indexed = false;
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Index(url, r) => if let Some(s) = self.states.iter_mut().find(|s| s.url == url) {
                    s.loading = false;
                    indexed = true;
                    match r { Ok((i, t)) => { s.index = Some(i); s.trust = t; s.error = None; } Err(e) => s.error = Some(e) }
                },
                Msg::Download(pkg, kind, r) => {
                    self.jobs.retain(|j| j.pkg != pkg);
                    ev.push(match r {
                        Ok((i, p)) if kind == Kind::Theme => Event::ThemeDownloaded(i, p),
                        Ok((i, p)) => Event::Downloaded(i, p),
                        Err(e) => Event::Failed(pkg, e),
                    });
                }
            }
        }
        if self.auto_running && !self.states.iter().any(|s| s.loading) {
            self.auto_running = false;
            // the ones downloading or installing themselves are announced once they are installed
            let n = installed.iter().filter(|(p, v, r)| self.job(p).is_none() && self.update_for(p, v, r).is_some() && self.auto_update_for(p, v, r).is_none()).count();
            if n > 0 { ev.push(Event::UpdatesFound(n)); }
        }
        if indexed && !self.states.iter().any(|s| s.loading) { ev.push(Event::Settled); }
        if !self.sample && self.cfg.auto_update && !installed.is_empty() && now_secs().saturating_sub(self.cfg.last_check) >= DAY {
            self.cfg.last_check = now_secs();
            self.save();
            self.auto_running = true;
            self.refresh();
        }
        ev
    }
}
