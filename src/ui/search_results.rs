//! The full search: while it is on, the results replace the space list ("Search messages, files, and more for …" in the
//! search popup, "Search in space" in the conversation header, or a "From:" / "In:" typed in the search field).
//!
//! Tabs People / Spaces / Messages / Files. Messages and files are found in the loaded chats first, then by the search
//! service over the whole history (cloud/search.rs), 20 at a time; the end of the list loads the next 20. With "In:" alone
//! the space's newest messages are listed. A click on a result opens the chat at that message.
//! Webox's own choices (the official client draws this part outside QML): the row layout and the tab bar's place.
use crate::*;
use super::global_search::{self as gs, Full, Gs, Kind, Mod};
use super::space_tabs::{hl_job, when};
use cloud::{SearchQuery, SEARCH_LIMIT};
use std::time::{Duration, Instant};

/// How long the text must stand still before the service is asked (about 1.3 s between the last key and the request in the
/// official client's log).
pub(crate) const DELAY: Duration = Duration::from_millis(1300);
/// A search without its last answer ends after this.
const GIVE_UP: Duration = Duration::from_secs(20);

type Hit = (String, Message);
/// What is searched: the text, the modifiers, only messages with files, only messages sent before this day ("YYYY-MM-DD",
/// "" = any).
pub(crate) type Key = (String, Vec<Mod>, bool, String);

/// The current message search: what is searched, the running request, what the service found so far.
#[derive(Default)]
struct Found { key: Option<Key>, changed: Option<Instant>, rid: String, sent: Option<Instant>, hits: Vec<Hit>, done: bool, batch: usize, end: bool }
static FOUND: std::sync::Mutex<Option<Found>> = std::sync::Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Found) -> R) -> R { f(FOUND.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Found::default)) }

/// `Resp::Found`: a batch of the running search (answers of an older one are dropped).
pub(crate) fn found(rid: &str, hits: Vec<Hit>, done: bool) {
    with(|f| {
        if f.rid != rid { return; }
        f.batch += hits.len();
        for h in hits { if !f.hits.iter().any(|x| x.1.id == h.1.id) { f.hits.push(h); } }
        if done { f.done = true; f.end = f.batch < SEARCH_LIMIT; }
    })
}

fn sort_key(m: &Message) -> (i64, &str, &str) { (m.published_ms, m.date.as_str(), m.time.as_str()) }

/// Whether `m` in `space` matches the text and the modifiers (several of one kind: any of them).
fn matches(space: &str, m: &Message, key: &Key) -> bool {
    let (q, mods, files, before) = key;
    let any = |k: Kind, f: &dyn Fn(&Mod) -> bool| { let mut l = mods.iter().filter(|x| x.kind == k).peekable(); l.peek().is_none() || l.any(f) };
    m.notice.is_empty() && m.deleted == 0 && (!*files || !m.files.is_empty() || !m.images.is_empty())
        && any(Kind::In, &|x| x.id == space)
        && any(Kind::From, &|x| (!x.email.is_empty() && x.email.eq_ignore_ascii_case(&m.email)) || x.label == m.author)
        && (before.is_empty() || (!m.date.is_empty() && m.date.as_str() < before.as_str()))
        && (q.is_empty() || gs::hit(&[&m.text], q))
}

impl App {
    fn local_hits(&self, key: &Key) -> Vec<Hit> {
        let mut v: Vec<Hit> = self.spaces.iter().flat_map(|s| self.messages.get(&s.id).into_iter().flatten()
            .filter(|m| matches(&s.id, m, key)).map(|m| (s.id.clone(), m.clone()))).collect();
        v.sort_by(|a, b| sort_key(&b.1).cmp(&sort_key(&a.1)));
        v.truncate(SEARCH_LIMIT);
        v
    }

