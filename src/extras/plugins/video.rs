//! Video links played through a plugin (`video.play`, `video.source`, `video.action`; docs/plugins.md "Video links"). The person
//! pressed play on a video link: the first plugin that takes it answers with https addresses, which Webox fetches itself and
//! plays in its own player (ui/messages/video/hosted.rs). Nothing is asked before that press, and the plugin gets the link only.
//!
//! What a plugin gives is untrusted: addresses must be https to a public host name (checked again for every redirect and
//! connection when they are fetched), lists and texts are capped.
use super::{lock, Ctx, Plugins};
use crate::ui::unfurl::https_address;
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex};

/// Qualities, buttons, and lengths of what a plugin gives.
const QUALITIES_MAX: usize = 24;
const BUTTONS_MAX: usize = 4;
const ADDRESS_MAX: usize = 4096;
const LABEL_MAX: usize = 24;
const TEXT_MAX: usize = 60;
const ERROR_MAX: usize = 200;

/// One way to play the video: the picture (with sound in it, or the sound apart). `bytes`: the picture's size if the plugin knows
/// it (0 = not), for the percentage when the server names none.
#[derive(Clone, Debug, PartialEq)]
pub struct Quality { pub label: String, pub video: String, pub audio: Option<String>, pub bytes: u64 }
/// A plugin's button in the player's bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Button { pub id: String, pub label: String, pub icon: String }
#[derive(Clone, Debug, PartialEq)]
pub struct Source { pub qualities: Vec<Quality>, pub selected: usize, pub buttons: Vec<Button> }

/// The link a plugin took and has not answered yet, or its answer.
struct Asked { id: String, plugin: String, answer: Option<Result<Source, String>> }
#[derive(Default)]
pub struct Videos { asked: Option<Asked>, seq: u64 }
pub type Shared = Arc<Mutex<Videos>>;

fn error(e: &str) -> Value { json!({ "error": e }) }
/// One line of plain text: no control or text-direction characters, at most `max` characters.
pub(super) fn line(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).unwrap_or("").chars().map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')).take(max).collect::<String>().trim().to_string()
}

fn address(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?;
    (s.len() <= ADDRESS_MAX).then(|| https_address(s)).flatten().map(|u| u.to_string())
}

fn source(a: &Value) -> Result<Source, &'static str> {
    let list = a.get("qualities").and_then(Value::as_array).ok_or("qualities: a list")?;
    let mut qualities = vec![];
    for q in list.iter().take(QUALITIES_MAX) {
        let video = address(q.get("video")).ok_or("video: an https address of a public host")?;
        let audio = match q.get("audio") { None | Some(Value::Null) => None, x => Some(address(x).ok_or("audio: an https address of a public host")?) };
        let label = line(q.get("label"), LABEL_MAX);
        qualities.push(Quality { label: if label.is_empty() { format!("{}", qualities.len() + 1) } else { label }, video, audio, bytes: q.get("bytes").and_then(Value::as_u64).unwrap_or(0) });
    }
    if qualities.is_empty() { return Err("no qualities"); }
    let selected = a.get("selected").and_then(Value::as_u64).map_or(0, |n| (n as usize).min(qualities.len() - 1));
    let buttons = a.get("buttons").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default().iter().take(BUTTONS_MAX).filter_map(|b| {
        let (id, label) = (line(b.get("id"), TEXT_MAX), line(b.get("label"), TEXT_MAX));
        (!id.is_empty() && !label.is_empty()).then(|| Button { id, label, icon: line(b.get("icon"), TEXT_MAX) })
    }).collect();
    Ok(Source { qualities, selected, buttons })
}

