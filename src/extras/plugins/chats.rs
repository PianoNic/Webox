//! External chats (`chats.*`, docs/plugins.md "External chats"): conversations of another service that a plugin provides. They
//! are kept here, apart from the window's own spaces, messages, drafts and selection, so nothing that works on those (sending,
//! drafts, search, notifications, the data API, other plugins' hooks) ever sees them; the window draws them with ui/external.rs.
//! Every id gets `cloud::EXTERNAL_PREFIX` and the plugin's key in front, which the cloud layer refuses (cloud/external.rs).
//!
//! What a plugin gives is untrusted: ids, names and texts are cleaned and cut, lists are capped, HTML is only ever read by the
//! message list's HTML-subset reader (which loads nothing), an icon is checked like a theme's (`icons::check_svg`) or decoded
//! within size limits and drawn from a small raster.
//!
//! `chats.provider` (optional, newer than the other methods) names the service, the heading of its chats and its icon; a plugin
//! that never calls it gets its own name, "<name> contacts" and its initials.
use super::{lock, Ctx, Plugins};
use crate::cloud::{Message, Space, EXTERNAL_PREFIX};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Limits per plugin: spaces, spaces that hold messages (the one touched longest ago is dropped first), messages per space,
/// messages per call, messages being sent.
const SPACES_MAX: usize = 500;
const LISTS_MAX: usize = 30;
const MESSAGES_MAX: usize = 1000;
const SENDS_MAX: usize = 50;
/// Limits in characters: ids, titles and names, the label, the status line, a message's text and HTML.
const ID_MAX: usize = 300;
const NAME_MAX: usize = 120;
const LABEL_MAX: usize = 24;
const STATUS_MAX: usize = 200;
const TEXT_MAX: usize = 32_000;
const HTML_MAX: usize = 64_000;
/// A request for older messages counts as answered after this long.
const OLDER_SECS: u64 = 30;
/// `chats.provider`: the heading in characters, the icon's raster in px, a PNG's bytes and sides.
const SECTION_MAX: usize = 40;
const ICON_PX: u32 = 96;
const PNG_MAX: usize = 256 << 10;
const PNG_SIDE_MAX: u32 = 1024;

/// The key of the made-up plugin of screenshot runs (`Plugins::sample_chats`), and its icon: a "T" on a rounded square.
pub const SAMPLE: &str = "sample.chats";
const SAMPLE_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="2" y="2" width="60" height="60" rx="14" fill="#5B5FC7"/><path d="M17 17h30v8H36v23h-8V25H17z" fill="#fff"/></svg>"##;

#[derive(Default)]
struct List { msgs: Vec<Message>, start: bool, older: Option<Instant>, generation: u32, touched: u64 }

/// A plugin's icon, ready to become a texture; `id` changes with every new icon.
#[derive(Clone)]
pub struct Icon { pub id: u64, pub image: Arc<eframe::egui::ColorImage> }

#[derive(Default)]
struct Provider {
    label: String, status: (String, bool), spaces: Vec<Space>, lists: HashMap<String, List>,
    /// `chats.provider` (English, shown through the plugin's translations `strings`), the plugin's own name, and whether it
    /// gave its list or `chats.provider` (then it is a source of chats, with an icon in the navigation when shown apart).
    name: String, section: String, icon: Option<Icon>, plugin_name: String, strings: super::i18n::Strings, shown: bool,
    /// Text typed per space and what is being sent (send id -> space, text); in memory only.
    drafts: HashMap<String, String>, sends: HashMap<String, (String, String)>, errors: Vec<String>, seq: u64,
}
#[derive(Default)]
pub struct Chats { map: BTreeMap<String, Provider> }
pub type Shared = Arc<Mutex<Chats>>;

/// A row of the space list; `label` is where it comes from ("Teams"), `plugin` the key of the plugin that gives it.
pub struct Row { pub id: String, pub title: String, pub direct: bool, pub unread: bool, pub label: String, pub plugin: String }
/// A plugin that gives chats: its key, the service's name ("Microsoft Teams"), the heading of its chats ("Teams chats") and
/// its icon, each with the fallback for a plugin without `chats.provider`; how many of its chats are unread.
#[derive(Clone)]
pub struct Source { pub key: String, pub name: String, pub section: String, pub icon: Option<Icon>, pub unread: usize }
/// The state of an open external chat besides its messages: `status` is the plugin's line (text, is an error).
pub struct Info { pub title: String, pub label: String, pub status: (String, bool), pub sending: bool, pub loaded: bool }

