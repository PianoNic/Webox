//! External chats (`chats.*`, docs/plugins.md "External chats"): conversations of another service that a plugin provides. They
//! are kept here, apart from the window's own spaces, messages, drafts and selection, so nothing that works on those (sending,
//! drafts, search, notifications, the data API, other plugins' hooks) ever sees them; the window draws them with ui/external.rs.
//! Every id gets `cloud::EXTERNAL_PREFIX` and the plugin's key in front, which the cloud layer refuses (cloud/external.rs).
//!
//! What a plugin gives is untrusted: ids, names and texts are cleaned and cut, lists are capped, HTML is only ever read by the
//! message list's HTML-subset reader (which loads nothing), an icon is checked like a theme's (`icons::check_svg`) or decoded
//! within size limits and drawn from a small raster, pictures are only bytes the plugin hands over for an attachment Webox
//! asked it for (Webox never fetches an address of the service, so it never holds the person's token for it).
//!
//! `chats.provider` (optional, newer than the other methods) names the service, the heading of its chats and its icon; a plugin
//! that never calls it gets its own name, "<name> contacts" and its initials.
//!
//! What the person can do in a provider's chats besides sending (reply, edit, delete, react, typing, pictures) follows the
//! events its plugin listens to ([`Can`]): the window shows only those controls.
use super::{lock, Ctx, Plugins};
use crate::cloud::{Attachment, Message, Reaction, Reactor, Space, SysArg, SysEvent, SysKind, EXTERNAL_PREFIX};
use base64::Engine;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Limits per plugin: spaces, spaces that hold messages (the one touched longest ago is dropped first), messages per space,
/// messages per call, actions waiting for `chats.sent`.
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
/// Per message: reactions, people named per reaction, pictures; bytes of a reaction's emoji.
const REACTIONS_MAX: usize = 50;
const PEOPLE_MAX: usize = 50;
const PICTURES_MAX: usize = 20;
const EMOJI_MAX: usize = 32;
/// A picture's bytes; all pictures not yet taken by the window; attachments asked for per plugin (then forgotten).
const PICTURE_MAX: usize = 16 << 20;
const PICTURES_WAITING_MAX: usize = 64 << 20;
const ASKED_MAX: usize = 4000;
/// `chats.avatar`: a picture's bytes; the chats and people with one per plugin; all avatars not yet taken by the window.
const AVATAR_MAX: usize = 1 << 20;
const AVATARS_MAX: usize = 2000;
const AVATARS_WAITING_MAX: usize = 16 << 20;
/// People typing per chat; notifications waiting for the window; the characters of a notification's text.
const TYPERS_MAX: usize = 20;
const NOTES_MAX: usize = 20;
const NOTE_MAX: usize = 500;
/// A request for older messages counts as answered after this long; a typer without news stops after this long; an action
/// other than sending that `chats.sent` never answered is forgotten after this long.
const OLDER_SECS: u64 = 30;
const TYPING_SECS: u64 = 10;
const ACTION_SECS: u64 = 120;
/// `chats.provider`: the heading in characters, the icon's raster in px, a PNG's bytes and sides.
const SECTION_MAX: usize = 40;
const ICON_PX: u32 = 96;
const PNG_MAX: usize = 256 << 10;
const PNG_SIDE_MAX: u32 = 1024;

/// The key of the made-up plugin of screenshot runs (`Plugins::sample_chats`), and its icon: a "T" in a rounded square outline,
/// one colour (drawn as a mask).
pub const SAMPLE: &str = "sample.chats";
const SAMPLE_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3.75" y="3.75" width="16.5" height="16.5" rx="4" fill="none" stroke="#fff" stroke-width="1.5"/><path d="M8 8h8v1.5h-3.25V16.5h-1.5V9.5H8z" fill="#fff"/></svg>"##;

/// The events a plugin listens to for what the person can do in its chats, besides `chats.send`.
pub const REPLY: &str = "chats.reply";
pub const EDIT: &str = "chats.edit";
pub const DELETE: &str = "chats.delete";
pub const REACT: &str = "chats.react";
pub const TYPING: &str = "chats.typing";
pub const ATTACHMENT: &str = "chats.attachment";

/// What the person can do in a provider's chats: the events its plugin listens to. Editing and deleting are for one's own
/// messages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Can { pub reply: bool, pub edit: bool, pub delete: bool, pub react: bool, pub typing: bool, pub pictures: bool }
fn can_of(events: &[String]) -> Can {
    let has = |n: &str| events.iter().any(|e| e == n);
    Can { reply: has(REPLY), edit: has(EDIT), delete: has(DELETE), react: has(REACT), typing: has(TYPING), pictures: has(ATTACHMENT) }
}

/// An action waiting for `chats.sent`: a send or reply keeps its text (it goes back into the message box when it fails).
struct Pending { space: String, text: Option<String>, at: Instant }

#[derive(Default)]
struct List { msgs: Vec<Message>, start: bool, older: Option<Instant>, generation: u32, touched: u64 }

/// A plugin's icon, ready to become a texture; `id` changes with every new icon. `mask`: an SVG, drawn as a mask in the colour of
/// the navigation's own icons (white with the drawing's coverage as alpha); a PNG keeps its colours.
#[derive(Clone)]
pub struct Icon { pub id: u64, pub image: Arc<eframe::egui::ColorImage>, pub mask: bool }

#[derive(Default)]
struct Provider {
    label: String, status: (String, bool), spaces: Vec<Space>, lists: HashMap<String, List>,
    /// `chats.provider` (English, shown through the plugin's translations `strings`), the plugin's own name, and whether it
    /// gave its list or `chats.provider` (then it is a source of chats, with an icon in the navigation when shown apart).
    name: String, section: String, icon: Option<Icon>, plugin_name: String, strings: super::i18n::Strings, shown: bool,
    /// Text typed per space and the actions waiting for `chats.sent` (action id -> what); in memory only.
    drafts: HashMap<String, String>, sends: HashMap<String, Pending>, errors: Vec<String>, seq: u64,
    /// Who types where: space -> (person, name, since).
    typing: HashMap<String, Vec<(String, String, Instant)>>,
    /// The pictures asked for (keys), so each is asked once and only those are taken.
    asked: HashSet<String>,
    /// The chats and people given a picture (`chats.avatar`), to bound them.
    avatars: HashSet<String>,
}
/// A notification a plugin asked for (`chats.notify`).
#[derive(Clone, Debug, PartialEq)]
pub struct Note { pub space: String, pub label: String, pub title: String, pub author: String, pub text: String, pub direct: bool, pub mention: bool }
#[derive(Default)]
pub struct Chats { map: BTreeMap<String, Provider>, pictures: Vec<(String, Vec<u8>)>, avatars: Vec<(String, Vec<u8>)>, notes: Vec<Note> }
pub type Shared = Arc<Mutex<Chats>>;

