//! What a plugin needs to save a file for the person: the save dialog (`ui.save_file`) and a card with a progress bar and Cancel
//! (`ui.progress`, event `ui.progress_cancelled`; drawn by ui/plugin_tasks.rs). The plugin writes the file itself.
use super::video::line;
use super::{lock, post, Ctx, Plugins};
use serde_json::{json, Map, Value};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

/// Progress cards per plugin, and the lengths of their texts.
const TASKS_MAX: usize = 8;
const ID_MAX: usize = 64;
const TEXT_MAX: usize = 120;

/// One progress card. `total` 0 = not known.
#[derive(Clone, Debug, PartialEq)]
pub struct Task { pub plugin: String, pub id: String, pub text: String, pub got: u64, pub total: u64 }
/// An open save dialog: `answer` gets the chosen path (dropped: nothing chosen).
struct Save { id: u64, plugin: String, answer: Sender<std::path::PathBuf> }
#[derive(Default)]
pub struct Tasks { list: Vec<Task>, saves: Vec<Save>, seq: u64 }
impl Tasks {
    /// Drops everything of a plugin (switched off, unloaded); its waiting `ui.save_file` answers "nothing chosen".
    pub fn forget(&mut self, key: &str) { self.list.retain(|t| t.plugin != key); self.saves.retain(|s| s.plugin != key); }
}
pub type Shared = Arc<Mutex<Tasks>>;

/// `ui.save_file {"name"}` -> `{"path"}`, or `{"cancelled": true}`. Shows the system's save dialog in the person's download folder
/// and blocks the calling thread; refused on the UI thread.
pub(super) fn save_file(c: &Ctx, a: &Value) -> Value {
    if super::on_ui(c) { return json!({ "error": "ui.save_file waits for an answer: call it only from a thread of the plugin's own" }); }
    let name = line(a.get("name"), 200);
    if name.is_empty() { return json!({ "error": "name missing" }); }
    let name = crate::app::files::safe_name(&name);
    let (tx, rx) = channel();
    let id = {
        let mut t = lock(&c.tasks);
        if c.stopping.load(std::sync::atomic::Ordering::SeqCst) { return json!({ "cancelled": true }); }
        // One at a time per plugin: a second dialog on top of the first only confuses.
        if t.saves.iter().any(|s| s.plugin == c.plugin) { return json!({ "error": "a save dialog is open already" }); }
        t.seq += 1;
        let id = t.seq;
        t.saves.push(Save { id, plugin: c.plugin.clone(), answer: tx });
        id
    };
    post(c, |o| o.save_dialogs.push((id, name)));
    match rx.recv() { Ok(p) => json!({ "path": p.to_string_lossy() }), Err(_) => json!({ "cancelled": true }) }
}

/// `ui.progress {"id", "text", "got", "total"?}` shows or updates a card; `{"id", "done": true}` takes it away.
pub(super) fn progress(c: &Ctx, a: &Value) -> Value {
    let id = line(a.get("id"), ID_MAX);
    if id.is_empty() { return json!({ "error": "id missing" }); }
    let n = |k: &str| a.get(k).and_then(Value::as_u64).unwrap_or(0);
    {
        let mut t = lock(&c.tasks);
        let at = t.list.iter().position(|x| x.plugin == c.plugin && x.id == id);
        if a.get("done").and_then(Value::as_bool) == Some(true) {
            if let Some(i) = at { t.list.remove(i); }
        } else {
            let new = Task { plugin: c.plugin.clone(), id, text: line(a.get("text"), TEXT_MAX), got: n("got"), total: n("total") };
            match at {
                Some(i) => t.list[i] = new,
                None if t.list.iter().filter(|x| x.plugin == c.plugin).count() >= TASKS_MAX => return json!({ "error": "too many progress cards" }),
                None => t.list.push(new),
            }
        }
    }
    crate::ui::wake();
    Value::Object(Map::new())
}