    /// Runs the message search for `key` (starts it when due) and returns what is known, newest first, and whether more may come.
    pub(crate) fn message_search(&mut self, ctx: &egui::Context, key: &Key) -> (Vec<Hit>, bool) {
        let local = self.local_hits(key);
        let online = self.client.is_some();
        // An empty text with "In:" lists the space's newest messages: enough of them loaded = nothing to ask for.
        let ask = online && (!key.0.is_empty() || local.len() < SEARCH_LIMIT);
        let send = with(|f| {
            if f.key.as_ref() != Some(key) { *f = Found { key: Some(key.clone()), changed: Some(Instant::now()), done: !ask, end: !ask, ..Default::default() }; }
            if f.done { return None; }
            let now = Instant::now();
            if f.sent.is_some_and(|t| now - t > GIVE_UP) { f.done = true; f.end = true; return None; }
            if !f.rid.is_empty() { ctx.request_repaint_after(GIVE_UP); return None; }
            let left = DELAY.saturating_sub(f.changed.map_or(DELAY, |t| now - t));
            if !left.is_zero() { ctx.request_repaint_after(left); return None; }
            f.rid = crate::jose::uuid(); f.sent = Some(now);
            Some((f.rid.clone(), String::new()))
        });
        if let Some((rid, before)) = send { self.send_search(key, rid, before); }
        let (mut hits, done) = with(|f| (f.hits.clone(), f.done));
        for h in local { if !hits.iter().any(|x| x.1.id == h.1.id) { hits.push(h); } }
        hits.sort_by(|a, b| sort_key(&b.1).cmp(&sort_key(&a.1)));
        (hits, !done)
    }

    fn send_search(&self, key: &Key, rid: String, before: String) {
        let ids = |k: Kind| key.1.iter().filter(|m| m.kind == k).map(|m| m.id.clone()).collect::<Vec<_>>();
        let Some(c) = &self.client else { return };
        c.req(Req::SearchMessages(SearchQuery { rid, text: key.0.clone(), spaces: ids(Kind::In), from: ids(Kind::From), files: key.2, before: earlier(&key.3, before) }));
    }

    /// Whether the search for `key` has asked for everything there is (no next page).
    pub(crate) fn search_at_end(&self, key: &Key) -> bool { with(|f| f.key.as_ref() == Some(key) && f.done && f.end) }

    /// The end of the list is in view: the next 20, older than the oldest found.
    pub(crate) fn search_more(&self, key: &Key) {
        let next = with(|f| {
            if !f.done || f.end || f.key.as_ref() != Some(key) { return None; }
            let oldest = f.hits.iter().map(|h| h.1.published_ms).filter(|t| *t > 0).min()?;
            f.rid = crate::jose::uuid(); f.sent = Some(Instant::now()); f.done = false; f.batch = 0;
            Some((f.rid.clone(), cloud::meetcall::iso_utc(oldest)))
        });
        if let Some((rid, before)) = next { self.send_search(key, rid, before); }
    }

    /// Opens `space` at `msg`; a message older than what is loaded is loaded first (`search_goto_tick`).
    pub(crate) fn open_hit(&mut self, ctx: &egui::Context, space: &str, m: &Message) {
        self.team_sel = None;
        if self.messages.get(space).is_some_and(|l| l.iter().any(|x| x.id == m.id)) { self.goto_message(ctx, space, &m.id); return; }
        self.open_space(space.to_string());
        ctx.data_mut(|d| d.insert_temp(goto_id(), (space.to_string(), m.id.clone(), m.published_ms, 0u32)));
    }