/// A row of the space list; `label` is where it comes from ("Teams"), `plugin` the key of the plugin that gives it.
pub struct Row { pub id: String, pub title: String, pub direct: bool, pub unread: bool, pub label: String, pub plugin: String }
/// A plugin that gives chats: its key, the service's name ("Microsoft Teams"), the heading of its chats ("Teams chats") and
/// its icon, each with the fallback for a plugin without `chats.provider`; how many of its chats are unread.
#[derive(Clone)]
pub struct Source { pub key: String, pub name: String, pub section: String, pub icon: Option<Icon>, pub unread: usize }
/// The state of an open external chat besides its messages: `status` is the plugin's line (text, is an error), `typing` the
/// names of the people typing there.
pub struct Info { pub title: String, pub label: String, pub status: (String, bool), pub sending: bool, pub loaded: bool, pub can: Can, pub typing: Vec<String> }

impl Chats {
    /// Drops everything of a plugin (switched off, unloaded).
    pub fn forget(&mut self, key: &str) {
        self.map.remove(key);
        let p = full(key, "");
        self.pictures.retain(|x| !x.0.starts_with(&p));
        self.avatars.retain(|x| !x.0.starts_with(&p));
        self.notes.retain(|n| !n.space.starts_with(&p));
    }
    fn owner(&self, space: &str) -> Option<(&String, &Provider, usize)> {
        self.map.iter().find_map(|(k, p)| p.spaces.iter().position(|s| s.id == space).map(|i| (k, p, i)))
    }
    fn owner_mut(&mut self, space: &str) -> Option<&mut Provider> { self.map.values_mut().find(|p| p.spaces.iter().any(|s| s.id == space)) }
    /// The chat a message (by its full id, `<space>/<id>`) belongs to and the message's own id; the longest chat id wins.
    fn split(&self, msg: &str) -> Option<(String, String)> {
        self.map.values().flat_map(|p| &p.spaces).filter(|s| msg.len() > s.id.len() + 1 && msg.starts_with(&s.id) && msg.as_bytes()[s.id.len()] == b'/')
            .max_by_key(|s| s.id.len()).map(|s| (s.id.clone(), msg[s.id.len() + 1..].to_string()))
    }
}

/// One line of plain text: no control or text-direction characters, at most `max` characters.
fn line(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).unwrap_or("").chars().map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(max).collect::<String>().trim().to_string()
}
/// A message's text. "📎 name" lines stay text: in Webex messages they stand for shared files.
fn body(v: Option<&Value>, max: usize) -> String {
    let t: String = v.and_then(Value::as_str).unwrap_or("").replace("\r\n", "\n").chars().filter(|c| !c.is_control() || *c == '\n').take(max).collect();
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

/// `icon_svg` (SVG markup, checked like a theme's icon; a mask, tinted like the navigation's icons) or `icon_png` (base64 PNG, at
/// most 256 KB and 1024 px a side, in its colours), drawn once into a small raster. None: neither given.
fn icon(a: &Value) -> Result<Option<Icon>, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let mask = a.get("icon_svg").is_some();
    let image = if let Some(svg) = a.get("icon_svg").and_then(Value::as_str) {
        crate::icons::check_svg(svg.as_bytes()).map_err(|e| format!("icon_svg: {e}"))?;
        crate::icons::raster_mask(svg.as_bytes(), ICON_PX).ok_or("icon_svg: cannot be drawn")?
    } else if let Some(b64) = a.get("icon_png").and_then(Value::as_str) {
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
    Ok(Some(Icon { id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed), image: Arc::new(image), mask }))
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
fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") }
/// A reaction's emoji: a short text without spaces, control or ASCII letters (never a word drawn as a reaction).
fn emoji(v: Option<&Value>) -> Option<String> {
    let e = v.and_then(Value::as_str)?.trim();
    (!e.is_empty() && e.len() <= EMOJI_MAX && !e.chars().any(|c| c.is_whitespace() || c.is_control() || c.is_ascii_alphabetic())).then(|| e.to_string())
}
/// The same emoji with and without its presentation selector.
fn same_emoji(a: &str, b: &str) -> bool { a.replace('\u{fe0f}', "") == b.replace('\u{fe0f}', "") }
fn list<'a>(a: &'a Value, k: &str) -> &'a [Value] { a.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() }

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
    p.typing.retain(|id, _| out.iter().any(|s| &s.id == id));
    (p.label, p.spaces, p.shown) = (label, out, true);
    drop(ch);
    crate::ui::wake();
    ok()
}

/// A message's `system` kind (version 2 of `chats.messages`): which icon its system row gets. None: an ordinary message.
fn system_kind(v: Option<&Value>) -> Option<SysKind> {
    Some(match v?.as_str()? {
        "call" => SysKind::Call,
        "missed_call" => SysKind::MissedCall,
        "join" => SysKind::Join,
        "leave" => SysKind::Leave,
        "rename" => SysKind::Rename,
        _ => SysKind::Other,
    })
}

