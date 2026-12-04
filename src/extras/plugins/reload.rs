//! Finding the plugins again ("Reload" on the plugins page, and the start) without making the window wait.
//!
//! The slow parts run on a worker: stopping and unloading the loaded plugins (a plugin's `stop` may wait for its own threads
//! and processes), reading the folders and installed.json, hashing the repository installs (`store::Hashes`, so an unchanged
//! library is hashed once per run of Webox) and opening the libraries (the system's loader, and on Windows the virus scanner
//! that reads a new library first). Only what has to happen on the UI thread waits for the worker's answer, a frame later:
//! making each instance and its `start` (plugin events and `start` are UI-thread calls, docs/plugins.md).
//!
//! While it runs the list keeps its entries (unloaded, so no event reaches them) and the page shows "Reloading…".
//! Anything that changes the list (switching, installing, uninstalling) first waits for a running reload ([`Plugins::settle`]).
use super::*;
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// A loaded plugin handed to the worker to be stopped and unloaded.
struct Unloading { enabled: bool, l: Loaded }
// SAFETY: once handed over, nothing on the UI thread reaches the instance or its host context any more (its entry holds no
// `Loaded`, its views, chats and data subscriptions are forgotten and its camera hooks released); the worker is its only user
// until the library is unloaded. `stop` and `destroy` are not tied to a thread (docs/plugins.md, "Reload").
unsafe impl Send for Unloading {}

/// One library the worker found, in list order.
struct Found {
    file: PathBuf, key: String, source: Option<store::Installed>, enabled: bool, error: Option<String>,
    /// Opened (switched on, allowed and verified): the library and its contract's minor version, or why it did not open.
    lib: Option<Result<(libloading::Library, u16), String>>,
}

/// Where a reload's time went, on the worker.
#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Times { pub stop: Duration, pub verify: Duration, pub open: Duration, pub total: Duration }

/// The worker's answer.
pub(super) struct Scanned { state: Map<String, Value>, found: Vec<Found>, pub(super) times: Times }

/// A reload on its worker.
pub(crate) struct Running { rx: mpsc::Receiver<Scanned>, announce: bool, old_keys: Vec<String> }

/// What the worker needs: no reference into `Plugins`.
struct Job { old: Vec<Unloading>, clean: bool, install_root: PathBuf, dirs: Vec<PathBuf>, state_file: PathBuf, hashes: store::Hashes }

impl Job {
    fn run(self) -> Scanned {
        let t0 = Instant::now();
        let mut t = Times::default();
        for u in self.old {
            // as `unload`: the camera hooks went on the UI thread; stop if running, destroy, then the library goes (drop order)
            if u.enabled { u.l.stop() }
            (u.l.c.destroy)(u.l.inst);
        }
        t.stop = t0.elapsed();
        if self.clean { store::clean(&self.install_root); }
        let state = read_json(&self.state_file);
        let protect = crate::system::side_loading_protection();
        let exe_dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
        let mut seen = HashSet::new();
        let mut found = vec![];
        let open_timed = |file: &Path, t: &mut Times| { let o = Instant::now(); let r = open(file); t.open += o.elapsed(); r };
        // Repository installs first: their file name wins over a loose copy of the same plugin.
        for inst in store::read(&self.install_root) {
            let file = store::path_of(&self.install_root, &inst);
            seen.insert(stem_of(&file));
            let mut enabled = state.get(&inst.pkg).and_then(Value::as_bool).unwrap_or(true);
            let mut error = None;
            // Opening runs the library's code: a switched-off plugin is listed from its install record and opened when switched on.
            if protect { error = Some(policy_block_reason()); enabled = false; }
            else {
                let v = Instant::now();
                if let Err(x) = store::verify_with(&self.install_root, &inst, &self.hashes) { error = Some(x); enabled = false; }
                t.verify += v.elapsed();
            }
            let lib = (enabled && error.is_none()).then(|| open_timed(&file, &mut t));
            found.push(Found { file, key: inst.pkg.clone(), source: Some(inst), enabled, error, lib });
        }
        let ext = std::env::consts::DLL_EXTENSION;
        for dir in &self.dirs {
            let shipped = exe_dir.as_ref().is_some_and(|x| is_shipped(dir, x));
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == ext)).collect();
            files.sort();
            for file in files {
                let key = stem_of(&file);
                if !seen.insert(key.clone()) { continue; }
                let mut enabled = state.get(&key).and_then(Value::as_bool).unwrap_or(false);
                let mut error = None;
                // With the side-loading policy on, nothing side-loaded runs. Switched off: listed by its file name only.
                if protect && !shipped { error = Some(policy_block_reason()); enabled = false; }
                let lib = (enabled && error.is_none()).then(|| open_timed(&file, &mut t));
                found.push(Found { file, key, source: None, enabled, error, lib });
            }
        }
        t.total = t0.elapsed();
        Scanned { state, found, times: t }
    }
}