    /// Loads older pages of the opened chat until the message asked for is there, then goes to it.
    pub(crate) fn search_goto_tick(&mut self, ctx: &egui::Context, now: f64) {
        let Some((space, msg, at, steps)) = ctx.data(|d| d.get_temp::<(String, String, i64, u32)>(goto_id())) else { return };
        let drop = || ctx.data_mut(|d| d.remove::<(String, String, i64, u32)>(goto_id()));
        if self.selected.as_deref() != Some(space.as_str()) { return drop(); }
        let Some(list) = self.messages.get(&space) else { return };
        if list.iter().any(|m| m.id == msg) { drop(); return self.goto_message(ctx, &space, &msg); }
        let h = self.history_state(&space);
        if h.loading { return; }
        let past = at > 0 && list.first().is_some_and(|m| m.published_ms > 0 && m.published_ms < at);
        if past || h.reached_start || steps >= 100 || self.client.is_none() {
            drop();
            return self.toast(crate::trq!("This message isn't available."), now);
        }
        self.load_older_messages(&space);
        ctx.data_mut(|d| d.insert_temp(goto_id(), (space, msg, at, steps + 1)));
    }

    /// "Search in space": the search field with "In: <space>", the space's newest messages in the list column. A layout without
    /// the list column keeps the search bar in the conversation.
    pub(crate) fn find_in_space(&mut self, ctx: &egui::Context, id: &str) {
        self.conv_tab = ConvTab::Messages;
        // Discord's search (`search: side`): the cursor goes into the chat header's box.
        if self.chat_search_side() { return super::chat_search::focus(ctx); }
        if self.layout.rect(crate::ui::layout::Component::SpaceList).is_none() { return super::space_tabs::find_toggle(ctx, id); }
        let Some(title) = self.spaces.iter().find(|s| s.id == id).map(|s| s.title.clone()) else { return };
        gs::open_in(ctx, Mod { kind: Kind::In, id: id.to_string(), label: title, email: String::new() });
    }