/// One message of `chats.messages`, and the id of the message it answers (`reply_to`, full) if any.
fn message(key: &str, space: &str, m: &Value) -> Option<(Message, Option<String>)> {
    let id = id_of(m.get("id"))?;
    let mid = format!("{space}/{id}");
    let author = line(m.get("author"), NAME_MAX);
    let html = m.get("html").and_then(Value::as_str).filter(|h| h.len() <= HTML_MAX).unwrap_or("").to_string();
    let ms = m.get("published_ms").and_then(Value::as_i64).unwrap_or(0).clamp(0, 253_402_300_799_000); // year 9999
    let t = crate::i18n::parts(ms.div_euclid(1000));
    let (date, time) = if ms == 0 { Default::default() } else { (format!("{:04}-{:02}-{:02}", t.year, t.month, t.day), format!("{:02}:{:02}", t.hour, t.minute)) };
    // Who wrote it: groups a person's messages.
    let who = Some(line(m.get("author_id"), ID_MAX)).filter(|w| !w.is_empty()).unwrap_or_else(|| author.clone());
    let edited = flag(m, "edited") || m.get("edited_ms").and_then(Value::as_i64).is_some_and(|t| t > 0);
    let mut out = Message { id: mid.clone(), email: full(key, &format!("@{who}")), author, text: body(m.get("text"), TEXT_MAX), html, mine: flag(m, "mine"), edited, published_ms: ms, date, time, ..Default::default() };
    if flag(m, "deleted") {
        // Gone on the service: a line in its place, nothing to act on (`deleted` hides the message's actions).
        (out.text, out.html, out.deleted) = (crate::trq!("This message was deleted.").into_owned(), String::new(), super::kept::STYLE_PLAIN);
        return Some((out, None));
    }
    if let Some(kind) = system_kind(m.get("system")) {
        // Something that happened in the chat (a call, someone joined): a system row with its icon, its text as one line.
        let notice = line(m.get("text"), NAME_MAX * 4);
        if notice.is_empty() { return None; }
        out.sys = Some(Box::new(SysEvent { kind, template: "{{0}}", args: vec![SysArg::Text(notice.clone())] }));
        (out.notice, out.text, out.html, out.mine) = (notice.clone(), notice, String::new(), false);
        return Some((out, None));
    }
    let mut seen = HashSet::new();
    out.reactions = list(m, "reactions").iter().filter_map(|r| {
        let name = emoji(r.get("emoji")).filter(|e| seen.insert(e.replace('\u{fe0f}', "")))?;
        let users: Vec<Reactor> = list(r, "people").iter().take(PEOPLE_MAX).map(|p| line(Some(p), NAME_MAX)).filter(|n| !n.is_empty()).map(|name| Reactor { name, ..Default::default() }).collect();
        let mine = flag(r, "mine");
        let count = (r.get("count").and_then(Value::as_u64).unwrap_or(0).min(1_000_000) as u32).max(users.len() as u32).max(u32::from(mine));
        (count > 0).then(|| Reaction { name, count, mine: mine.then(|| "external".into()), users })
    }).take(REACTIONS_MAX).collect();
    let mut ids = HashSet::new();
    out.images = list(m, "attachments").iter().filter(|x| x.get("kind").and_then(Value::as_str) == Some("image")).filter_map(|x| {
        let aid = id_of(x.get("id")).filter(|i| ids.insert(i.clone()))?;
        let mime = line(x.get("mime"), 60);
        let px = |k: &str| x.get(k).and_then(Value::as_u64).unwrap_or(0).min(16_384) as u32;
        Some(Attachment { key: format!("{mid}#{aid}"), name: line(x.get("name"), NAME_MAX), mime: if mime.starts_with("image/") { mime } else { String::new() },
            size: x.get("size").and_then(Value::as_u64).unwrap_or(0), width: px("width"), height: px("height"), giphy: None })
    }).take(PICTURES_MAX).collect();
    Some((out, id_of(m.get("reply_to")).map(|r| format!("{space}/{r}"))))
}

/// A reply's HTML with the quote of the message it answers in front, as the message list draws quotes (author line, text).
fn quoted(author: &str, text: &str, html: &str, plain: &str) -> String {
    let said: String = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(200).collect();
    let own = if html.trim().is_empty() { format!("<p>{}</p>", esc(plain).replace('\n', "<br>")) } else { html.to_string() };
    format!("<blockquote><p>{}</p><p>{}</p></blockquote>{own}", esc(author), esc(&said))
}

/// `chats.messages {"space", "messages": [...], "remove"?: [ids], "replace"?: bool, "start"?: bool}`: adds messages or replaces
/// those with the same id. Each message: `{"id", "author", "author_id"?, "text", "html"?, "mine"?, "published_ms", "edited"?,
/// "edited_ms"?, "deleted"?, "reply_to"?, "reactions"?: [{"emoji", "count", "mine"?, "people"?}], "attachments"?: [{"id",
/// "kind": "image", "name"?, "mime"?, "size"?, "width"?, "height"?}], "system"?: kind}` (a system row, version 2).
pub(super) fn messages(c: &Ctx, a: &Value) -> Value {
    let Some(space) = id_of(a.get("space")).map(|i| full(&c.plugin, &i)) else { return error("space missing") };
    let new: Vec<(Message, Option<String>)> = list(a, "messages").iter().take(MESSAGES_MAX).filter_map(|m| message(&c.plugin, &space, m)).collect();
    let mut gone: HashSet<String> = list(a, "remove").iter().take(MESSAGES_MAX).filter_map(|i| id_of(Some(i))).map(|i| format!("{space}/{i}")).collect();
    let mut ch = lock(&c.chats);
    let Some(p) = ch.map.get_mut(&c.plugin).filter(|p| p.spaces.iter().any(|s| s.id == space)) else { return error("unknown space: chats.spaces lists it first") };
    p.seq += 1;
    let seq = p.seq;
    // Their message arrived: they stopped typing it.
    if let Some(t) = p.typing.get_mut(&space) { t.retain(|x| !new.iter().any(|(m, _)| !m.mine && m.email == full(&c.plugin, &format!("@{}", x.0)))); }
    let l = p.lists.entry(space.clone()).or_default();
    if flag(a, "replace") { l.msgs.clear(); l.start = false; }
    if l.older.take().is_some() { l.generation += 1; }
    l.start |= flag(a, "start");
    l.touched = seq;
    // The newest one wins when a call names a message twice.
    let mut fresh: Vec<(Message, Option<String>)> = vec![];
    for m in new.into_iter().rev() { if gone.insert(m.0.id.clone()) { fresh.push(m); } }
    fresh.reverse();
    // A reply without a quote of its own gets one of the message it answers, if that is here.
    let quotes: Vec<Option<String>> = fresh.iter().map(|(m, to)| {
        let to = to.as_ref().filter(|_| !m.html.trim_start().starts_with("<blockquote"))?;
        let q = fresh.iter().map(|f| &f.0).chain(l.msgs.iter()).find(|x| &x.id == to && x.deleted == 0)?;
        Some(quoted(&q.author, &q.text, &m.html, &m.text)).filter(|h| h.len() <= HTML_MAX)
    }).collect();
    let mut fresh: Vec<Message> = fresh.into_iter().zip(quotes).map(|((mut m, _), q)| { if let Some(h) = q { m.html = h; } m }).collect();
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

/// `chats.sent {"id", "error"?}`: an action (`chats.send`, `.reply`, `.edit`, `.delete`, `.react`) is done. With an error it is
/// shown, and a sent text goes back into the message box.
pub(super) fn sent(c: &Ctx, a: &Value) -> Value {
    let Some(id) = id_of(a.get("id")) else { return error("id missing") };
    let mut ch = lock(&c.chats);
    let Some(p) = ch.map.get_mut(&c.plugin) else { return error("unknown id") };
    let Some(x) = p.sends.remove(&id) else { return error("unknown id") };
    let e = line(a.get("error"), STATUS_MAX);
    if !e.is_empty() {
        if let Some(text) = x.text {
            let d = p.drafts.entry(x.space).or_default();
            *d = if d.is_empty() { text } else { format!("{text}\n{d}") };
        }
        p.errors.push(e);
    }
    drop(ch);
    crate::ui::wake();
    ok()
}

/// `chats.typing {"space", "person", "name"?, "on"?}`: someone types in the chat (`on` false: stopped). Shown for 10 s unless
/// said again.
pub(super) fn typing(c: &Ctx, a: &Value) -> Value {
    let Some(space) = id_of(a.get("space")).map(|i| full(&c.plugin, &i)) else { return error("space missing") };
    let Some(person) = id_of(a.get("person")) else { return error("person missing") };
    let name = Some(line(a.get("name"), NAME_MAX)).filter(|n| !n.is_empty()).unwrap_or_else(|| person.chars().take(NAME_MAX).collect());
    let mut ch = lock(&c.chats);
    let Some(p) = ch.map.get_mut(&c.plugin).filter(|p| p.spaces.iter().any(|s| s.id == space)) else { return error("unknown space: chats.spaces lists it first") };
    let t = p.typing.entry(space).or_default();
    t.retain(|x| x.0 != person && x.2.elapsed().as_secs() < TYPING_SECS);
    if a.get("on").and_then(Value::as_bool).unwrap_or(true) && t.len() < TYPERS_MAX { t.push((person, name, Instant::now())); }
    drop(ch);
    crate::ui::wake();
    ok()
}

/// `chats.attachment {"space", "message", "attachment", "data"}` (base64) or `{..., "error"}`: the bytes of a picture Webox
/// asked for with the `chats.attachment` event.
pub(super) fn attachment(c: &Ctx, a: &Value) -> Value {
    let (Some(space), Some(msg), Some(att)) = (id_of(a.get("space")), id_of(a.get("message")), id_of(a.get("attachment"))) else { return error("space, message and attachment missing") };
    let key = format!("{}/{msg}#{att}", full(&c.plugin, &space));
    let mut ch = lock(&c.chats);
    if !ch.map.get(&c.plugin).is_some_and(|p| p.asked.contains(&key)) { return error("not asked for"); }
    if a.get("error").is_some() { return ok(); } // shown as a picture that failed to load
    let Some(b64) = a.get("data").and_then(Value::as_str).filter(|d| d.len() <= PICTURE_MAX / 3 * 4 + 4) else { return error("data: base64, at most 16 MB") };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) else { return error("data: not base64") };
    if bytes.is_empty() { return error("data: empty"); }
    ch.pictures.retain(|x| x.0 != key);
    ch.pictures.push((key, bytes));
    // Not taken by the window (it is not drawing): the oldest go first.
    while ch.pictures.iter().map(|x| x.1.len()).sum::<usize>() > PICTURES_WAITING_MAX { ch.pictures.remove(0); }
    drop(ch);
    crate::ui::wake();
    ok()
}