impl Plugins {
    /// "Reload": finds the plugins again on the worker; [`Plugins::poll_reload`] puts them in place. `announce`: the answer says
    /// so (the page shows "Plugins reloaded"). Does nothing while a reload runs.
    pub fn start_reload(&mut self, announce: bool) { self.begin(announce, false) }

    /// Whether a reload is running (the page's button waits).
    pub fn reloading(&self) -> bool { self.reload.is_some() }

    /// Every frame: puts the plugins of a finished reload in place and starts them. `Some(announce)` once it did.
    pub fn poll_reload(&mut self) -> Option<bool> {
        let r = self.reload.as_ref()?;
        match r.rx.try_recv() {
            Ok(s) => { let r = self.reload.take()?; let announce = r.announce; self.apply(r, s); Some(announce) }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => { self.reload = None; None } // the worker panicked: the list stays unloaded
        }
    }

    /// Waits for a running reload and puts its plugins in place (before anything else changes the list).
    pub(super) fn settle(&mut self) -> Option<Times> {
        let r = self.reload.take()?;
        let s = r.rx.recv().ok()?;
        let times = s.times;
        self.apply(r, s);
        Some(times)
    }

    /// Hands the loaded plugins to a new worker. `clean`: also clear left-over install staging folders (only at the start: a
    /// download may be staging while "Reload" runs).
    pub(super) fn begin(&mut self, announce: bool, clean: bool) {
        if let Some(r) = &mut self.reload { r.announce |= announce; return; }
        self.generation += 1;
        let state = read_json(&self.state_file);
        let (mut old, mut keep, mut old_keys) = (vec![], vec![], vec![]);
        for mut e in std::mem::take(&mut self.list) {
            if e.builtin { continue; }
            self.hub.forget(&e.key);
            lock(&self.views).forget(&e.key);
            if let Some(l) = e.loaded.take() {
                // the camera hooks first: no frame filter may run while (or after) the plugin stops
                crate::media::camera::hook::release(&e.key);
                old.push(Unloading { enabled: e.enabled, l });
            }
            old_keys.push(e.key.clone());
            keep.push(e);
        }
        self.list = self.builtin_entries(&state);
        self.list.extend(keep);
        let job = Job { old, clean, install_root: self.install_root.clone(), dirs: self.dirs.clone(), state_file: self.state_file.clone(), hashes: self.hashes.clone() };
        let (tx, rx) = mpsc::channel();
        let work = move || { let _ = tx.send(job.run()); crate::ui::wake(); };
        // (No thread: the answer never comes and the list stays unloaded, as after a failed load.)
        let _ = std::thread::Builder::new().name("plugin-reload".into()).spawn(work);
        self.reload = Some(Running { rx, announce, old_keys });
    }