/// `video.source {"id", "qualities": [{"label", "video", "audio"?, "bytes"?}], "selected"?, "buttons"?: [{"id", "label", "icon"?}]}` or
/// `{"id", "error"}`: the answer to a taken `video.play`. A late answer (or one nobody asked for) is refused.
pub(super) fn video_source(c: &Ctx, a: &Value) -> Value {
    let id = a.get("id").and_then(Value::as_str).unwrap_or("");
    let answer = match a.get("error") {
        Some(e) if !e.is_null() => Err(line(Some(e), ERROR_MAX)),
        _ => match source(a) {
            Ok(mut s) => { for b in &mut s.buttons { b.label = super::i18n::tr(&c.strings, &b.label); } Ok(s) }
            // The link still ends somewhere: the window plays it without the plugin.
            Err(e) => Err(e.to_string()),
        },
    };
    let refused = answer.as_ref().err().filter(|_| a.get("error").is_none()).cloned();
    {
        let mut v = lock(&c.videos);
        let Some(q) = v.asked.as_mut().filter(|q| q.id == id && q.plugin == c.plugin && q.answer.is_none()) else { return error("nobody waits for this id") };
        q.answer = Some(answer);
    }
    crate::ui::wake();
    match refused { Some(e) => error(&e), None => Value::Object(Map::new()) }
}