/// Whether `b` starts like a PNG, JPEG, GIF or WebP picture.
fn is_picture(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG") || b.starts_with(b"\xff\xd8\xff") || b.starts_with(b"GIF8") || (b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP")
}

/// `chats.avatar {"space" | "person", "data"}` (base64 PNG, JPEG, GIF or WebP, at most 1 MB): the picture of a chat (its row) or
/// of a person (`author_id` of their messages), instead of initials. Each call replaces that chat's or person's picture.
pub(super) fn avatar(c: &Ctx, a: &Value) -> Value {
    let key = match (id_of(a.get("space")), id_of(a.get("person"))) {
        (Some(s), None) => full(&c.plugin, &s),
        (None, Some(p)) => full(&c.plugin, &format!("@{p}")),
        _ => return error("space or person missing"),
    };
    let Some(b64) = a.get("data").and_then(Value::as_str).filter(|d| d.len() <= AVATAR_MAX / 3 * 4 + 4) else { return error("data: base64, at most 1 MB") };
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64) else { return error("data: not base64") };
    if !is_picture(&bytes) { return error("data: not a PNG, JPEG, GIF or WebP picture"); }
    let mut ch = lock(&c.chats);
    let p = own(&mut ch, c);
    if !key.contains(":@") && !p.spaces.iter().any(|s| s.id == key) { return error("unknown space: chats.spaces lists it first"); }
    if !p.avatars.contains(&key) && p.avatars.len() >= AVATARS_MAX { return error("too many pictures"); }
    p.avatars.insert(key.clone());
    ch.avatars.retain(|x| x.0 != key);
    ch.avatars.push((key, bytes));
    while ch.avatars.iter().map(|x| x.1.len()).sum::<usize>() > AVATARS_WAITING_MAX { ch.avatars.remove(0); }
    drop(ch);
    crate::ui::wake();
    ok()
}