    /// The worker's answer, on the UI thread: the found libraries become entries, the switched-on ones are made and started.
    fn apply(&mut self, r: Running, s: Scanned) {
        self.generation += 1;
        self.list.retain(|e| e.builtin);
        // What the old instances left while stopping (a last status, a progress card) goes with them.
        for k in r.old_keys.iter().chain(s.found.iter().map(|f| &f.key)) {
            self.hub.forget(k); lock(&self.views).forget(k); lock(&self.chats).forget(k); lock(&self.tasks).forget(k);
        }
        let mut versions = vec![];
        for f in s.found {
            let mut e = Self::entry(f.file, &f.key, &s.state, f.source);
            e.enabled = f.enabled;
            e.error = f.error;
            match f.lib {
                Some(Ok((lib, minor))) => self.start_lib(&mut e, &f.key, lib, minor),
                Some(Err(x)) => { e.error = Some(x); e.enabled = false; }
                None => {}
            }
            let v = e.source.as_ref().map_or(e.version.as_str(), |i| i.version.as_str());
            versions.push(format!("{} version: {}", e.file.display(), if v.is_empty() { "unknown" } else { v }));
            self.list.push(e);
        }
        let t = s.times;
        versions.push(format!("plugin reload: {} ms (stop {} ms, verify {} ms, open {} ms)", t.total.as_millis(), t.stop.as_millis(), t.verify.as_millis(), t.open.as_millis()));
        // "<file> version: <version>" for every library, written off the UI thread.
        if let Some(cfg) = self.state_file.parent().map(Path::to_path_buf) {
            let _ = std::thread::Builder::new().name("plugin-log".into()).spawn(move || crate::system::host_log_append(&cfg, &versions));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    static STOPPED_OFF_UI: AtomicBool = AtomicBool::new(false);
    static UI: Mutex<Option<std::thread::ThreadId>> = Mutex::new(None);

    /// A plugin whose `stop` takes 600 ms (a child process that ends slowly).
    #[derive(Default)]
    struct Slow;
    impl collabhost_plugin_api::Plugin for Slow {
        const NAME: &'static str = "Slow"; const AUTHOR: &'static str = ""; const VERSION: &'static str = ""; const DESCRIPTION: &'static str = "";
        fn stop(&mut self) {
            std::thread::sleep(Duration::from_millis(600));
            STOPPED_OFF_UI.store(*UI.lock().unwrap() != Some(std::thread::current().id()), Ordering::SeqCst);
        }
    }

    /// "Reload" hands the slow `stop` to the worker: the UI thread gets its answer at once, shows the entry meanwhile (unloaded),
    /// and the next poll after the worker is done puts the list in place and says it was asked for.
    #[test]
    fn reload_does_not_wait_for_a_slow_stop() {
        *UI.lock().unwrap() = Some(std::thread::current().id());
        let (mut p, dir) = super::super::tests::load_in_process::<Slow>(6);
        let key = "ev-slow";
        assert!(p.list.iter().any(|e| e.key == key && e.loaded.is_some()));
        let t = Instant::now();
        p.start_reload(true);
        let waited = t.elapsed();
        assert!(waited < Duration::from_millis(250), "the UI thread waited {waited:?}");
        assert!(p.reloading());
        // Shown while the worker runs, but no longer loaded (no event reaches it).
        assert!(p.list.iter().any(|e| e.key == key && e.loaded.is_none()));
        assert!(p.list.iter().any(|e| e.builtin), "built-ins are listed at once");
        p.start_reload(false); // a second click while it runs: nothing new
        let end = Instant::now() + Duration::from_secs(20);
        let announced = loop {
            if let Some(a) = p.poll_reload() { break a; }
            assert!(Instant::now() < end, "the reload never finished");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert!(announced && !p.reloading());
        assert!(STOPPED_OFF_UI.load(Ordering::SeqCst), "stop ran on the worker");
        // The in-process plugin is in no folder: after the reload it is gone; the built-ins stay.
        assert!(!p.list.iter().any(|e| e.key == key) && p.list.iter().any(|e| e.builtin));
        assert_eq!(p.poll_reload(), None, "answered once");
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Switching a plugin while a reload runs waits for it first, so nothing the reload brings back is lost; `rescan` waits too,
    /// and a library that is switched on but does not load is reported.
    #[test]
    fn changes_wait_for_a_running_reload() {
        if crate::system::side_loading_protection() { eprintln!("side-loading policy on; skipping"); return; }
        let dir = std::env::temp_dir().join(format!("collabhost-test-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("plugins")).unwrap();
        std::fs::write(dir.join("plugins").join(format!("broken.{}", std::env::consts::DLL_EXTENSION)), b"not a library").unwrap();
        std::fs::write(dir.join("plugins.json"), r#"{"broken": true}"#).unwrap();
        let mut p = Plugins::bare(&dir, dir.join("installed"));
        p.begin(false, true); // as `new_deferred`
        assert!(p.reloading());
        let b = p.list.iter().position(|e| e.builtin).unwrap();
        p.set_enabled(b, true); // waits for the reload, then switches
        assert!(!p.reloading());
        let e = p.list.iter().find(|e| e.key == "broken").expect("listed after the reload");
        assert!(e.error.is_some() && !e.enabled && e.loaded.is_none());
        assert!(p.list.iter().find(|e| e.builtin).unwrap().enabled);
        p.rescan();
        assert!(!p.reloading() && p.list.iter().any(|e| e.key == "broken"));
        assert_eq!(p.poll_reload(), None);
        drop(p);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A repository install is hashed once: the next reload takes its hash by size and time; a changed file is hashed again and
    /// refused.
    #[test]
    fn verify_remembers_hashes_by_size_and_time() {
        let root = std::env::temp_dir().join(format!("collabhost-test-hashes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let bytes = vec![7u8; 1 << 20];
        let probe = root.join("probe");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&probe, &bytes).unwrap();
        let sha = store::sha256_file(&probe).unwrap();
        let i = store::Installed { pkg: "dev.example.hash".into(), name: "Hash".into(), version: "1.0.0".into(), file: "hash.dll".into(), sha256: sha, repo: String::new() };
        let p = store::path_of(&root, &i);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &bytes).unwrap();
        let h = store::Hashes::default();
        assert!(store::verify_with(&root, &i, &h).is_ok());
        assert_eq!(h.count(), 1);
        // Same size and time, other bytes: the remembered hash is used (this is what a reload saves).
        let mtime = std::fs::metadata(&p).unwrap().modified().unwrap();
        let mut other = bytes.clone();
        other[0] = 8;
        std::fs::write(&p, &other).unwrap();
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(mtime).unwrap();
        assert!(store::verify_with(&root, &i, &h).is_ok(), "taken from the cache");
        assert!(store::verify(&root, &i).is_err(), "without the cache: hashed, refused");
        // Another size: hashed again and refused.
        std::fs::write(&p, [1u8, 2, 3]).unwrap();
        assert!(store::verify_with(&root, &i, &h).is_err());
        // Gone: an error.
        std::fs::remove_file(&p).unwrap();
        assert!(store::verify_with(&root, &i, &h).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Where a reload's time goes with real libraries (not run by default): `WEBOX_TIME_PLUGINS=<folder with installed.json>`.
    /// Hashes each installed library twice (the second from the cache) and opens it (its initialisers run; no instance is made).
    #[test]
    #[ignore]
    fn time_real_plugins() {
        let Some(root) = std::env::var_os("WEBOX_TIME_PLUGINS").map(PathBuf::from) else { return };
        let h = store::Hashes::default();
        for i in store::read(&root) {
            let f = store::path_of(&root, &i);
            let t = Instant::now();
            let ok = store::verify_with(&root, &i, &h).is_ok();
            let first = t.elapsed();
            let t = Instant::now();
            let _ = store::verify_with(&root, &i, &h);
            let cached = t.elapsed();
            let t = Instant::now();
            let opened = open(&f);
            let open_t = t.elapsed();
            let t = Instant::now();
            drop(opened);
            let close_t = t.elapsed();
            eprintln!("{}: {} bytes, verify {ok} {first:?}, cached {cached:?}, open {open_t:?}, close {close_t:?}", i.pkg, std::fs::metadata(&f).map_or(0, |m| m.len()));
        }
    }
}