    /// The results in the list column; false = the full search is off (the caller draws the space list).
    pub(crate) fn search_results(&mut self, ui: &mut egui::Ui, t: &Th) -> bool {
        let ctx = ui.ctx().clone();
        let mut g = gs::get(&ctx);
        // A layout with Discord's search never replaces the list (its results have their own panel).
        if self.chat_search_side() { return false; }
        let Some(mut tab) = g.full else { return false };
        let start = g.clone();
        let q = g.q.trim().to_string();
        // Choosing the value of "From:" / "In:".
        if let Some((kind, _)) = g.picking.clone() { self.modifier_list(ui, t, &mut g, kind, &q); if g != start { gs::set(&ctx, g); } return true; }
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (f, name) in [(Full::People, "People"), (Full::Spaces, "Spaces"), (Full::Messages, "Messages"), (Full::Files, "Files")] {
                // The modifiers apply to messages and files.
                if !g.mods.is_empty() && matches!(f, Full::People | Full::Spaces) { continue; }
                if text_tab(ui, tr(name), tab == f, t, t.tab_on).clicked() { tab = f; g.sel = None; }
            }
        });
        ui.add_space(8.0);
        if !g.mods.is_empty() && matches!(tab, Full::People | Full::Spaces) { tab = Full::Messages; }
        g.full = Some(tab);
        let focused = ctx.memory(|m| m.has_focus(gs::input_id()));
        match tab {
            Full::People | Full::Spaces => {
                let people = if tab == Full::People { self.gs_people(&ctx, &mut g, &q, true) } else { vec![] };
                let spaces = if tab == Full::Spaces { self.gs_spaces(&q) } else { vec![] };
                let n = people.len() + spaces.len();
                let (enter, moved) = gs::list_keys(&ctx, focused, &mut g.sel, n);
                if n == 0 {
                    let wait = tab == Full::People && self.gs_waiting(&ctx, &g, &q);
                    note(ui, &mut self.icons, t, wait, if tab == Full::People { "We can't find anyone who matches your search." } else { "We can't find any spaces in your list that match your search." });
                }
                let mut pick = enter.then_some(g.sel).flatten();
                crate::ui::widgets::vscroll().id_salt("search-rows").auto_shrink([false; 2]).show(ui, |ui| {
                    for i in 0..n {
                        let r = row(ui, i, 50.0, g.sel == Some(i), moved, t, &mut pick);
                        if tab == Full::People { self.gs_person_row(ui, t, r, &people[i], &q, 0.0); } else { self.gs_space_row(ui, t, r, &spaces[i], &q); }
                    }
                });
                if let Some(i) = pick {
                    if tab == Full::People { if let Some(p) = people.get(i) { if !self.nav_open_chat(p) { Self::contact_card_open(&ctx, p); } } }
                    else if let Some(s) = spaces.get(i) { self.open_space(s.id.clone()); }
                }
            }
            Full::Messages | Full::Files => {
                let key: Key = (q.clone(), g.mods.clone(), tab == Full::Files, String::new());
                let (hits, more) = self.message_search(&ctx, &key);
                let (enter, moved) = gs::list_keys(&ctx, focused, &mut g.sel, hits.len());
                if hits.is_empty() { note(ui, &mut self.icons, t, more, if tab == Full::Files { "We can't find any messages with files that match your search." } else { "We can't find any messages that match your search." }); }
                let mut pick = enter.then_some(g.sel).flatten();
                let mut at_end = false;
                crate::ui::widgets::vscroll().id_salt("search-rows").auto_shrink([false; 2]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (i, (space, m)) in hits.iter().enumerate() {
                        let r = row(ui, i, 70.0, g.sel == Some(i), moved, t, &mut pick);
                        if !ui.is_rect_visible(r) { continue; }
                        at_end |= i + 1 == hits.len();
                        self.message_hit(ui, t, r, space, m, &q);
                    }
                    if more && !hits.is_empty() { wait_line(ui, t); }
                });
                if at_end && !more { self.search_more(&key); }
                if let Some((space, m)) = pick.and_then(|i| hits.get(i)) { self.open_hit(&ctx, space, m); }
            }
        }
        if g != start { gs::set(&ctx, g); ctx.request_repaint(); }
        true
    }

    /// Avatar, author, time, space and the message's line around the match.
    fn message_hit(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, space: &str, m: &Message, q: &str) {
        let ctx = ui.ctx().clone();
        let ph = self.photo_for(&ctx, "", &m.email);
        let mut av = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min + Vec2::new(8.0, 9.0), Vec2::splat(32.0))));
        avatar_photo(&mut av, &mut self.icons, t, &m.author, 32.0, false, None, None, ph);
        let (tx, right) = (r.left() + 50.0, r.right() - 12.0);
        let tm = ui.painter().text(pos2(right, r.top() + 16.0), egui::Align2::RIGHT_CENTER, when(m), F::Small.font(), t.text2);
        super::chrome::fit_text(ui.painter(), tx, r.top() + 16.0, &m.author, F::Body.semibold(), t.text1, tm.left() - 8.0 - tx);
        let title = self.spaces.iter().find(|s| s.id == space).map(|s| s.title.clone()).unwrap_or_default();
        super::chrome::fit_text(ui.painter(), tx, r.top() + 35.0, &title, F::Small.font(), t.text2, right - tx);
        let gal = ui.painter().layout_job(hl_job(&snippet(&m.text, q), q, 14.0, t.text2, t.text1, 1, right - tx));
        ui.painter().galley(pos2(tx, r.top() + 45.0), gal, t.text2);
    }

    /// People ("From:") or spaces ("In:") to choose from.
    fn modifier_list(&mut self, ui: &mut egui::Ui, t: &Th, g: &mut Gs, kind: Kind, q: &str) {
        let ctx = ui.ctx().clone();
        let people = if kind == Kind::From { self.gs_people(&ctx, g, q, true) } else { vec![] };
        let spaces: Vec<Space> = if kind == Kind::In { self.spaces.iter().filter(|s| !s.hidden && (q.is_empty() || gs::hit(&[&s.title], q))).cloned().collect() } else { vec![] };
        let n = people.len() + spaces.len();
        let focused = ctx.memory(|m| m.has_focus(gs::input_id()));
        let (enter, moved) = gs::list_keys(&ctx, focused, &mut g.sel, n);
        let mut pick = enter.then_some(g.sel).flatten();
        let head = if kind == Kind::From { "Search messages from someone:" } else { "Search for messages in spaces:" };
        ui.allocate_ui(Vec2::new(ui.available_width(), 28.0), |ui| ui.label(RichText::new(crate::trq!(head)).font(F::Secondary.font()).color(t.text2)));
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let wait = kind == Kind::From && self.gs_waiting(&ctx, g, q);
        if n == 0 { note(ui, &mut self.icons, t, wait, if kind == Kind::From { "We can't find anyone who matches your search." } else { "We can't find any spaces in your list that match your search." }); }
        crate::ui::widgets::vscroll().id_salt("search-mod").auto_shrink([false; 2]).show(ui, |ui| {
            for i in 0..n {
                let r = row(ui, i, 50.0, g.sel == Some(i), moved, t, &mut pick);
                if !ui.is_rect_visible(r) { continue; }
                if kind == Kind::From { self.gs_person_row(ui, t, r, &people[i], q, 0.0); } else { self.gs_space_row(ui, t, r, &spaces[i], q); }
            }
        });
        if let Some(i) = pick {
            let m = match kind {
                Kind::From => people.get(i).map(|p| Mod { kind, id: if p.id.is_empty() { p.email.clone() } else { p.id.clone() }, label: p.name.clone(), email: p.email.clone() }),
                Kind::In => spaces.get(i).map(|s| Mod { kind, id: s.id.clone(), label: s.title.clone(), email: String::new() }),
            };
            if let (Some(m), Some((_, kept))) = (m, g.picking.take()) { g.q = kept; if !g.mods.contains(&m) { g.mods.push(m); } }
            g.sel = None; g.focus = true;
        }
    }
}