impl Plugins {
    /// `video.play`: the person pressed play on the video link `url`. The first plugin that answers `{"take": true}` gets to
    /// answer with `video.source`: (its key, the id to poll). None: no plugin wants it.
    pub fn video_play(&self, url: &str, title: &str, start: u32) -> Option<(String, String)> {
        for e in self.list.iter().filter(|e| e.enabled) {
            let Some(l) = e.loaded.as_ref().filter(|l| l.events.iter().any(|x| x == "video.play")) else { continue };
            let id = {
                let mut v = lock(&self.videos);
                v.seq += 1;
                let id = format!("v{}", v.seq);
                // Before the event: the plugin may answer from a thread of its own at once.
                v.asked = Some(Asked { id: id.clone(), plugin: e.key.clone(), answer: None });
                id
            };
            let r = l.event("video.play", &json!({ "id": id, "url": url, "title": title, "start": start }).to_string());
            if r.and_then(|r| serde_json::from_str::<Value>(&r).ok()).is_some_and(|r| r.get("take").and_then(Value::as_bool) == Some(true)) { return Some((e.key.clone(), id)); }
            self.video_forget(&id);
        }
        None
    }
    /// The answer to `id`, once (None: still waiting). A plugin that is switched off meanwhile never answers.
    pub fn video_answer(&self, id: &str) -> Option<Result<Source, String>> {
        let mut v = lock(&self.videos);
        let q = v.asked.as_mut().filter(|q| q.id == id)?;
        let r = q.answer.take()?;
        v.asked = None;
        Some(r)
    }
    /// Nobody waits for `id` any more (closed, timed out): an answer is refused from now on.
    pub fn video_forget(&self, id: &str) {
        let mut v = lock(&self.videos);
        if v.asked.as_ref().is_some_and(|q| q.id == id) { v.asked = None; }
    }
    /// `video.action`: the plugin's button `button` was pressed in the player of `url`. Sent to that plugin only.
    pub fn video_action(&self, plugin: &str, url: &str, title: &str, button: &str) {
        if let Some(l) = self.loaded_key(plugin) { l.event("video.action", &json!({ "url": url, "title": title, "button": button }).to_string()); }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::load_in_process;
    use super::*;
    use collabhost_plugin_api::Plugin;

    static TOLD: Mutex<Vec<(String, Value)>> = Mutex::new(vec![]);
    #[derive(Default)]
    struct Tube;
    impl Plugin for Tube {
        const NAME: &'static str = "Tube"; const AUTHOR: &'static str = ""; const VERSION: &'static str = ""; const DESCRIPTION: &'static str = "";
        const EVENTS: &'static str = "video.play video.action";
        fn on_event(&mut self, name: &str, p: &str) -> Option<String> {
            let p: Value = serde_json::from_str(p).unwrap();
            let take = p["url"].as_str().unwrap().contains("watch");
            TOLD.lock().unwrap().push((name.into(), p));
            Some(json!({ "take": take }).to_string())
        }
    }
    fn call(p: &Plugins, a: Value) -> Value {
        let l = p.list.last().unwrap().loaded.as_ref().unwrap();
        video_source(unsafe { &*(l.host.ctx as *const Ctx) }, &a)
    }

    #[test]
    fn a_plugin_takes_a_link_and_answers_once() {
        let (mut p, dir) = load_in_process::<Tube>(6);
        TOLD.lock().unwrap().clear();
        assert_eq!(p.video_play("https://www.youtube.com/shorts/x", "T", 0), None, "not taken");
        let (key, id) = p.video_play("https://www.youtube.com/watch?v=x", "T", 5).unwrap();
        assert!(p.video_answer(&id).is_none());
        let ok = |id: &str| json!({ "id": id, "qualities": [{ "label": "720p", "video": "https://media.example.com/v", "audio": "https://media.example.com/a" }], "selected": 9, "buttons": [{ "id": "dl", "label": "Download", "icon": "download-regular" }, { "id": "" }] });
        assert!(call(&p, ok("v999")).get("error").is_some(), "not asked for");
        assert_eq!(call(&p, ok(&id)), json!({}));
        assert!(call(&p, ok(&id)).get("error").is_some(), "once");
        let s = p.video_answer(&id).unwrap().unwrap();
        assert_eq!((s.qualities[0].label.as_str(), s.selected, s.buttons.len()), ("720p", 0, 1));
        assert!(p.video_answer(&id).is_none());
        // Late: closed before the answer came.
        let (_, id) = p.video_play("https://www.youtube.com/watch?v=x", "T", 0).unwrap();
        p.video_forget(&id);
        assert!(call(&p, ok(&id)).get("error").is_some());
        // Its own error text, one bounded line.
        let (_, id) = p.video_play("https://www.youtube.com/watch?v=x", "T", 0).unwrap();
        assert_eq!(call(&p, json!({ "id": id, "error": format!("no\n\u{202e}{}", "x".repeat(900)) })), json!({}));
        let e = p.video_answer(&id).unwrap().unwrap_err();
        assert!(e.starts_with("no x") && e.chars().count() <= ERROR_MAX);
        p.video_action(&key, "https://www.youtube.com/watch?v=x", "T", "dl");
        p.video_action("other", "u", "T", "dl");
        let told = TOLD.lock().unwrap().clone();
        assert_eq!(told.iter().filter(|t| t.0 == "video.action").map(|t| t.1["button"].clone()).collect::<Vec<_>>(), [json!("dl")]);
        assert_eq!(told[1].1, json!({ "id": told[1].1["id"], "url": "https://www.youtube.com/watch?v=x", "title": "T", "start": 5 }));
        // Switched off: no plugin, the caller plays it without one.
        let i = p.list.len() - 1;
        p.set_enabled(i, false);
        assert_eq!(p.video_play("https://www.youtube.com/watch?v=x", "T", 0), None);
        drop(p);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn addresses_are_checked_and_lists_capped() {
        let one = |v: &str| source(&json!({ "qualities": [{ "label": "x", "video": v }] }));
        assert!(one("https://media.example.com/a?b=c").is_ok());
        for bad in ["http://media.example.com/a", "https://127.0.0.1/a", "https://localhost/a", "https://nas.local/a", "https://u:p@media.example.com/", "file:///c:/x", "https://[::1]/", "", "https://intranet/x"] {
            assert!(one(bad).is_err(), "{bad}");
        }
        assert!(one(&format!("https://media.example.com/{}", "x".repeat(ADDRESS_MAX))).is_err());
        assert!(source(&json!({ "qualities": [{ "video": "https://media.example.com/a", "audio": "https://10.0.0.1/a" }] })).is_err());
        assert!(source(&json!({ "qualities": [] })).is_err() && source(&json!({})).is_err());
        let many: Vec<Value> = (0..99).map(|_| json!({ "label": "q".repeat(99), "video": "https://media.example.com/a" })).collect();
        let s = source(&json!({ "qualities": many, "buttons": (0..9).map(|i| json!({ "id": i.to_string(), "label": "L" })).collect::<Vec<_>>() })).unwrap();
        assert_eq!((s.qualities.len(), s.qualities[0].label.len(), s.buttons.len()), (QUALITIES_MAX, LABEL_MAX, BUTTONS_MAX));
    }
}