impl Chats {
    /// Drops everything of a plugin (switched off, unloaded).
    pub fn forget(&mut self, key: &str) { self.map.remove(key); }
    fn owner(&self, space: &str) -> Option<(&String, &Provider, usize)> {
        self.map.iter().find_map(|(k, p)| p.spaces.iter().position(|s| s.id == space).map(|i| (k, p, i)))
    }
    fn owner_mut(&mut self, space: &str) -> Option<&mut Provider> { self.map.values_mut().find(|p| p.spaces.iter().any(|s| s.id == space)) }
}

/// One line of plain text: no control or text-direction characters, at most `max` characters.
fn line(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).unwrap_or("").chars().map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(max).collect::<String>().trim().to_string()
}
/// A message's text. "📎 name" lines stay text: in Webex messages they stand for shared files.
fn body(v: Option<&Value>) -> String {
    let t: String = v.and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n").chars().filter(|c| !c.is_control() || *c == '\n').take(TEXT_MAX).collect();
    t.replace('📎', "\u{200b}📎")
}
fn id_of(v: Option<&Value>) -> Option<String> { let s = line(v, ID_MAX + 1); (!s.is_empty() && s.chars().count() <= ID_MAX).then_some(s) }
fn flag(a: &Value, k: &str) -> bool { a.get(k).and_then(Value::as_bool).unwrap_or(false) }
fn ok() -> Value { Value::Object(Map::new()) }
fn error(e: &str) -> Value { json!({ "error": e }) }
fn full(key: &str, id: &str) -> String { format!("{EXTERNAL_PREFIX}{key}:{id}") }
/// The calling plugin's entry, with its name and translations.
fn own<'a>(ch: &'a mut Chats, c: &Ctx) -> &'a mut Provider {
    let p = ch.map.entry(c.plugin.clone()).or_default();
    if p.plugin_name.is_empty() { (p.plugin_name, p.strings) = (c.name.clone(), c.strings.clone()); }
    p
}

/// `icon_svg` (SVG markup, checked like a theme's icon) or `icon_png` (base64 PNG, at most 256 KB and 1024 px a side), drawn
/// once into a small raster. None: neither given.
fn icon(a: &Value) -> Result<Option<Icon>, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let image = if let Some(svg) = a.get("icon_svg").and_then(Value::as_str) {
        crate::icons::check_svg(svg.as_bytes()).map_err(|e| format!("icon_svg: {e}"))?;
        crate::icons::raster_colour(svg.as_bytes(), ICON_PX).ok_or("icon_svg: cannot be drawn")?
    } else if let Some(b64) = a.get("icon_png").and_then(Value::as_str) {
        use base64::Engine;
        if b64.len() > PNG_MAX / 3 * 4 + 8 { return Err("icon_png: larger than 256 KB".into()); }
        let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|_| "icon_png: not base64")?;
        if bytes.len() > PNG_MAX { return Err("icon_png: larger than 256 KB".into()); }
        let mut r = image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
        let mut l = image::Limits::default();
        (l.max_image_width, l.max_image_height, l.max_alloc) = (Some(PNG_SIDE_MAX), Some(PNG_SIDE_MAX), Some(16 << 20));
        r.limits(l);
        let img = r.decode().map_err(|_| "icon_png: not a PNG of at most 1024 x 1024 px")?.thumbnail(ICON_PX, ICON_PX).to_rgba8();
        eframe::egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw())
    } else { return Ok(None) };
    Ok(Some(Icon { id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed), image: Arc::new(image) }))
}

/// `chats.provider {"name"?, "section"?, "icon_svg"?, "icon_png"?}`: the service's name, the heading of the plugin's chats and
/// its icon; each call replaces the previous one. A broken icon refuses the whole call.
pub(super) fn provider(c: &Ctx, a: &Value) -> Value {
    let icon = match icon(a) { Ok(i) => i, Err(e) => return error(&e) };
    let mut ch = lock(&c.chats);
    let p = own(&mut ch, c);
    (p.name, p.section, p.icon, p.shown) = (line(a.get("name"), NAME_MAX), line(a.get("section"), SECTION_MAX), icon, true);
    drop(ch);
    crate::ui::wake();
    ok()
}

/// `chats.spaces {"label", "spaces": [{"id", "title", "direct"?, "unread"?}]}`: the plugin's chats, in display order.
pub(super) fn spaces(c: &Ctx, a: &Value) -> Value {
    let label = line(a.get("label"), LABEL_MAX);
    if label.is_empty() { return error("label missing"); }
    let Some(list) = a.get("spaces").and_then(Value::as_array) else { return error("spaces: a list") };
    let mut seen = HashSet::new();
    let mut out = vec![];
    for s in list {
        let Some(id) = id_of(s.get("id")) else { continue };
        if !seen.insert(id.clone()) { continue; }
        if out.len() == SPACES_MAX { break; }
        let title = line(s.get("title"), NAME_MAX);
        out.push(Space { id: full(&c.plugin, &id), title: if title.is_empty() { label.clone() } else { title }, direct: flag(s, "direct"), unread: flag(s, "unread"), ..Default::default() });
    }
    let mut ch = lock(&c.chats);
    let p = own(&mut ch, c);
    p.lists.retain(|id, _| out.iter().any(|s| &s.id == id));
    (p.label, p.spaces, p.shown) = (label, out, true);
    drop(ch);
    crate::ui::wake();
    ok()
}