fn goto_id() -> egui::Id { egui::Id::new("search-goto") }

/// The service's `endDate`: the page's limit (an ISO time, "" = none) or the start of the day of a "before:" filter
/// ("YYYY-MM-DD", "" = none), whichever is earlier.
fn earlier(day: &str, page: String) -> String {
    if day.is_empty() { return page; }
    let d = format!("{day}T00:00:00.000Z");
    if page.is_empty() || d < page { d } else { page }
}

/// One selectable row; a click goes to `pick`.
fn row(ui: &mut egui::Ui, i: usize, h: f32, on: bool, moved: bool, t: &Th, pick: &mut Option<usize>) -> Rect {
    let (full, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    let r = Rect::from_min_max(full.min, full.max - Vec2::new(4.0, 2.0));
    let resp = ui.interact(r, ui.id().with(("search-row", i)), Sense::click());
    if on || resp.hovered() { ui.painter().rect_filled(r, r.height().min(50.0) / 2.0, if on { t.selected } else { t.hover }); }
    if on && moved { ui.scroll_to_rect(r, None); }
    if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    if resp.clicked() { *pick = Some(i); }
    r
}

/// The empty list: "Searching..." or the no-result picture and text.
fn note(ui: &mut egui::Ui, ic: &mut icons::Icons, t: &Th, waiting: bool, text: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 176.0), Sense::hover());
    gs::paint_note(ui, ic, r, (!waiting).then_some(text), t.text2);
}

fn wait_line(ui: &mut egui::Ui, t: &Th) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, crate::tr!("GlobalSearchController", "Searching..."), F::Secondary.font(), t.text2);
}