/// `chats.notify {"space", "text", "author"?, "title"?, "mention"?}`: a desktop notification for a new message, shown as Webex
/// messages' are (Do not disturb, quiet hours and the notification settings apply); a click opens the chat.
pub(super) fn notify(c: &Ctx, a: &Value) -> Value {
    let Some(space) = id_of(a.get("space")).map(|i| full(&c.plugin, &i)) else { return error("space missing") };
    let text = body(a.get("text"), NOTE_MAX).trim().to_string();
    if text.is_empty() { return error("text missing"); }
    let mut ch = lock(&c.chats);
    let Some(p) = ch.map.get(&c.plugin) else { return error("unknown space: chats.spaces lists it first") };
    let Some(s) = p.spaces.iter().find(|s| s.id == space) else { return error("unknown space: chats.spaces lists it first") };
    let title = Some(line(a.get("title"), NAME_MAX)).filter(|t| !t.is_empty()).unwrap_or_else(|| s.title.clone());
    let n = Note { space, label: p.label.clone(), title, author: line(a.get("author"), NAME_MAX), text, direct: s.direct, mention: flag(a, "mention") };
    if ch.notes.len() >= NOTES_MAX { ch.notes.remove(0); }
    ch.notes.push(n);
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
    /// What the person can do in the chats of the plugin that provides `space`.
    pub fn chat_can(&self, space: &str) -> Can {
        let Some(key) = lock(&self.chats).owner(space).map(|o| o.0.clone()) else { return Can::default() };
        self.loaded_key(&key).map(|l| can_of(&l.events)).unwrap_or_default()
    }
    /// An action that `chats.sent` answers: event `name` with a new `id`; `text` comes back into the message box if it fails.
    /// False: not taken (no such chat, the plugin does not do it, too many waiting).
    fn chat_action(&self, space: &str, name: &str, more: Value, text: Option<&str>) -> bool {
        let id = {
            let mut ch = lock(&self.chats);
            let Some(p) = ch.owner_mut(space) else { return false };
            p.sends.retain(|_, x| x.text.is_some() || x.at.elapsed() < Duration::from_secs(ACTION_SECS));
            if p.sends.len() >= SENDS_MAX { return false; }
            p.seq += 1;
            let id = format!("s{}", p.seq);
            p.sends.insert(id.clone(), Pending { space: space.to_string(), text: text.map(str::to_string), at: Instant::now() });
            id
        };
        let mut payload = json!({ "id": id });
        if let (Some(p), Some(m)) = (payload.as_object_mut(), more.as_object()) { p.extend(m.clone()); }
        let taken = self.chat_event(space, name, payload);
        if !taken { if let Some(p) = lock(&self.chats).owner_mut(space) { p.sends.remove(&id); } }
        taken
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
        let mut info = {
            let ch = lock(&self.chats);
            let (_, p, i) = ch.owner(space)?;
            let typing = p.typing.get(space).map(|t| t.iter().filter(|x| x.2.elapsed().as_secs() < TYPING_SECS).map(|x| x.1.clone()).collect()).unwrap_or_default();
            Info { title: p.spaces[i].title.clone(), label: p.label.clone(), status: p.status.clone(), sending: p.sends.values().any(|s| s.space == space && s.text.is_some()),
                loaded: p.lists.contains_key(space), can: Can::default(), typing }
        };
        info.can = self.chat_can(space);
        Some(info)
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
    pub fn chat_send(&self, space: &str, text: &str) -> bool { self.chat_action(space, "chats.send", json!({ "text": text }), Some(text)) }
    /// `chats.reply`: `text` answers message `parent` (full id).
    pub fn chat_reply(&self, parent: &str, text: &str) -> bool {
        let Some((space, raw)) = lock(&self.chats).split(parent) else { return false };
        self.chat_action(&space, REPLY, json!({ "parent": raw, "text": text }), Some(text))
    }
    /// `chats.edit`: my message `msg` (full id) gets `text`.
    pub fn chat_edit(&self, msg: &str, text: &str) -> bool {
        let Some((space, raw)) = lock(&self.chats).split(msg) else { return false };
        self.chat_action(&space, EDIT, json!({ "message": raw, "text": text }), None)
    }
    /// `chats.delete`: my message `msg` (full id) is deleted.
    pub fn chat_delete(&self, msg: &str) -> bool {
        let Some((space, raw)) = lock(&self.chats).split(msg) else { return false };
        self.chat_action(&space, DELETE, json!({ "message": raw }), None)
    }
    /// `chats.react`: adds my reaction `emoji` to `msg` (full id), or takes it back if I reacted so. The chip changes at once;
    /// the plugin's next `chats.messages` for the message has the last word.
    pub fn chat_react(&self, msg: &str, emoji: &str) -> bool {
        let Some((space, raw)) = lock(&self.chats).split(msg) else { return false };
        let on = !self.chat_messages(&space).iter().find(|m| m.id == msg).is_some_and(|m| m.reactions.iter().any(|r| same_emoji(&r.name, emoji) && r.mine.is_some()));
        if !self.chat_action(&space, REACT, json!({ "message": raw, "emoji": emoji, "on": on }), None) { return false; }
        let mut ch = lock(&self.chats);
        if let Some(m) = ch.owner_mut(&space).and_then(|p| p.lists.get_mut(&space)).and_then(|l| l.msgs.iter_mut().find(|m| m.id == msg)) {
            m.rev = 0;
            match (m.reactions.iter().position(|r| same_emoji(&r.name, emoji)), on) {
                (Some(i), true) => { let r = &mut m.reactions[i]; r.count += 1; r.mine = Some("external".into()); }
                (Some(i), false) => { let r = &mut m.reactions[i]; r.count = r.count.saturating_sub(1); r.mine = None; if r.count == 0 { m.reactions.remove(i); } }
                (None, true) => m.reactions.push(Reaction { name: emoji.to_string(), count: 1, mine: Some("external".into()), users: vec![] }),
                (None, false) => {}
            }
        }
        drop(ch);
        crate::ui::wake();
        true
    }
    /// `chats.typing`: I started (`on`) or stopped typing in `space`. Not answered.
    pub fn chat_typing(&self, space: &str, on: bool) -> bool { self.chat_event(space, TYPING, json!({ "on": on })) }
    /// `chats.attachment`: the bytes of picture `a` of message `m` are wanted (asked once; `chats.attachment` brings them).
    pub fn chat_want(&self, m: &Message, a: &Attachment) {
        let Some(att) = a.key.strip_prefix(m.id.as_str()).and_then(|k| k.strip_prefix('#')).map(str::to_string) else { return };
        let (space, raw) = {
            let mut ch = lock(&self.chats);
            let Some((space, raw)) = ch.split(&m.id) else { return };
            let Some(p) = ch.owner_mut(&space) else { return };
            if p.asked.len() >= ASKED_MAX { p.asked.clear(); }
            if !p.asked.insert(a.key.clone()) { return; }
            (space, raw)
        };
        self.chat_event(&space, ATTACHMENT, json!({ "message": raw, "attachment": att }));
    }
    /// The pictures that arrived since the last call: (key, bytes).
    pub fn chat_pictures(&self) -> Vec<(String, Vec<u8>)> { std::mem::take(&mut lock(&self.chats).pictures) }
    /// The chat and people pictures (`chats.avatar`) that arrived since the last call: (key, bytes). A chat's key is its id, a
    /// person's the `email` of their messages.
    pub fn chat_avatars(&self) -> Vec<(String, Vec<u8>)> { std::mem::take(&mut lock(&self.chats).avatars) }
    /// The notifications asked for since the last call.
    pub fn chat_notes(&self) -> Vec<Note> { std::mem::take(&mut lock(&self.chats).notes) }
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
            .into_iter().filter_map(|(id, author, text, mine, ms)| message(SAMPLE, &space, &json!({ "id": id, "author": author, "author_id": if mine { "me" } else { "anna" }, "text": text, "mine": mine, "published_ms": ms })).map(|x| x.0)).collect();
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
    fn call(p: &Plugins, name: &str, a: Value) -> Value { call_as(p, "ev-chat", name, a) }
    fn call_as(p: &Plugins, key: &str, name: &str, a: Value) -> Value {
        let l = p.list.iter().find(|e| e.key == key).unwrap().loaded.as_ref().unwrap();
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
        // An SVG is a mask, tinted like the navigation's own icons: its colours are dropped (white, the shape as alpha).
        assert!(s.icon.as_ref().unwrap().mask);
        let purple = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20" rx="5" fill="#5B5FC7"/></svg>"##;
        assert_eq!(call(&p, "chats.provider", json!({ "icon_svg": purple })), json!({}));
        let i = p.chat_sources()[0].icon.clone().unwrap();
        // So the tint the window draws it with (the icon colour at rest, selected, highlighted) is all the colour it has.
        assert!(i.mask && i.image.pixels.contains(&eframe::egui::Color32::WHITE) && i.image.pixels.iter().all(|c| c.r() == c.g() && c.g() == c.b()));
        assert_eq!(call(&p, "chats.provider", json!({ "name": "Microsoft Teams", "section": "Teams chats", "icon_svg": SAMPLE_ICON })), json!({}));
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
        // A PNG is a picture: its colours stay, no tint.
        assert!(!i.mask && i.image.pixels[0] == eframe::egui::Color32::from_rgb(91, 95, 199));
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

    /// A plugin that does everything of external chats v2: what it was told.
    static TOLD2: Mutex<Vec<(String, Value)>> = Mutex::new(vec![]);
    #[derive(Default)]
    struct Chat2;
    impl Plugin for Chat2 {
        const NAME: &'static str = "Chat2"; const AUTHOR: &'static str = ""; const VERSION: &'static str = ""; const DESCRIPTION: &'static str = "";
        const EVENTS: &'static str = "chats.opened chats.read chats.send chats.older chats.reply chats.edit chats.delete chats.react chats.typing chats.attachment";
        fn on_event(&mut self, name: &str, payload: &str) -> Option<String> { TOLD2.lock().unwrap().push((name.into(), serde_json::from_str(payload).unwrap())); None }
    }
    const T1: &str = "external:ev-chat2:t1";
    fn told2() -> Vec<(String, Value)> { std::mem::take(&mut *TOLD2.lock().unwrap()) }
    /// Serialises the tests that use Chat2 (its record is shared).
    static CHAT2: Mutex<()> = Mutex::new(());

    /// A plugin of external chats v1 (sends only) that also reads every message: what it saw.
    static PLAIN: Mutex<Vec<String>> = Mutex::new(vec![]);
    #[derive(Default)]
    struct Plain;
    impl Plugin for Plain {
        const NAME: &'static str = "Plain"; const AUTHOR: &'static str = ""; const VERSION: &'static str = ""; const DESCRIPTION: &'static str = "";
        const EVENTS: &'static str = "chats.opened chats.read chats.send chats.older message.received";
        fn on_event(&mut self, name: &str, p: &str) -> Option<String> { PLAIN.lock().unwrap().push(format!("{name} {p}")); None }
    }
    /// Chat2 beside Plain.
    fn three() -> (Plugins, Vec<std::path::PathBuf>) {
        let (mut p, dir) = load_in_process::<Chat2>(6);
        let (mut o, dir2) = load_in_process::<Plain>(6);
        p.list.push(o.list.pop().unwrap());
        drop(o);
        (p, vec![dir, dir2])
    }

    #[test]
    fn what_a_plugin_listens_to_is_what_its_chats_can_do() {
        let _g = CHAT2.lock().unwrap_or_else(|e| e.into_inner());
        // A plugin's methods act on the `Plugins` it was loaded into: the v1 one on its own.
        let (p, dir) = load_in_process::<Plain>(7);
        let (p2, dir2) = load_in_process::<Chat2>(7);
        let dirs = [dir, dir2];
        call_as(&p, "ev-plain", "chats.spaces", json!({ "label": "One", "spaces": [{ "id": "c9" }] }));
        call_as(&p2, "ev-chat2", "chats.spaces", json!({ "label": "Two", "spaces": [{ "id": "t1" }] }));
        call_as(&p, "ev-plain", "chats.messages", json!({ "space": "c9", "messages": [{ "id": "m1", "text": "x", "mine": true, "published_ms": 1 }] }));
        let s9 = "external:ev-plain:c9";
        assert_eq!(p.chat_info(s9).unwrap().can, Can::default());
        assert_eq!(p2.chat_info(T1).unwrap().can, Can { reply: true, edit: true, delete: true, react: true, typing: true, pictures: true });
        // A v1 plugin's chat takes none of it.
        let m = format!("{s9}/m1");
        assert!(!p.chat_edit(&m, "y") && !p.chat_delete(&m) && !p.chat_react(&m, "👍") && !p.chat_reply(&m, "y") && !p.chat_typing(s9, true));
        assert!(p.chat_messages(s9)[0].reactions.is_empty(), "no chip without the plugin");
        drop((p, p2));
        for d in dirs { let _ = std::fs::remove_dir_all(d); }
    }

    /// `system` (chats.messages version 2): a system row with its kind's icon and the text as its one line, nothing to act on;
    /// without text it is left out.
    #[test]
    fn system_messages_are_system_rows() {
        let _g = CHAT2.lock().unwrap_or_else(|e| e.into_inner());
        let (p, dirs) = three();
        let c = |n: &str, a: Value| call_as(&p, "ev-chat2", n, a);
        assert!(super::super::capabilities()["chats.messages"] == 2);
        c("chats.spaces", json!({ "label": "Two", "spaces": [{ "id": "t1" }] }));
        c("chats.messages", json!({ "space": "t1", "messages": [
            { "id": "1", "author": "Microsoft Teams", "text": "Meeting ended\u{7} · 45 min\nx", "html": "<p>no</p>", "system": "call", "mine": true, "published_ms": 1000,
              "reactions": [{ "emoji": "👍", "count": 1 }], "attachments": [{ "id": "a1", "kind": "image" }] },
            { "id": "2", "author": "Microsoft Teams", "text": "Missed call", "system": "missed_call", "published_ms": 2000 },
            { "id": "3", "text": "Anna joined", "system": "something new", "published_ms": 3000 },
            { "id": "4", "text": " ", "system": "call", "published_ms": 4000 },
            { "id": "5", "author": "Anna", "text": "Hi", "system": 1, "published_ms": 5000 }] }));
        let l = p.chat_messages(T1);
        assert_eq!(l.len(), 4, "no row without text");
        assert_eq!(l[0].notice, "Meeting ended · 45 min x");
        assert!(l[0].html.is_empty() && !l[0].mine && l[0].reactions.is_empty() && l[0].images.is_empty());
        let sys = |i: usize| l[i].sys.as_ref().map(|s| (s.kind, s.template, s.args.clone()));
        assert_eq!(sys(0), Some((SysKind::Call, "{{0}}", vec![SysArg::Text("Meeting ended · 45 min x".into())])));
        assert_eq!(sys(1).map(|s| s.0), Some(SysKind::MissedCall));
        assert_eq!(sys(2).map(|s| s.0), Some(SysKind::Other), "an unknown kind is still a system row");
        // Not a kind's name: an ordinary message.
        assert!(l[3].notice.is_empty() && l[3].sys.is_none() && l[3].text == "Hi");
        drop(p);
        for d in dirs { let _ = std::fs::remove_dir_all(d); }
    }

    #[test]
    fn v2_messages_carry_reactions_pictures_replies_and_deletions() {
        let _g = CHAT2.lock().unwrap_or_else(|e| e.into_inner());
        let (p, dirs) = three();
        let c = |n: &str, a: Value| call_as(&p, "ev-chat2", n, a);
        c("chats.spaces", json!({ "label": "Two", "spaces": [{ "id": "t1", "direct": true }] }));
        c("chats.messages", json!({ "space": "t1", "messages": [
            { "id": "1", "author": "Anna", "author_id": "u1", "text": "Hello there\nsecond line", "published_ms": 1000,
              "reactions": [{ "emoji": "👍", "count": 2, "mine": true, "people": ["Anna", "Me"] }, { "emoji": "like", "count": 1 }, { "emoji": "❤️", "count": 0 }, { "emoji": "👍", "count": 9 }],
              "attachments": [{ "id": "a1", "kind": "image", "name": "pic.png", "mime": "image/png", "width": 99999, "height": 20 }, { "id": "f1", "kind": "file", "name": "plan.pdf" }, { "id": "a1", "kind": "image" }] },
            { "id": "2", "author": "Me", "text": "Sure", "mine": true, "published_ms": 2000, "reply_to": "1", "edited_ms": 5 },
            { "id": "3", "author": "Me", "text": "secret", "html": "<p>secret</p>", "mine": true, "published_ms": 3000, "deleted": true, "reactions": [{ "emoji": "👍", "count": 1 }] },
            { "id": "4", "author": "Anna", "author_id": "u1", "text": "ok", "html": "<blockquote><p>Me</p><p>Sure</p></blockquote><p>ok</p>", "published_ms": 4000, "reply_to": "2" }] }));
        let l = p.chat_messages(T1);
        let r = &l[0].reactions;
        assert_eq!(r.iter().map(|r| (r.name.as_str(), r.count, r.mine.is_some(), r.users.len())).collect::<Vec<_>>(), [("👍", 2, true, 2)]);
        assert_eq!(l[0].images.len(), 1);
        let a = &l[0].images[0];
        assert!(a.key == format!("{T1}/1#a1") && a.width == 16_384 && a.mime == "image/png" && crate::cloud::is_external(&a.key));
        // A reply gets the quote of what it answers; one that has its own keeps it.
        assert!(l[1].html.starts_with("<blockquote><p>Anna</p><p>Hello there</p></blockquote><p>Sure</p>") && l[1].edited, "{}", l[1].html);
        assert_eq!(l[3].html, "<blockquote><p>Me</p><p>Sure</p></blockquote><p>ok</p>");
        // Deleted: a line in its place, nothing of it left, no actions.
        assert!(!l[2].text.is_empty() && !l[2].text.contains("secret") &&l[2].html.is_empty() && l[2].reactions.is_empty() && l[2].deleted == super::super::kept::STYLE_PLAIN);
        drop(p);
        for d in dirs { let _ = std::fs::remove_dir_all(d); }
    }

    #[test]
    fn v2_actions_go_to_their_plugin_only_and_come_back() {
        let _g = CHAT2.lock().unwrap_or_else(|e| e.into_inner());
        let (mut p, dirs) = three();
        let c = |p: &Plugins, n: &str, a: Value| call_as(p, "ev-chat2", n, a);
        c(&p, "chats.spaces", json!({ "label": "Two", "spaces": [{ "id": "t1", "title": "Anna", "direct": true }] }));
        c(&p, "chats.messages", json!({ "space": "t1", "messages": [
            { "id": "1", "author": "Anna", "author_id": "u1", "text": "Hi", "published_ms": 1000, "reactions": [{ "emoji": "👍", "count": 1, "mine": true }],
              "attachments": [{ "id": "a1", "kind": "image" }] },
            { "id": "2", "author": "Me", "text": "Mine", "mine": true, "published_ms": 2000 }] }));
        told2();
        let (m1, m2) = (format!("{T1}/1"), format!("{T1}/2"));
        // Reply, edit, delete: each with an id that `chats.sent` answers.
        assert!(p.chat_reply(&m1, "Answer") && p.chat_edit(&m2, "Mine!") && p.chat_delete(&m2));
        let t = told2();
        assert_eq!(t.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["chats.reply", "chats.edit", "chats.delete"]);
        assert_eq!(t[0].1, json!({ "space": "t1", "id": t[0].1["id"], "parent": "1", "text": "Answer" }));
        assert_eq!(t[1].1, json!({ "space": "t1", "id": t[1].1["id"], "message": "2", "text": "Mine!" }));
        assert_eq!(t[2].1, json!({ "space": "t1", "id": t[2].1["id"], "message": "2" }));
        assert!(p.chat_info(T1).unwrap().sending, "the reply is on its way");
        // A failed reply puts its text back; a failed edit only says so.
        assert_eq!(c(&p, "chats.sent", json!({ "id": t[0].1["id"], "error": "offline" })), json!({}));
        assert_eq!(c(&p, "chats.sent", json!({ "id": t[1].1["id"], "error": "refused" })), json!({}));
        assert_eq!(c(&p, "chats.sent", json!({ "id": t[2].1["id"] })), json!({}));
        assert!(c(&p, "chats.sent", json!({ "id": t[2].1["id"] })).get("error").is_some(), "answered once");
        assert_eq!(p.chat_draft(T1), "Answer");
        assert_eq!(p.chat_errors(), [("Two".to_string(), "offline".to_string()), ("Two".to_string(), "refused".to_string())]);
        // Reactions: mine is taken back, a new one added; the chips change at once.
        assert!(p.chat_react(&m1, "👍\u{fe0f}") && p.chat_react(&m1, "🎉"));
        let t = told2();
        assert_eq!((&t[0].1["emoji"], &t[0].1["on"], &t[0].1["message"]), (&json!("👍\u{fe0f}"), &json!(false), &json!("1")));
        assert_eq!((&t[1].1["emoji"], &t[1].1["on"]), (&json!("🎉"), &json!(true)));
        assert_eq!(p.chat_messages(T1)[0].reactions.iter().map(|r| (r.name.as_str(), r.count, r.mine.is_some())).collect::<Vec<_>>(), [("🎉", 1, true)]);
        // Typing both ways.
        assert!(p.chat_typing(T1, true));
        assert_eq!(told2(), [("chats.typing".to_string(), json!({ "space": "t1", "on": true }))]);
        assert_eq!(c(&p, "chats.typing", json!({ "space": "t1", "person": "u1", "name": "Anna" })), json!({}));
        assert!(c(&p, "chats.typing", json!({ "space": "nope", "person": "u1" })).get("error").is_some());
        assert_eq!(p.chat_info(T1).unwrap().typing, ["Anna"]);
        c(&p, "chats.messages", json!({ "space": "t1", "messages": [{ "id": "5", "author": "Anna", "author_id": "u1", "text": "Done", "published_ms": 5000 }] }));
        assert!(p.chat_info(T1).unwrap().typing.is_empty(), "her message ends her typing");
        // Pictures: asked once, taken only when asked for.
        let l = p.chat_messages(T1);
        p.chat_want(&l[0], &l[0].images[0]);
        p.chat_want(&l[0], &l[0].images[0]);
        assert_eq!(told2(), [("chats.attachment".to_string(), json!({ "space": "t1", "message": "1", "attachment": "a1" }))]);
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        assert!(c(&p, "chats.attachment", json!({ "space": "t1", "message": "2", "attachment": "a1", "data": b64(b"x") })).get("error").is_some(), "not asked for");
        assert!(c(&p, "chats.attachment", json!({ "space": "t1", "message": "1", "attachment": "a1", "data": "%%%" })).get("error").is_some());
        assert_eq!(c(&p, "chats.attachment", json!({ "space": "t1", "message": "1", "attachment": "a1", "data": b64(b"png") })), json!({}));
        assert_eq!(p.chat_pictures(), [(format!("{T1}/1#a1"), b"png".to_vec())]);
        assert!(p.chat_pictures().is_empty());
        // Notifications, for the window to show.
        assert!(c(&p, "chats.notify", json!({ "space": "t1", "text": "" })).get("error").is_some());
        assert_eq!(c(&p, "chats.notify", json!({ "space": "t1", "text": "Hello\u{7}", "author": "Anna", "mention": true })), json!({}));
        assert_eq!(p.chat_notes(), [Note { space: T1.into(), label: "Two".into(), title: "Anna".into(), author: "Anna".into(), text: "Hello".into(), direct: true, mention: true }]);
        // Nothing of it reached another plugin or Webex.
        assert!(PLAIN.lock().unwrap().iter().all(|s| !s.contains("t1")));
        { let o = lock(&p.out); assert!(o.sends.is_empty() && o.sends_to.is_empty() && o.dispatches.is_empty()); }
        // Switched off: its notifications go with it.
        c(&p, "chats.notify", json!({ "space": "t1", "text": "later" }));
        let i = p.list.iter().position(|e| e.key == "ev-chat2").unwrap();
        p.set_enabled(i, false);
        assert!(p.chat_notes().is_empty() && p.chat_info(T1).is_none() && !p.chat_react(&m1, "👍"));
        drop(p);
        for d in dirs { let _ = std::fs::remove_dir_all(d); }
    }
    /// `chats.avatar`: pictures of chats and people, under the keys the rows and the message avatars look up; only pictures,
    /// bounded, of listed chats, and gone with the plugin.
    #[test]
    fn chats_avatar_gives_rows_and_people_their_pictures() {
        let _g = CHAT2.lock().unwrap_or_else(|e| e.into_inner());
        let (mut p, dirs) = three();
        let c = |p: &Plugins, n: &str, a: Value| call_as(p, "ev-chat2", n, a);
        assert!(super::super::capabilities()["chats.avatar"] == 1);
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let png = b"\x89PNG\n\x1a\n picture".to_vec();
        // A chat must be listed first.
        assert!(c(&p, "chats.avatar", json!({ "space": "t1", "data": b64(&png) })).get("error").is_some());
        c(&p, "chats.spaces", json!({ "label": "Two", "spaces": [{ "id": "t1", "title": "Anna", "direct": true }] }));
        assert_eq!(c(&p, "chats.avatar", json!({ "space": "t1", "data": b64(&png) })), json!({}));
        assert_eq!(c(&p, "chats.avatar", json!({ "person": "u1", "data": b64(b"\xff\xd8\xff jpeg") })), json!({}));
        // The person's key is the `email` of their messages, which the message avatars look up.
        c(&p, "chats.messages", json!({ "space": "t1", "messages": [{ "id": "1", "author": "Anna", "author_id": "u1", "text": "Hi", "published_ms": 1000 }] }));
        let email = p.chat_messages(T1)[0].email.clone();
        assert_eq!(p.chat_avatars(), [(T1.to_string(), png.clone()), (email, b"\xff\xd8\xff jpeg".to_vec())]);
        assert!(p.chat_avatars().is_empty());
        // Refused: neither or both keys, not base64, not a picture, too large.
        for bad in [json!({ "data": b64(&png) }), json!({ "space": "t1", "person": "u1", "data": b64(&png) }), json!({ "person": "u1", "data": "%%%" }),
            json!({ "person": "u1", "data": b64(b"<svg/>") }), json!({ "person": "u1" }), json!({ "person": "u1", "data": "A".repeat(AVATAR_MAX * 2) })] {
            assert!(c(&p, "chats.avatar", bad.clone()).get("error").is_some(), "{bad:.80}");
        }
        assert!(p.chat_avatars().is_empty());
        // At most AVATARS_MAX different ones per plugin; one given again still counts once.
        for i in 0..AVATARS_MAX { c(&p, "chats.avatar", json!({ "person": format!("p{i}"), "data": b64(&png) })); }
        assert!(c(&p, "chats.avatar", json!({ "person": "one too many", "data": b64(&png) })).get("error").is_some());
        assert_eq!(c(&p, "chats.avatar", json!({ "person": "p0", "data": b64(&png) })), json!({}));
        // Switched off: what was not taken yet goes with it.
        let i = p.list.iter().position(|e| e.key == "ev-chat2").unwrap();
        p.set_enabled(i, false);
        assert!(p.chat_avatars().is_empty());
        drop(p);
        for d in dirs { let _ = std::fs::remove_dir_all(d); }
    }
}