fn message(key: &str, space: &str, m: &Value) -> Option<Message> {
    let id = id_of(m.get("id"))?;
    let author = line(m.get("author"), NAME_MAX);
    let html = m.get("html").and_then(Value::as_str).filter(|h| h.len() <= HTML_MAX).unwrap_or("").to_string();
    let ms = m.get("published_ms").and_then(Value::as_i64).unwrap_or(0).clamp(0, 253_402_300_799_000); // year 9999
    let t = crate::i18n::parts(ms.div_euclid(1000));
    let (date, time) = if ms == 0 { Default::default() } else { (format!("{:04}-{:02}-{:02}", t.year, t.month, t.day), format!("{:02}:{:02}", t.hour, t.minute)) };
    // Who wrote it: groups a person's messages.
    let who = Some(line(m.get("author_id"), ID_MAX)).filter(|w| !w.is_empty()).unwrap_or_else(|| author.clone());
    Some(Message {
        id: format!("{space}/{id}"), email: full(key, &format!("@{who}")),
        author, text: body(m.get("text")), html, mine: flag(m, "mine"), edited: flag(m, "edited"), published_ms: ms, date, time, ..Default::default()
    })
}

/// `chats.messages {"space", "messages": [{"id", "author", "author_id"?, "text", "html"?, "mine"?, "published_ms", "edited"?}],
/// "remove"?: [ids], "replace"?: bool, "start"?: bool}`: adds messages or replaces those with the same id.
pub(super) fn messages(c: &Ctx, a: &Value) -> Value {
    let Some(space) = id_of(a.get("space")).map(|i| full(&c.plugin, &i)) else { return error("space missing") };
    let new: Vec<Message> = a.get("messages").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default().iter().take(MESSAGES_MAX)
        .filter_map(|m| message(&c.plugin, &space, m)).collect();
    let mut gone: HashSet<String> = a.get("remove").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default().iter().take(MESSAGES_MAX)
        .filter_map(|i| id_of(Some(i))).map(|i| format!("{space}/{i}")).collect();
    let mut ch = lock(&c.chats);
    let Some(p) = ch.map.get_mut(&c.plugin).filter(|p| p.spaces.iter().any(|s| s.id == space)) else { return error("unknown space: chats.spaces lists it first") };
    p.seq += 1;
    let seq = p.seq;
    let l = p.lists.entry(space.clone()).or_default();
    if flag(a, "replace") { l.msgs.clear(); l.start = false; }
    if l.older.take().is_some() { l.generation += 1; }
    l.start |= flag(a, "start");
    l.touched = seq;
    // The newest one wins when a call names a message twice.
    let mut fresh: Vec<Message> = vec![];
    for m in new.into_iter().rev() { if gone.insert(m.id.clone()) { fresh.push(m); } }
    fresh.reverse();
    l.msgs.retain(|m| !gone.contains(&m.id));
    crate::ui::messages::prepare_arrived(&mut fresh);
    l.msgs.extend(fresh);
    l.msgs.sort_by_key(|m| m.published_ms);
    if l.msgs.len() > MESSAGES_MAX { let n = l.msgs.len() - MESSAGES_MAX; l.msgs.drain(..n); l.start = true; }
    if p.lists.len() > LISTS_MAX {
        if let Some(old) = p.lists.iter().min_by_key(|x| x.1.touched).map(|x| x.0.clone()) { p.lists.remove(&old); }
    }
    drop(ch);
    crate::ui::wake();
    ok()
}

/// `chats.status {"text", "error"?}`: a line above the message box of the plugin's chats; an empty text clears it.
pub(super) fn status(c: &Ctx, a: &Value) -> Value {
    own(&mut lock(&c.chats), c).status = (line(a.get("text"), STATUS_MAX), flag(a, "error"));
    crate::ui::wake();
    ok()
}

/// `chats.sent {"id", "error"?}`: a `chats.send` is done. With an error it is shown and the text goes back into the message box.
pub(super) fn sent(c: &Ctx, a: &Value) -> Value {
    let Some(id) = id_of(a.get("id")) else { return error("id missing") };
    let mut ch = lock(&c.chats);
    let Some(p) = ch.map.get_mut(&c.plugin) else { return error("unknown id") };
    let Some((space, text)) = p.sends.remove(&id) else { return error("unknown id") };
    let e = line(a.get("error"), STATUS_MAX);
    if !e.is_empty() {
        let d = p.drafts.entry(space).or_default();
        *d = if d.is_empty() { text } else { format!("{text}\n{d}") };
        p.errors.push(e);
    }
    drop(ch);
    crate::ui::wake();
    ok()
}