/// The line of a message that has the match (its first line otherwise), cut so the match is near its start.
fn snippet(text: &str, q: &str) -> String {
    let lq = q.to_lowercase();
    let line = text.lines().find(|l| !lq.is_empty() && l.to_lowercase().contains(&lq)).or_else(|| text.lines().find(|l| !l.trim().is_empty())).unwrap_or("");
    let low = line.to_lowercase();
    match low.find(&lq).filter(|_| !lq.is_empty() && low.len() == line.len()) {
        Some(at) if at > 40 => {
            let from = (at - 30..at).find(|i| line.is_char_boundary(*i)).unwrap_or(0);
            format!("…{}", &line[from..])
        }
        _ => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(id: &str, text: &str, email: &str, ms: i64) -> Message { Message { id: id.into(), text: text.into(), author: email.into(), email: email.into(), published_ms: ms, ..Default::default() } }
    fn m(kind: Kind, id: &str) -> Mod { Mod { kind, id: id.into(), label: id.into(), email: id.into() } }

    #[test]
    fn modifiers_and_words_narrow_the_messages() {
        let a = msg("1", "the quarterly budget", "ann@example.com", 1);
        let key = |q: &str, mods: Vec<Mod>| (q.to_string(), mods, false, String::new());
        assert!(matches("s1", &a, &key("bud", vec![])));
        assert!(matches("s1", &a, &key("budget quart", vec![])), "every word, in any order");
        assert!(!matches("s1", &a, &key("get", vec![])), "words match from their start");
        assert!(matches("s1", &a, &key("", vec![m(Kind::In, "s1")])));
        assert!(!matches("s1", &a, &key("", vec![m(Kind::In, "s2")])));
        assert!(matches("s1", &a, &key("", vec![m(Kind::In, "s2"), m(Kind::In, "s1")])), "any of several spaces");
        assert!(!matches("s1", &a, &key("bud", vec![m(Kind::In, "s1"), m(Kind::From, "bob@example.com")])));
        assert!(!matches("s1", &a, &(String::new(), vec![], true, String::new())), "no file");
        assert!(matches("s1", &Message { files: vec![Default::default()], ..a.clone() }, &(String::new(), vec![], true, String::new())));
    }

    #[test]
    fn answers_of_the_running_search_are_kept_once() {
        with(|f| *f = Found { rid: "r".into(), ..Default::default() });
        found("old", vec![("s".into(), msg("0", "x", "a", 1))], true);
        found("r", vec![("s".into(), msg("1", "x", "a", 1)), ("s".into(), msg("1", "x", "a", 1))], false);
        assert_eq!(with(|f| (f.hits.len(), f.done)), (1, false));
        found("r", vec![], true);
        assert_eq!(with(|f| (f.hits.len(), f.done, f.end)), (1, true, true));
    }

    #[test]
    fn a_before_filter_limits_the_day() {
        let a = Message { date: "2026-03-02".into(), ..msg("1", "budget", "ann@example.com", 1) };
        let key = |d: &str| ("bud".to_string(), vec![], false, d.to_string());
        assert!(matches("s1", &a, &key("")));
        assert!(matches("s1", &a, &key("2026-03-03")));
        assert!(!matches("s1", &a, &key("2026-03-02")), "the day itself is not before it");
        assert!(!matches("s1", &Message { date: String::new(), ..a.clone() }, &key("2026-03-03")), "an undated message is left out");
        assert_eq!(earlier("", "2026-01-01T10:00:00.000Z".into()), "2026-01-01T10:00:00.000Z");
        assert_eq!(earlier("2026-03-03", String::new()), "2026-03-03T00:00:00.000Z");
        assert_eq!(earlier("2026-03-03", "2026-01-01T10:00:00.000Z".into()), "2026-01-01T10:00:00.000Z", "a later page stays older");
        assert_eq!(earlier("2026-01-01", "2026-03-03T10:00:00.000Z".into()), "2026-01-01T00:00:00.000Z");
    }

    #[test]
    fn the_snippet_shows_the_match() {
        assert_eq!(snippet("first\nsecond budget", "budget"), "second budget");
        assert_eq!(snippet("\nonly", ""), "only");
        let s = snippet(&format!("{} budget", "word ".repeat(20)), "budget");
        assert!(s.starts_with('…') && s.ends_with("budget"));
    }
}