impl Plugins {
    pub fn tasks(&self) -> Vec<Task> { lock(&self.tasks).list.clone() }
    /// The save dialog `id` was answered (None: nothing chosen).
    pub fn save_answer(tasks: &Shared, id: u64, path: Option<std::path::PathBuf>) {
        let mut t = lock(tasks);
        if let Some(i) = t.saves.iter().position(|s| s.id == id) { let s = t.saves.remove(i); if let Some(p) = path { let _ = s.answer.send(p); } }
    }
    pub fn tasks_shared(&self) -> Shared { self.tasks.clone() }
    /// `ui.progress_cancelled`: the person pressed Cancel on the card. Sent to its plugin only, which takes the card away.
    pub fn task_cancel(&self, t: &Task) {
        if let Some(l) = self.loaded_key(&t.plugin) { l.event("ui.progress_cancelled", &json!({ "id": t.id }).to_string()); }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::load_in_process;
    use super::*;
    use collabhost_plugin_api::Plugin;

    static CANCELLED: Mutex<Vec<String>> = Mutex::new(vec![]);
    #[derive(Default)]
    struct Saver;
    impl Plugin for Saver {
        const NAME: &'static str = "Saver"; const AUTHOR: &'static str = ""; const VERSION: &'static str = ""; const DESCRIPTION: &'static str = "";
        const EVENTS: &'static str = "ui.progress_cancelled";
        fn on_event(&mut self, _: &str, p: &str) -> Option<String> { CANCELLED.lock().unwrap().push(p.into()); None }
    }
    fn ctx(p: &Plugins) -> usize { p.list.last().unwrap().loaded.as_ref().unwrap().host.ctx as usize }
    fn at(c: usize) -> &'static Ctx { unsafe { &*(c as *const Ctx) } }

    #[test]
    fn progress_cards_are_bounded_and_go_with_the_plugin() {
        let (mut p, dir) = load_in_process::<Saver>(6);
        let c = ctx(&p);
        assert!(progress(at(c), &json!({ "text": "x" })).get("error").is_some());
        for i in 0..TASKS_MAX { assert_eq!(progress(at(c), &json!({ "id": i.to_string(), "text": "t".repeat(999), "got": 1, "total": 4 })), json!({})); }
        assert!(progress(at(c), &json!({ "id": "more" })).get("error").is_some());
        progress(at(c), &json!({ "id": "0", "text": "half", "got": 2, "total": 4 }));
        assert_eq!((p.tasks().len(), p.tasks()[0].got, p.tasks()[0].text.as_str(), p.tasks()[1].text.len()), (TASKS_MAX, 2, "half", TEXT_MAX));
        p.task_cancel(&p.tasks()[0]);
        assert_eq!(*CANCELLED.lock().unwrap(), [r#"{"id":"0"}"#]);
        progress(at(c), &json!({ "id": "0", "done": true }));
        assert_eq!(p.tasks().len(), TASKS_MAX - 1);
        let i = p.list.len() - 1;
        p.set_enabled(i, false);
        assert!(p.tasks().is_empty());
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_save_dialog_answers_and_never_hangs_a_stopping_plugin() {
        let (mut p, dir) = load_in_process::<Saver>(7);
        let c = ctx(&p);
        assert!(save_file(at(c), &json!({ "name": "a.mp4" })).get("error").is_some(), "never on the window's thread");
        let ask = |n: &str| { let n = n.to_string(); std::thread::spawn(move || save_file(at(c), &json!({ "name": n }))) };
        let shown = |p: &Plugins| { let t0 = std::time::Instant::now(); loop { if let Some(x) = lock(&p.out).save_dialogs.pop() { return x; } assert!(t0.elapsed().as_secs() < 5); std::thread::yield_now(); } };
        let t = ask("..\\..\\evil.mp4");
        let (id, name) = shown(&p);
        assert_eq!(name, "evil.mp4", "no path parts");
        Plugins::save_answer(&p.tasks_shared(), id, Some("C:/x/evil.mp4".into()));
        assert_eq!(t.join().unwrap(), json!({ "path": "C:/x/evil.mp4" }));
        let t = ask("a.mp4");
        let (id, _) = shown(&p);
        assert!(ask("b.mp4").join().unwrap().get("error").is_some(), "one at a time");
        Plugins::save_answer(&p.tasks_shared(), id, None);
        assert_eq!(t.join().unwrap(), json!({ "cancelled": true }));
        // Switched off while the dialog is open.
        let t = ask("a.mp4");
        shown(&p);
        let i = p.list.len() - 1;
        p.set_enabled(i, false);
        assert_eq!(t.join().unwrap(), json!({ "cancelled": true }));
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }
}
