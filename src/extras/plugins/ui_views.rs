//! `ui.view.set` / `ui.view.clear`: a plugin's declarative views (docs/theming-engine.md §4, ui/view/). The tree is parsed,
//! validated and compiled on the plugin's thread, once per set; the window draws the compiled tree where a layout places
//! `{"view": "<plugin key>/<id>"}` and sends `ui.action` when one of its buttons is clicked and `ui.view.shown` when it
//! appears or goes. Sets are kept as they come, but they wake the window at most 30 times a second per plugin.
use super::{lock, Ctx};
use crate::ui::view::{compile, Allow, Node};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// At most this many views per plugin.
pub const VIEWS_MAX: usize = 16;
/// Wake-ups of the window per plugin: at most one per this long.
const WAKE_EVERY: Duration = Duration::from_millis(33);

#[derive(Default)]
pub struct Views {
    /// (plugin key, view id) -> the compiled tree.
    map: HashMap<(String, String), Arc<Node>>,
    /// Per plugin: the last wake-up, and whether a later one is planned.
    wakes: HashMap<String, (Instant, bool)>,
}
pub type Shared = Arc<Mutex<Views>>;

impl Views {
    /// The view `id` of plugin `key`.
    pub fn get(&self, key: &str, id: &str) -> Option<Arc<Node>> { self.map.get(&(key.to_string(), id.to_string())).cloned() }
    /// Drops a plugin's views (switched off, unloaded).
    pub fn forget(&mut self, key: &str) { self.map.retain(|k, _| k.0 != key); self.wakes.remove(key); }
}

fn ok() -> Value { Value::Object(Map::new()) }
fn valid_id(id: &str) -> bool { !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) }

/// Wakes the window now, or once `WAKE_EVERY` after the last wake-up when that was too recent.
fn wake(views: &Shared, key: &str) {
    let now = Instant::now();
    let mut v = lock(views);
    let w = v.wakes.entry(key.to_string()).or_insert((now - WAKE_EVERY, false));
    if now >= w.0 + WAKE_EVERY { *w = (now, false); drop(v); crate::ui::wake(); return; }
    if w.1 { return; }
    w.1 = true;
    let wait = w.0 + WAKE_EVERY - now;
    let (views, key) = (views.clone(), key.to_string());
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        if let Some(w) = lock(&views).wakes.get_mut(&key) { *w = (Instant::now(), false); }
        crate::ui::wake();
    });
}

/// `ui.view.set {"id", "tree"}` -> `{}`, or `{"error"}` with every finding and its JSON path.
pub(super) fn set(c: &Ctx, a: &Value) -> Value {
    let Some(id) = a.get("id").and_then(Value::as_str).filter(|i| valid_id(i)) else { return json!({ "error": "id: 1 to 64 letters, digits, '.', '_' or '-'" }) };
    let Some(tree) = a.get("tree") else { return json!({ "error": "tree missing" }) };
    let node = match compile(tree, "tree", Allow { events: true, ..Default::default() }) {
        Ok(n) => n,
        Err(errs) => return json!({ "error": errs.iter().map(|e| e.to_string()).collect::<Vec<_>>().join("; ") }),
    };
    {
        let mut v = lock(&c.views);
        let key = (c.plugin.clone(), id.to_string());
        if !v.map.contains_key(&key) && v.map.keys().filter(|k| k.0 == c.plugin).count() >= VIEWS_MAX { return json!({ "error": format!("at most {VIEWS_MAX} views") }); }
        v.map.insert(key, Arc::new(node));
    }
    wake(&c.views, &c.plugin);
    ok()
}

/// `ui.view.clear {"id"}` -> `{}`; without an id every view of the plugin goes.
pub(super) fn clear(c: &Ctx, a: &Value) -> Value {
    {
        let mut v = lock(&c.views);
        match a.get("id").and_then(Value::as_str) { Some(id) => { v.map.remove(&(c.plugin.clone(), id.to_string())); } None => v.map.retain(|k, _| k.0 != c.plugin) }
    }
    wake(&c.views, &c.plugin);
    ok()
}