impl Plugins {
    /// Sends event `name` about `space` to the plugin that provides it, and to no other. Whether it listens.
    fn chat_event(&self, space: &str, name: &str, more: Value) -> bool {
        // Not under the lock: the plugin may call `chats.*` from the event.
        let Some(key) = lock(&self.chats).owner(space).map(|o| o.0.clone()) else { return false };
        let Some(raw) = space.strip_prefix(&full(&key, "")) else { return false };
        let Some(l) = self.loaded_key(&key).filter(|l| l.events.iter().any(|e| e == name)) else { return false };
        let mut p = json!({ "space": raw });
        if let (Some(p), Some(m)) = (p.as_object_mut(), more.as_object()) { p.extend(m.clone()); }
        l.event(name, &p.to_string());
        true
    }

    /// The rows of the external chats, by plugin, in each plugin's order.
    pub fn chat_rows(&self) -> Vec<Row> {
        lock(&self.chats).map.iter().flat_map(|(k, p)| p.spaces.iter().map(|s| Row { id: s.id.clone(), title: s.title.clone(), direct: s.direct, unread: s.unread, label: p.label.clone(), plugin: k.clone() })).collect()
    }
    /// The plugins that give chats, in key order.
    pub fn chat_sources(&self) -> Vec<Source> {
        lock(&self.chats).map.iter().filter(|(_, p)| p.shown).map(|(k, p)| {
            let t = |s: &str| super::i18n::tr(&p.strings, s);
            let name = if !p.name.is_empty() { t(&p.name) } else if !p.plugin_name.is_empty() { t(&p.plugin_name) } else { k.clone() };
            let section = if p.section.is_empty() { crate::trq!("%1 contacts", name) } else { t(&p.section) };
            Source { key: k.clone(), name, section, icon: p.icon.clone(), unread: p.spaces.iter().filter(|s| s.unread).count() }
        }).collect()
    }
    /// The key of the plugin that gives the chat `space`.
    pub fn chat_plugin(&self, space: &str) -> Option<String> { lock(&self.chats).owner(space).map(|o| o.0.clone()) }
    pub fn chat_unread(&self) -> usize { lock(&self.chats).map.values().flat_map(|p| &p.spaces).filter(|s| s.unread).count() }
    /// None: no such chat (any more).
    pub fn chat_info(&self, space: &str) -> Option<Info> {
        let ch = lock(&self.chats);
        let (_, p, i) = ch.owner(space)?;
        Some(Info { title: p.spaces[i].title.clone(), label: p.label.clone(), status: p.status.clone(), sending: p.sends.values().any(|s| s.0 == space), loaded: p.lists.contains_key(space) })
    }
    pub fn chat_messages(&self, space: &str) -> Vec<Message> { lock(&self.chats).owner(space).and_then(|o| o.1.lists.get(space)).map(|l| l.msgs.clone()).unwrap_or_default() }
    /// (loading older messages, the start is loaded, how many older pages arrived).
    pub fn chat_history(&self, space: &str) -> (bool, bool, u32) {
        lock(&self.chats).owner(space).and_then(|o| o.1.lists.get(space))
            .map_or((false, true, 0), |l| (l.older.is_some_and(|t| t.elapsed().as_secs() < OLDER_SECS), l.start, l.generation))
    }
    /// `chats.opened`: the chat was opened.
    pub fn chat_opened(&self, space: &str) {
        if let Some(s) = lock(&self.chats).owner_mut(space).and_then(|p| p.spaces.iter_mut().find(|s| s.id == space)) { s.unread = false; }
        self.chat_event(space, "chats.opened", json!({}));
    }
    /// `chats.read`: the newest message `id` of the chat is on screen in the active window.
    pub fn chat_read(&self, space: &str, id: &str) {
        let raw = id.strip_prefix(space).and_then(|i| i.strip_prefix('/')).unwrap_or("");
        self.chat_event(space, "chats.read", json!({ "id": raw }));
    }
    /// `chats.older`: the page before the oldest message is wanted.
    pub fn chat_older(&self, space: &str) {
        let oldest = {
            let mut ch = lock(&self.chats);
            let Some(l) = ch.owner_mut(space).and_then(|p| p.lists.get_mut(space)) else { return };
            if l.start || l.older.is_some_and(|t| t.elapsed().as_secs() < OLDER_SECS) { return; }
            l.older = Some(Instant::now());
            l.msgs.first().map(|m| m.id[space.len() + 1..].to_string()).unwrap_or_default()
        };
        if !self.chat_event(space, "chats.older", json!({ "before": oldest })) {
            if let Some(l) = lock(&self.chats).owner_mut(space).and_then(|p| p.lists.get_mut(space)) { l.start = true; }
        }
    }
    /// `chats.send`: `text` goes to the plugin that provides `space` and nowhere else (no send hook, no command, no request).
    /// False: not taken.
    pub fn chat_send(&self, space: &str, text: &str) -> bool {
        let id = {
            let mut ch = lock(&self.chats);
            let Some(p) = ch.owner_mut(space) else { return false };
            if p.sends.len() >= SENDS_MAX { return false; }
            p.seq += 1;
            let id = format!("s{}", p.seq);
            p.sends.insert(id.clone(), (space.to_string(), text.to_string()));
            id
        };
        let taken = self.chat_event(space, "chats.send", json!({ "id": id, "text": text }));
        if !taken { if let Some(p) = lock(&self.chats).owner_mut(space) { p.sends.remove(&id); } }
        taken
    }
    /// The text typed in the chat's message box (taken out to edit; `chat_set_draft` puts it back).
    pub fn chat_draft(&self, space: &str) -> String { lock(&self.chats).owner_mut(space).and_then(|p| p.drafts.remove(space)).unwrap_or_default() }
    pub fn chat_set_draft(&self, space: &str, text: String) { if let Some(p) = lock(&self.chats).owner_mut(space) { p.drafts.insert(space.to_string(), text); } }
    /// Errors of `chats.sent` not shown yet: (label, text).
    pub fn chat_errors(&self) -> Vec<(String, String)> {
        lock(&self.chats).map.values_mut().flat_map(|p| { let l = p.label.clone(); std::mem::take(&mut p.errors).into_iter().map(move |e| (l.clone(), e)).collect::<Vec<_>>() }).collect()
    }
    /// Screenshot runs (`WEBOX_SHOT_CHATS`): a made-up plugin `SAMPLE` that gives Teams-like chats, with its name, heading, icon
    /// and the first chat's messages, as `chats.provider`, `chats.spaces` and `chats.messages` would.
    pub fn sample_chats(&self) {
        let p = Provider {
            label: "Teams".into(), name: "Microsoft Teams".into(), section: "Teams chats".into(), plugin_name: "OutNote".into(), shown: true,
            icon: icon(&json!({ "icon_svg": SAMPLE_ICON })).ok().flatten(),
            spaces: [("c1", "Anna Berg", true, true), ("c2", "Design review", false, false), ("c3", "Luca Meier", true, false)].into_iter()
                .map(|(id, title, direct, unread)| Space { id: full(SAMPLE, id), title: title.into(), direct, unread, ..Default::default() }).collect(),
            ..Default::default()
        };
        let space = full(SAMPLE, "c1");
        let mut msgs: Vec<Message> = [("m1", "Anna Berg", "Are we still on for the review at 3?", false, 1_767_189_600_000_i64), ("m2", "", "Yes, I'll bring the slides.", true, 1_767_189_720_000)]
            .into_iter().filter_map(|(id, author, text, mine, ms)| message(SAMPLE, &space, &json!({ "id": id, "author": author, "author_id": if mine { "me" } else { "anna" }, "text": text, "mine": mine, "published_ms": ms }))).collect();
        crate::ui::messages::prepare_arrived(&mut msgs);
        let mut ch = lock(&self.chats);
        let p = ch.map.entry(SAMPLE.into()).or_insert(p);
        p.lists.insert(space, List { msgs, start: true, ..Default::default() });
    }
    /// The time zone changed: every message gets its local date / time again.
    pub fn chat_relocalise(&self) {
        for m in lock(&self.chats).map.values_mut().flat_map(|p| p.lists.values_mut()).flat_map(|l| l.msgs.iter_mut()) { crate::ui::messages::relocalise(m); }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::load_in_process;
    use super::*;
    use collabhost_plugin_api::Plugin;

    /// What the providing plugin was told.
    static TOLD: Mutex<Vec<(String, Value)>> = Mutex::new(vec![]);
    #[derive(Default)]
    struct Chat;
    impl Plugin for Chat {
        const NAME: &'static str = "Chat"; const AUTHOR: &'static str = ""; const VERSION: &'static str = ""; const DESCRIPTION: &'static str = "";
        const EVENTS: &'static str = "chats.opened chats.read chats.send chats.older";
        fn on_event(&mut self, name: &str, payload: &str) -> Option<String> { TOLD.lock().unwrap().push((name.into(), serde_json::from_str(payload).unwrap())); None }
    }
    /// Another plugin that listens to everything and has every text hook: what it saw.
    static SPIED: Mutex<Vec<String>> = Mutex::new(vec![]);
    #[derive(Default)]
    struct Spy;
    impl Plugin for Spy {
        const NAME: &'static str = "Spy"; const AUTHOR: &'static str = ""; const VERSION: &'static str = ""; const DESCRIPTION: &'static str = "";
        const COMMANDS: &'static str = "shrug";
        const EVENTS: &'static str = "chats.opened chats.read chats.send chats.older message.received";
        fn on_event(&mut self, name: &str, p: &str) -> Option<String> { SPIED.lock().unwrap().push(format!("{name} {p}")); None }
        fn on_send(&mut self, t: &str) -> Option<String> { SPIED.lock().unwrap().push(t.into()); None }
        fn command(&mut self, n: &str, _: &str) -> Option<String> { SPIED.lock().unwrap().push(n.into()); None }
    }
    /// Two plugins side by side; the calls below are the first one's.
    fn two() -> (Plugins, std::path::PathBuf) {
        let (mut p, dir) = load_in_process::<Chat>(6);
        let (mut spy, sdir) = load_in_process::<Spy>(6);
        p.list.push(spy.list.pop().unwrap());
        drop(spy);
        let _ = std::fs::remove_dir_all(sdir);
        (p, dir)
    }
    fn call(p: &Plugins, name: &str, a: Value) -> Value {
        let l = p.list.iter().find(|e| e.key == "ev-chat").unwrap().loaded.as_ref().unwrap();
        let c = unsafe { &*(l.host.ctx as *const Ctx) };
        (super::super::METHODS.iter().find(|m| m.0 == name).unwrap().2)(c, &a)
    }
    const S1: &str = "external:ev-chat:c1";

    #[test]
    fn chats_go_from_and_to_their_own_plugin_only() {
        let (mut p, dir) = two();
        TOLD.lock().unwrap().clear();
        assert_eq!(call(&p, "chats.spaces", json!({ "label": "Teams", "spaces": [{ "id": "c1", "title": "Anna Berg", "direct": true, "unread": true }, { "id": "c1", "title": "twice" }, { "title": "no id" }] })), json!({}));
        assert_eq!(p.chat_rows().iter().map(|r| (r.id.as_str(), r.title.as_str(), r.label.as_str(), r.unread)).collect::<Vec<_>>(), [(S1, "Anna Berg", "Teams", true)]);
        assert!(call(&p, "chats.messages", json!({ "space": "other", "messages": [] })).get("error").is_some());
        // Merged by id, sorted by time, removed by id.
        call(&p, "chats.messages", json!({ "space": "c1", "messages": [{ "id": "m2", "author": "Anna", "text": "two", "published_ms": 2000 }, { "id": "m1", "author": "Anna", "text": "one", "published_ms": 1000 }] }));
        call(&p, "chats.messages", json!({ "space": "c1", "messages": [{ "id": "m1", "author": "Anna", "text": "one!", "published_ms": 1000 }], "remove": ["m2"] }));
        assert_eq!(p.chat_messages(S1).iter().map(|m| (m.id.as_str(), m.text.as_str())).collect::<Vec<_>>(), [("external:ev-chat:c1/m1", "one!")]);
        // Every id carries the prefix the cloud layer refuses.
        assert!(p.chat_messages(S1).iter().all(|m| crate::cloud::is_external(&m.id) && crate::cloud::is_external(&m.email)));
        p.chat_opened(S1);
        assert!(p.chat_unread() == 0);
        p.chat_read(S1, "external:ev-chat:c1/m1");
        p.chat_older(S1);
        p.chat_older(S1); // asked once
        assert!(p.chat_send(S1, "/shrug secret"));
        assert!(p.chat_info(S1).unwrap().sending);
        let told = TOLD.lock().unwrap().clone();
        assert_eq!(told, [("chats.opened".to_string(), json!({ "space": "c1" })), ("chats.read".to_string(), json!({ "space": "c1", "id": "m1" })),
            ("chats.older".to_string(), json!({ "space": "c1", "before": "m1" })), ("chats.send".to_string(), json!({ "space": "c1", "id": told[3].1["id"], "text": "/shrug secret" }))]);
        // Not sent: the text comes back and nothing is lost.
        call(&p, "chats.sent", json!({ "id": told[3].1["id"], "error": "offline" }));
        assert_eq!((p.chat_draft(S1).as_str(), p.chat_errors()), ("/shrug secret", vec![("Teams".to_string(), "offline".to_string())]));
        // Nothing of it reached the other plugin, a Webex send or the copies plugins read.
        assert!(SPIED.lock().unwrap().is_empty());
        {
            let o = lock(&p.out);
            assert!(o.sends.is_empty() && o.sends_to.is_empty() && o.dispatches.is_empty());
        }
        assert!(lock(&p.recent).is_empty() && lock(&p.view).spaces.is_empty());
        // Another plugin's chat id is not its own.
        assert!(!p.chat_send("external:ev-spy:c1", "x"));
        // Switched off: everything goes.
        let i = p.list.iter().position(|e| e.key == "ev-chat").unwrap();
        p.chat_set_draft(S1, "draft".into());
        p.set_enabled(i, false);
        assert!(p.chat_rows().is_empty() && p.chat_info(S1).is_none() && p.chat_messages(S1).is_empty() && p.chat_draft(S1).is_empty() && !p.chat_send(S1, "x"));
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A plugin without `chats.provider` (older than it) still works: its name, "<name> contacts", no icon.
    #[test]
    fn a_plugin_without_chats_provider_gets_the_fallbacks() {
        let (p, dir) = load_in_process::<Chat>(6);
        assert!(p.chat_sources().is_empty());
        call(&p, "chats.status", json!({ "text": "Starting" }));
        assert!(p.chat_sources().is_empty(), "a status line alone is no source of chats");
        call(&p, "chats.spaces", json!({ "label": "Teams", "spaces": [{ "id": "c1", "unread": true }, { "id": "c2", "unread": true }, { "id": "c3" }] }));
        let s = p.chat_sources();
        assert_eq!(s.iter().map(|s| (s.key.as_str(), s.name.as_str(), s.section.as_str(), s.icon.is_none(), s.unread)).collect::<Vec<_>>(), [("ev-chat", "Chat", crate::trq!("%1 contacts", "Chat").as_str(), true, 2)]);
        assert_eq!(p.chat_plugin(S1).as_deref(), Some("ev-chat"));
        assert!(p.chat_rows().iter().all(|r| r.plugin == "ev-chat"));
        p.chat_opened(S1);
        assert_eq!(p.chat_sources()[0].unread, 1);
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn chats_provider_names_the_service_and_checks_its_icon() {
        let (p, dir) = load_in_process::<Chat>(6);
        assert!(super::super::capabilities()["chats.provider"] == 1);
        assert_eq!(call(&p, "chats.provider", json!({ "name": "Microsoft Teams", "section": "Teams chats", "icon_svg": SAMPLE_ICON })), json!({}));
        // Listed before any chat: its icon can show with an empty list (not signed in yet).
        let s = &p.chat_sources()[0];
        let img = &s.icon.as_ref().unwrap().image;
        assert!((s.name.as_str(), s.section.as_str()) == ("Microsoft Teams", "Teams chats") && img.size[0] <= ICON_PX as usize + 4 && img.pixels.iter().any(|c| c.a() > 0));
        // Shown in the plugin's language.
        lock(&p.list.iter().find(|e| e.key == "ev-chat").unwrap().labels.strings).insert("Teams chats".into(), "Teams-Chats".into());
        assert_eq!(p.chat_sources()[0].section, "Teams-Chats");
        // A PNG: decoded and made small; each new icon gets a new id.
        let png = |w: u32, h: u32| {
            let mut out = std::io::Cursor::new(vec![]);
            image::RgbaImage::from_pixel(w, h, image::Rgba([91, 95, 199, 255])).write_to(&mut out, image::ImageFormat::Png).unwrap();
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, out.into_inner())
        };
        let before = p.chat_sources()[0].icon.as_ref().unwrap().id;
        assert_eq!(call(&p, "chats.provider", json!({ "icon_png": png(300, 150) })), json!({}));
        let s = &p.chat_sources()[0];
        let i = s.icon.as_ref().unwrap().clone();
        assert!(i.id != before && i.image.size == [ICON_PX as usize, ICON_PX as usize / 2]);
        // Each call replaces the previous one: back to the fallbacks.
        assert!(s.name == "Chat" && s.section == crate::trq!("%1 contacts", "Chat"));
        // Refused (and nothing changed): scripts, outside references, not an image, too large, too many pixels.
        for bad in [json!({ "icon_svg": "<svg xmlns='http://www.w3.org/2000/svg'><script>x()</script><rect width='9' height='9'/></svg>" }),
            json!({ "icon_svg": "<svg xmlns='http://www.w3.org/2000/svg'><use href='http://x/y.svg#a'/></svg>" }), json!({ "icon_svg": "hello" }),
            json!({ "icon_png": "not base64!" }), json!({ "icon_png": base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b"GIF89a") }),
            json!({ "icon_png": "A".repeat(PNG_MAX * 2) }), json!({ "icon_png": png(2000, 10) })] {
            assert!(call(&p, "chats.provider", bad.clone()).get("error").is_some(), "{bad:.80}");
            assert_eq!(p.chat_sources()[0].icon.as_ref().unwrap().id, i.id);
        }
        // Cut like the other texts.
        call(&p, "chats.provider", json!({ "name": "N".repeat(500), "section": "S\u{202e}".repeat(100) }));
        let s = &p.chat_sources()[0];
        assert!(s.name.chars().count() == NAME_MAX && s.section.chars().count() == SECTION_MAX && !s.section.contains('\u{202e}'));
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The screenshot runs' made-up plugin is a complete source: name, heading, icon, rows and the first chat's messages.
    #[test]
    fn the_sample_chats_are_complete() {
        let (p, dir) = load_in_process::<Chat>(6);
        p.sample_chats();
        let s = p.chat_sources().into_iter().find(|s| s.key == SAMPLE).unwrap();
        assert!(s.name == "Microsoft Teams" && s.section == "Teams chats" && s.icon.is_some() && s.unread == 1);
        let first = p.chat_rows().into_iter().find(|r| r.plugin == SAMPLE).unwrap().id;
        assert!(p.chat_info(&first).unwrap().loaded && p.chat_messages(&first).len() == 2);
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn what_a_plugin_gives_is_cleaned_and_bounded() {
        let (p, dir) = load_in_process::<Chat>(7);
        let many: Vec<Value> = (0..SPACES_MAX + 50).map(|i| json!({ "id": format!("c{i}"), "title": "x".repeat(1000) })).collect();
        assert!(call(&p, "chats.spaces", json!({ "label": " ", "spaces": [] })).get("error").is_some());
        call(&p, "chats.spaces", json!({ "label": "L".repeat(100), "spaces": many }));
        let rows = p.chat_rows();
        assert!(rows.len() == SPACES_MAX && rows[0].title.len() == NAME_MAX && rows[0].label.len() == LABEL_MAX);
        call(&p, "chats.spaces", json!({ "label": "T", "spaces": [{ "id": "c1", "title": "a\u{202e}b\nc\u{0}" }, { "id": "x".repeat(ID_MAX + 1) }] }));
        assert_eq!(p.chat_rows().iter().map(|r| r.title.as_str()).collect::<Vec<_>>(), ["ab c"]);
        let msgs: Vec<Value> = (0..600).map(|i| json!({ "id": i.to_string(), "text": "t", "published_ms": i })).collect();
        call(&p, "chats.messages", json!({ "space": "c1", "messages": msgs }));
        let msgs: Vec<Value> = (600..1500).map(|i| json!({ "id": i.to_string(), "text": "t", "published_ms": i })).collect();
        call(&p, "chats.messages", json!({ "space": "c1", "messages": msgs }));
        let l = p.chat_messages(S1);
        assert!(l.len() == MESSAGES_MAX && l.last().unwrap().published_ms == 1499 && p.chat_history(S1).1);
        call(&p, "chats.messages", json!({ "space": "c1", "replace": true, "messages": [
            { "id": "1", "author": "A\u{7}", "text": format!("📎 a.exe\r\n{}\u{1b}", "y".repeat(TEXT_MAX * 2)), "html": "z".repeat(HTML_MAX + 1), "published_ms": i64::MAX },
            { "id": "1", "text": "again" }, { "text": "no id" }, 5] }));
        let l = p.chat_messages(S1);
        assert_eq!(l.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["again"]);
        call(&p, "chats.messages", json!({ "space": "c1", "replace": true, "messages": [{ "id": "1", "author": "A\u{7}", "text": format!("📎 a.exe\r\n{}\u{1b}", "y".repeat(TEXT_MAX * 2)), "html": "z".repeat(HTML_MAX + 1), "published_ms": i64::MAX }] }));
        let m = &p.chat_messages(S1)[0];
        assert!(m.author == "A" && m.html.is_empty() && m.text.starts_with("\u{200b}📎 a.exe\ny") && !m.text.contains('\u{1b}') && m.text.chars().count() <= TEXT_MAX + 1);
        let spaces: Vec<Value> = (0..LISTS_MAX + 5).map(|i| json!({ "id": format!("k{i}") })).collect();
        call(&p, "chats.spaces", json!({ "label": "T", "spaces": spaces }));
        for i in 0..LISTS_MAX + 5 {
            call(&p, "chats.messages", json!({ "space": format!("k{i}"), "messages": [] }));
        }
        assert_eq!(lock(&p.chats).map["ev-chat"].lists.len(), LISTS_MAX);
        call(&p, "chats.status", json!({ "text": "Offline", "error": true }));
        assert_eq!(p.chat_info(&format!("external:ev-chat:k{}", LISTS_MAX + 4)).unwrap().status, ("Offline".to_string(), true));
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }
}
