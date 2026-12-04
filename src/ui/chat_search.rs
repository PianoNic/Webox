//! Discord's message search, for layouts with the `conversation` variant `search: side` (WebCord and the Discord theme): a
//! search box at the right end of the chat header, a popover of filters and recent searches under it while it is in use, and
//! the results in a panel at the right of the conversation. The search itself is the full search's (ui/search_results.rs: the
//! loaded chats first, then the Webex search service over the whole history, 20 at a time).
//!
//! - The box: 240 pt, 276 pt while in use, "Search <chat name>", the magnifier at its right, a clear button once something is
//!   typed. Ctrl+F and "Search in space" put the cursor in it.
//! - Filters are the ones the service can apply: `from:` a person, `in:` a space, `has: file`, `before:` a day (no mentions,
//!   links, pictures or later-than, which it cannot search). Typing a filter word lists its values; a chosen one is a chip in
//!   the box, Backspace in an empty box removes the last. Without `in:` the open chat is searched, as Discord searches the
//!   open DM or server.
//! - Enter opens the panel (420 pt, in place of the profile panel; the messages narrow beside it): the number of results,
//!   then the results grouped by chat, each a card like a message row with the match marked and "Jump" on hover; a click
//!   opens the message in its chat. Esc or the clear button closes it; the space list is never replaced.
//!
//! Webox's own choices: "Load more" instead of page numbers (the service answers 20 at a time, from newer to older) and no
//! sort choice (the service has one order).
use crate::*;
use crate::ui::layout::Component;
use crate::ui::theme::values::C;
use super::global_search::{self as gs, Kind, Mod};
use super::search_results::Key as SearchKey;
use serde_json::Value;

/// The box's width, and while it is in use.
pub(crate) const BOX_W: f32 = 240.0;
pub(crate) const BOX_W_FOCUSED: f32 = 276.0;
pub(crate) const BOX_H: f32 = 28.0;
/// Between the box and the header's right edge, and between the header's own content and the box.
const BOX_PAD: f32 = 8.0;
/// The results panel's width.
pub(crate) const PANEL_W: f32 = 420.0;
/// The messages keep at least this much beside the panel; a narrower conversation does not show it.
const MIN_REST: f32 = 360.0;
const POP_W: f32 = 320.0;
const RECENT_MAX: usize = 5;
/// Settings key of the recent searches (newest first).
const RECENT: &str = "chat_search_recent";

/// A chosen filter.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Filter { Mod(Mod), File, Before(String) }
impl Filter {
    /// How its chip reads.
    fn text(&self) -> String {
        match self {
            Filter::Mod(m) => format!("{} {}", if m.kind == Kind::From { "from:" } else { "in:" }, m.label),
            Filter::File => "has: file".into(),
            Filter::Before(d) => format!("before: {d}"),
        }
    }
    fn to_json(&self) -> Value {
        match self {
            Filter::Mod(m) => {
                let k = if m.kind == Kind::From { "from" } else { "in" };
                serde_json::json!({ (k): { "id": m.id, "label": m.label, "email": m.email } })
            }
            Filter::File => serde_json::json!({ "has": "file" }),
            Filter::Before(d) => serde_json::json!({ "before": d }),
        }
    }
    fn from_json(v: &Value) -> Option<Filter> {
        let m = |kind: Kind, x: &Value| Some(Filter::Mod(Mod { kind, id: x["id"].as_str()?.into(), label: x["label"].as_str()?.into(), email: x["email"].as_str().unwrap_or_default().into() }));
        if let Some(x) = v.get("from") { return m(Kind::From, x); }
        if let Some(x) = v.get("in") { return m(Kind::In, x); }
        if v["has"] == "file" { return Some(Filter::File); }
        valid_day(v["before"].as_str()?).map(Filter::Before)
    }
}

/// A filter word.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pre { From, In, Has, Before }
impl Pre {
    const ALL: [Pre; 4] = [Pre::From, Pre::In, Pre::Has, Pre::Before];
    fn word(self) -> &'static str { match self { Pre::From => "from:", Pre::In => "in:", Pre::Has => "has:", Pre::Before => "before:" } }
    /// What its option row says after the word.
    fn what(self) -> &'static str { match self { Pre::From => "user", Pre::In => "space", Pre::Has => "file", Pre::Before => "specific date" } }
    /// The heading over its values.
    fn head(self) -> &'static str { match self { Pre::From => "From user", Pre::In => "In space", Pre::Has => "Has", Pre::Before => "Before date" } }
}

/// A submitted search: the panel shows its results.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Run {
    pub text: String, pub filters: Vec<Filter>,
    /// The chat searched when no `in:` filter names one.
    pub space: String,
}
impl Run {
    /// What the full search looks for.
    pub(crate) fn key(&self) -> SearchKey {
        let mut mods: Vec<Mod> = self.filters.iter().filter_map(|f| if let Filter::Mod(m) = f { Some(m.clone()) } else { None }).collect();
        if !self.space.is_empty() && !mods.iter().any(|m| m.kind == Kind::In) {
            mods.push(Mod { kind: Kind::In, id: self.space.clone(), label: String::new(), email: String::new() });
        }
        let before = self.filters.iter().find_map(|f| if let Filter::Before(d) = f { Some(d.clone()) } else { None }).unwrap_or_default();
        (self.text.clone(), mods, self.filters.contains(&Filter::File), before)
    }
    /// How it reads in the recent searches.
    fn label(&self) -> String { self.filters.iter().map(Filter::text).chain((!self.text.is_empty()).then(|| self.text.clone())).collect::<Vec<_>>().join(" ") }
    fn to_json(&self) -> Value { serde_json::json!({ "text": self.text, "filters": self.filters.iter().map(Filter::to_json).collect::<Vec<_>>() }) }
    fn from_json(v: &Value) -> Option<Run> {
        let filters = v["filters"].as_array().map(|a| a.iter().filter_map(Filter::from_json).collect()).unwrap_or_default();
        Some(Run { text: v["text"].as_str()?.to_string(), filters, space: String::new() })
    }
}

/// The search box's state.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Cs {
    /// What is typed after the chips.
    pub q: String, pub filters: Vec<Filter>,
    /// The cursor is to go into the box.
    pub focus: bool,
    /// The popover shows.
    pub pop: bool,
    /// The selected popover row; `None` = the first one (only while a filter word waits for its value).
    pub sel: Option<usize>,
    /// The search whose results the panel shows; `None` = the panel is closed.
    pub run: Option<Run>,
    /// The chat the box belongs to.
    pub space: String,
}
fn key_id() -> egui::Id { egui::Id::new("chat-search-state") }
pub(crate) fn get(ctx: &egui::Context) -> Cs { ctx.data(|d| d.get_temp::<Cs>(key_id())).unwrap_or_default() }
fn set(ctx: &egui::Context, s: Cs) { ctx.data_mut(|d| d.insert_temp(key_id(), s)); }
fn input_id() -> egui::Id { egui::Id::new("chat-search-input") }
fn pop_id() -> egui::Id { egui::Id::new("chat-search-pop") }

/// Puts the cursor into the box (Ctrl+F, "Search in space").
pub(crate) fn focus(ctx: &egui::Context) { let mut s = get(ctx); s.focus = true; s.pop = true; s.sel = None; set(ctx, s); }

/// The box at the right end of `bar`, centred on `cy`; `k` from 0 (idle) to 1 (in use) widens it.
pub(crate) fn box_rect(bar: Rect, cy: f32, k: f32) -> Rect {
    let w = (BOX_W + (BOX_W_FOCUSED - BOX_W) * k.clamp(0.0, 1.0)).min((bar.width() * 0.45).max(120.0));
    Rect::from_min_size(pos2(bar.right() - BOX_PAD - w, cy - BOX_H / 2.0), Vec2::new(w, BOX_H))
}

/// What is left of `bar` for the header's own content beside the box `b`.
pub(crate) fn header_rest(bar: Rect, b: Rect) -> Rect { Rect::from_min_max(bar.min, pos2((b.left() - BOX_PAD / 2.0).max(bar.left()), bar.bottom())) }

/// The results panel in a conversation that fills `full`, below `top`; None when the conversation is too narrow for it.
pub(crate) fn panel_rect(full: Rect, top: f32) -> Option<Rect> {
    (full.width() >= PANEL_W + MIN_REST).then(|| Rect::from_min_max(pos2(full.right() - PANEL_W, top), full.max))
}

/// The filter word waiting for its value at the end of `q`: the word, where it starts and what is typed after it.
pub(crate) fn pending(q: &str) -> Option<(Pre, usize, &str)> {
    let low = q.to_ascii_lowercase(); // the same byte positions as `q`
    let mut best: Option<(Pre, usize)> = None;
    for p in Pre::ALL {
        let mut from = 0;
        while let Some(i) = low[from..].find(p.word()).map(|i| i + from) {
            if q[..i].chars().next_back().is_none_or(char::is_whitespace) && best.is_none_or(|b| i > b.1) { best = Some((p, i)); }
            from = i + p.word().len();
        }
    }
    best.map(|(p, i)| (p, i, q[i + p.word().len()..].trim_start()))
}

/// The last word of `q` (empty after a space) and where it starts.
fn last_word(q: &str) -> (usize, &str) {
    let at = q.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
    (at, &q[at..])
}

/// The filter words that the word being typed can still become (all of them for no word).
pub(crate) fn options(word: &str) -> Vec<Pre> {
    let w = word.to_ascii_lowercase();
    Pre::ALL.into_iter().filter(|p| p.word().starts_with(&w)).collect()
}

/// `q` up to `at`, with one space before what follows when anything stays.
fn cut(q: &str, at: usize) -> String { let s = q[..at].trim_end(); if s.is_empty() { String::new() } else { format!("{s} ") } }

/// "YYYY-MM-DD" (month and day may have one digit) as a real day, written with two digits.
pub(crate) fn valid_day(s: &str) -> Option<String> {
    let mut it = s.trim().split('-');
    let (y, m, d) = (it.next()?.parse::<i32>().ok()?, it.next()?.parse::<u32>().ok()?, it.next()?.parse::<u32>().ok()?);
    if it.next().is_some() || !(1970..=9999).contains(&y) || !(1..=12).contains(&m) { return None; }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][m as usize - 1];
    (1..=days).contains(&d).then(|| format!("{y:04}-{m:02}-{d:02}"))
}

/// The results by chat: the chats in the order of their newest result, each with its results (indices into `hits`).
pub(crate) fn group(hits: &[(String, Message)]) -> Vec<(String, Vec<usize>)> {
    let mut g: Vec<(String, Vec<usize>)> = vec![];
    for (i, (space, _)) in hits.iter().enumerate() {
        match g.iter_mut().find(|x| &x.0 == space) { Some(x) => x.1.push(i), None => g.push((space.clone(), vec![i])) }
    }
    g
}

/// A message's text without the attachment lines ("📎 name", shown as chips).
fn body(m: &Message) -> String { m.text.lines().filter(|l| !l.starts_with('📎')).collect::<Vec<_>>().join("\n").trim().to_string() }

/// `text` with the words of `q` marked (their matching start on `mark`, as the full search matches words from their start).
fn mark_job(text: &str, q: &str, size: f32, col: Color32, mark: Color32, wrap: f32, rows: usize) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let fold = |s: &str| crate::extras::data::query::fold(s);
    let qw: Vec<String> = fold(q).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    let mut job = LayoutJob::default();
    let reg = TextFormat { font_id: FontId::proportional(size), color: col, ..Default::default() };
    let hit = TextFormat { background: mark, ..reg.clone() };
    for w in text.split_inclusive(|c: char| !c.is_alphanumeric()) {
        let f = fold(w);
        let n = qw.iter().filter(|x| f.starts_with(x.as_str())).map(|x| x.chars().count()).max().unwrap_or(0);
        let cut = w.char_indices().nth(n).map_or(w.len(), |c| c.0);
        if n > 0 { job.append(&w[..cut], 0.0, hit.clone()); job.append(&w[cut..], 0.0, reg.clone()); } else { job.append(w, 0.0, reg.clone()); }
    }
    job.wrap = egui::text::TextWrapping { max_width: wrap.max(10.0), max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    job
}

/// A popover row; `History` is the heading of the recent searches, with the button that clears them.
#[derive(Clone)]
enum Row { Head(&'static str), History, Opt(Pre), Recent(Run), Person(Person), Space(Space), File, Day(String) }
impl Row {
    fn selectable(&self) -> bool { !matches!(self, Row::Head(_) | Row::History) }
    fn height(&self) -> f32 { if matches!(self, Row::Head(_) | Row::History) { 30.0 } else { 34.0 } }
}

impl App {
    /// The layout asks for Discord's search (`conversation` variant `search: side`).
    pub(crate) fn chat_search_side(&self) -> bool { self.layout.variant(Component::Conversation, "search") == "side" }

    /// Where the box goes in the header `bar` (its row centred on `cy`); None when the layout has no box.
    pub(crate) fn chat_search_box_rect(&self, ctx: &egui::Context, bar: Rect, cy: f32) -> Option<Rect> {
        if !self.chat_search_side() { return None; }
        let s = get(ctx);
        let used = s.pop || !s.q.is_empty() || !s.filters.is_empty() || ctx.memory(|m| m.has_focus(input_id()));
        Some(box_rect(bar, cy, ctx.animate_bool_with_time(key_id().with("w"), used, 0.12)))
    }

    /// The panel's place in a conversation that fills `full`, below `top`, while a search is open.
    pub(crate) fn chat_search_panel_rect(&self, ctx: &egui::Context, full: Rect, top: f32) -> Option<Rect> {
        if !self.chat_search_side() || get(ctx).run.is_none() { return None; }
        panel_rect(full, top)
    }

    /// The full search was asked for elsewhere ("Search messages, files, and more" in the search popup): it runs here.
    pub(crate) fn chat_search_take(&mut self, ctx: &egui::Context, text: &str, mods: &[Mod]) {
        if self.selected.is_none() { if let Some(id) = self.visible().first().map(|s| s.id.clone()) { self.open_space(id); } }
        self.set_tab(Tab::Messaging);
        self.conv_tab = ConvTab::Messages;
        let space = self.selected.clone().unwrap_or_default();
        let mut s = Cs { q: text.to_string(), filters: mods.iter().cloned().map(Filter::Mod).collect(), space: space.clone(), ..Default::default() };
        // A search from the popup without "In:" looks everywhere, as it did there.
        let everywhere = !mods.iter().any(|m| m.kind == Kind::In);
        self.chat_search_submit(&mut s, if everywhere { String::new() } else { space });
        set(ctx, s);
    }

    fn recent(&self) -> Vec<Run> { self.settings[RECENT].as_array().map(|a| a.iter().filter_map(Run::from_json).collect()).unwrap_or_default() }

    fn chat_search_submit(&mut self, s: &mut Cs, space: String) {
        let text = s.q.trim().to_string();
        if text.is_empty() && s.filters.is_empty() { return; }
        let run = Run { text, filters: s.filters.clone(), space };
        let mut recent: Vec<Run> = self.recent().into_iter().filter(|r| r.label() != run.label()).collect();
        recent.insert(0, run.clone());
        recent.truncate(RECENT_MAX);
        self.settings[RECENT] = Value::Array(recent.iter().map(Run::to_json).collect());
        if self.shot.is_none() { crate::platform::system::save_settings(&self.cfg, &self.settings); }
        s.run = Some(run); s.pop = false; s.sel = None;
    }

    /// The popover's rows for what is typed.
    fn chat_search_rows(&self, s: &Cs, space: &Space) -> Vec<Row> {
        let mut rows = vec![];
        if let Some((pre, _, v)) = pending(&s.q) {
            rows.push(Row::Head(pre.head()));
            match pre {
                Pre::From => {
                    let mut seen = std::collections::HashSet::new();
                    rows.extend(space.participants.iter().chain(self.people.iter())
                        .filter(|p| !p.name.is_empty() && (v.is_empty() || gs::hit(&[&p.name, &p.email], v)))
                        .filter(|p| seen.insert(if p.email.is_empty() { p.name.to_lowercase() } else { p.email.to_lowercase() }))
                        .take(8).cloned().map(Row::Person));
                }
                Pre::In => rows.extend(self.spaces.iter().filter(|x| !x.hidden && (v.is_empty() || gs::hit(&[&x.title], v))).take(8).cloned().map(Row::Space)),
                Pre::Has => if "file".starts_with(&v.trim().to_lowercase()) { rows.push(Row::File) },
                Pre::Before => match valid_day(v) {
                    Some(d) => rows.push(Row::Day(d)),
                    None if v.is_empty() => rows.extend([0, 7, 30].map(|n| Row::Day(crate::platform::system::days_ago(n)))),
                    None => {}
                },
            }
        } else {
            let opts = options(last_word(&s.q).1);
            if !opts.is_empty() { rows.push(Row::Head("Search options")); rows.extend(opts.into_iter().map(Row::Opt)); }
            let recent = self.recent();
            if s.q.trim().is_empty() && s.filters.is_empty() && !recent.is_empty() { rows.push(Row::History); rows.extend(recent.into_iter().map(Row::Recent)); }
        }
        if rows.iter().all(|r| !r.selectable()) { rows.clear(); }
        rows
    }

    /// A popover row was chosen.
    fn chat_search_pick(&mut self, s: &mut Cs, row: Row, space: &str) {
        let token = pending(&s.q).map_or(s.q.len(), |p| p.1);
        let add = |s: &mut Cs, f: Filter| {
            if let Filter::Before(_) = f { s.filters.retain(|x| !matches!(x, Filter::Before(_))); }
            if !s.filters.contains(&f) { s.filters.push(f); }
            s.q = cut(&s.q, token);
        };
        match row {
            Row::Opt(p) => { let at = last_word(&s.q).0; s.q = format!("{}{} ", &s.q[..at], p.word()); }
            Row::Person(p) => add(s, Filter::Mod(Mod { kind: Kind::From, id: if p.id.is_empty() { p.email.clone() } else { p.id.clone() }, label: p.name.clone(), email: p.email.clone() })),
            Row::Space(x) => add(s, Filter::Mod(Mod { kind: Kind::In, id: x.id.clone(), label: x.title.clone(), email: String::new() })),
            Row::File => add(s, Filter::File),
            Row::Day(d) => add(s, Filter::Before(d)),
            Row::Recent(r) => { s.q = r.text; s.filters = r.filters; return self.chat_search_submit(s, space.to_string()); }
            Row::History => {
                self.settings[RECENT] = Value::Array(vec![]);
                if self.shot.is_none() { crate::platform::system::save_settings(&self.cfg, &self.settings); }
            }
            Row::Head(_) => {}
        }
        s.sel = None; s.focus = true; s.pop = true;
    }

    /// The search box in `r` (the chat header of `space`), the popover under it and the keys of both.
    pub(crate) fn chat_search_box(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, r: Rect) {
        let ctx = ui.ctx().clone();
        let mut s = get(&ctx);
        let start = s.clone();
        // Another chat: what was typed for the last one goes, unless its results are still open.
        if s.space != space.id {
            if s.run.is_none() { s = Cs { focus: s.focus, pop: s.pop, ..Default::default() }; }
            s.space = space.id.clone();
        }
        let focused = ctx.memory(|m| m.has_focus(input_id()));
        let rows = if s.pop { self.chat_search_rows(&s, space) } else { vec![] };
        let first = rows.iter().position(Row::selectable);
        let mut sel = s.sel.filter(|&i| rows.get(i).is_some_and(Row::selectable));
        let mut pick: Option<usize> = None;
        let mut moved = false;
        if focused || s.focus {
            let step = |from: Option<usize>, d: isize| {
                let mut i = from.map_or(if d > 0 { -1 } else { rows.len() as isize }, |x| x as isize) + d;
                while i >= 0 && (i as usize) < rows.len() { if rows[i as usize].selectable() { return Some(i as usize); } i += d; }
                from
            };
            if !rows.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) { sel = step(sel, 1); moved = true; }
            if !rows.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) { sel = step(sel, -1); moved = true; }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                // A filter word waiting for its value takes the first one; otherwise Enter searches unless a row was chosen.
                match sel.or(first.filter(|_| pending(&s.q).is_some())) {
                    Some(i) => pick = Some(i),
                    None => self.chat_search_submit(&mut s, space.id.clone()),
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                if s.pop && !rows.is_empty() { s.pop = false; } else { s.run = None; s.pop = false; ctx.memory_mut(|m| m.surrender_focus(input_id())); }
            }
            if s.q.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) { s.filters.pop(); s.pop = true; }
        } else if s.run.is_some() && ctx.memory(|m| m.focused().is_none()) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            s.run = None;
        }
        s.sel = sel;

        // The box.
        let p = ui.painter().clone();
        p.rect_filled(r, 4.0, t.c(C::SearchBox));
        let mut x = r.left() + 8.0;
        let mut remove = None;
        for (i, f) in s.filters.iter().enumerate() {
            let mut job = egui::text::LayoutJob::simple_singleline(f.text(), F::Small.font(), t.text1);
            job.wrap = egui::text::TextWrapping { max_width: 110.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            let gal = ui.painter().layout_job(job);
            let cr = Rect::from_min_size(pos2(x, r.center().y - 10.0), Vec2::new(gal.size().x + 10.0, 20.0));
            if cr.right() > r.right() - 70.0 { break; }
            p.rect_filled(cr, 4.0, t.c(C::SearchBoxChip));
            p.galley(pos2(cr.left() + 5.0, cr.center().y - gal.size().y / 2.0), gal, t.text1);
            if ui.interact(cr, key_id().with(("chip", i)), Sense::click()).on_hover_text(crate::trq!("Remove")).clicked() { remove = Some(i); }
            x = cr.right() + 4.0;
        }
        if let Some(i) = remove { s.filters.remove(i); s.focus = true; }
        let typed = !s.q.is_empty() || !s.filters.is_empty() || s.run.is_some();
        let room = (r.right() - 30.0 - x).max(20.0);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, r.top()), pos2(x + room, r.bottom()))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let hint = if s.filters.is_empty() { if space.title.is_empty() { tr("Search").to_string() } else { crate::trq!("Search %1", space.title) } } else { String::new() };
        let before = s.q.clone();
        let resp = c.add(egui::TextEdit::singleline(&mut s.q).id(input_id()).hint_text(RichText::new(hint).color(t.text2).size(14.0))
            .font(F::Secondary.font()).text_color(t.text1).frame(false).margin(Vec2::ZERO).desired_width(room).clip_text(true));
        if std::mem::take(&mut s.focus) { resp.request_focus(); }
        if resp.gained_focus() { s.pop = true; }
        if resp.lost_focus() && !ctx.input(|i| i.pointer.any_down()) { s.pop = false; }
        if s.q != before { s.pop = true; s.sel = None; }
        // The magnifier, or the button that clears the box and closes the results.
        let ir = Rect::from_center_size(pos2(r.right() - 15.0, r.center().y), Vec2::splat(20.0));
        if typed {
            let x_resp = ui.interact(ir, key_id().with("clear"), Sense::click());
            if x_resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
            self.icons.paint(ui, "cancel-regular", Rect::from_center_size(ir.center(), Vec2::splat(14.0)), if x_resp.hovered() { t.text1 } else { t.text2 });
            if x_resp.on_hover_text(crate::trq!("Clear search")).clicked() {
                s = Cs { space: s.space, ..Default::default() };
                ctx.memory_mut(|m| m.surrender_focus(input_id()));
            }
        } else {
            self.icons.paint(ui, "search-regular", Rect::from_center_size(ir.center(), Vec2::splat(16.0)), t.text2);
        }

        // The popover: under the box, its right edges in line.
        if s.pop && !rows.is_empty() {
            let h: f32 = rows.iter().map(Row::height).sum::<f32>() + 16.0;
            let screen = ctx.screen_rect();
            let w = POP_W.min(screen.width() - 16.0);
            let outer = Rect::from_min_size(pos2((r.right() - w).max(screen.left() + 8.0), r.bottom() + 6.0), Vec2::new(w, h.min(screen.bottom() - r.bottom() - 16.0)));
            let hover_moves = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);
            egui::Area::new(pop_id()).fixed_pos(outer.min).order(egui::Order::Foreground).show(&ctx, |ui| {
                ui.allocate_exact_size(outer.size(), Sense::hover());
                let p = ui.painter().clone();
                // The flat popup surface of a theme with `"popups": "flat"` (Discord, WebCord), else a popout card.
                if !super::menu::flat::paint_surface(&p, t, outer) {
                    p.add(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 120 }) }.as_shape(outer, 8.0));
                    p.rect_filled(outer, 8.0, t.c(C::Popout));
                }
                let body = outer.shrink(8.0);
                let mut lst = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
                lst.set_clip_rect(body.intersect(ui.clip_rect()));
                crate::ui::widgets::vscroll().id_salt("chat-search-pop").auto_shrink([false; 2]).show(&mut lst, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (i, row) in rows.iter().enumerate() {
                        let (rr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row.height()), Sense::hover());
                        let history = matches!(row, Row::History);
                        let resp = ui.interact(if history { history_x(rr) } else { rr }, pop_id().with(i), if row.selectable() || history { Sense::click() } else { Sense::hover() });
                        let resp = if history { resp.on_hover_text(tr("Clear history")) } else { resp };
                        if row.selectable() {
                            if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); if hover_moves { s.sel = Some(i); } }
                            if s.sel == Some(i) || resp.hovered() { ui.painter().rect_filled(rr, 4.0, t.selected); }
                            if moved && s.sel == Some(i) { ui.scroll_to_rect(rr, None); }
                        }
                        if resp.clicked() { pick = Some(i); }
                        self.chat_search_row(ui, t, row, rr, resp.hovered());
                    }
                });
            });
            // A press outside the box and the popover closes the popover.
            if let Some(pt) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
                if !outer.contains(pt) && !r.contains(pt) { s.pop = false; }
            }
        }
        if let Some(row) = pick.and_then(|i| rows.get(i).cloned()) { self.chat_search_pick(&mut s, row, &space.id); }
        if s != start { ctx.request_repaint(); set(&ctx, s); }
    }

    fn chat_search_row(&mut self, ui: &mut egui::Ui, t: &Th, row: &Row, r: Rect, hovered: bool) {
        let p = ui.painter().clone();
        let y = r.center().y;
        // "from:" and what it takes, as Discord writes its options.
        let word = |p: &egui::Painter, w: &str, rest: &str| {
            let a = p.text(pos2(r.left() + 8.0, y), egui::Align2::LEFT_CENTER, w, F::Secondary.semibold(), t.text1);
            super::chrome::fit_text(p, a.right() + 5.0, y, rest, F::Secondary.font(), t.text2, r.right() - 8.0 - a.right() - 5.0);
        };
        match row {
            Row::Head(h) => { p.text(pos2(r.left() + 8.0, r.bottom() - 9.0), egui::Align2::LEFT_CENTER, tr(h).to_uppercase(), F::Small.semibold(), t.text2); }
            Row::History => {
                p.text(pos2(r.left() + 8.0, r.bottom() - 9.0), egui::Align2::LEFT_CENTER, tr("History").to_uppercase(), F::Small.semibold(), t.text2);
                self.icons.paint(ui, "cancel-regular", Rect::from_center_size(history_x(r).center(), Vec2::splat(12.0)), if hovered { t.text1 } else { t.text2 });
                if hovered { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            }
            Row::Opt(o) => word(&p, o.word(), tr(o.what())),
            Row::File => word(&p, "has:", tr("file")),
            Row::Day(d) => word(&p, "before:", d),
            Row::Recent(run) => {
                self.icons.paint(ui, "recents-regular", Rect::from_center_size(pos2(r.left() + 16.0, y), Vec2::splat(16.0)), t.text2);
                super::chrome::fit_text(&p, r.left() + 32.0, y, &run.label(), F::Secondary.font(), t.text1, r.width() - 40.0);
            }
            Row::Person(x) => {
                let ctx = ui.ctx().clone();
                let ph = self.photo_for(&ctx, &x.id, &x.email);
                let mut av = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(pos2(r.left() + 18.0, y), Vec2::splat(20.0))));
                avatar_photo(&mut av, &mut self.icons, t, &x.name, 20.0, false, None, None, ph);
                let n = p.text(pos2(r.left() + 36.0, y), egui::Align2::LEFT_CENTER, &x.name, F::Secondary.semibold(), t.text1);
                super::chrome::fit_text(&p, n.right() + 6.0, y, &x.email, F::Small.font(), t.text2, r.right() - 8.0 - n.right() - 6.0);
            }
            Row::Space(x) => {
                self.icons.paint(ui, if x.direct { "mention-regular" } else { "number-regular" }, Rect::from_center_size(pos2(r.left() + 18.0, y), Vec2::splat(16.0)), t.text2);
                super::chrome::fit_text(&p, r.left() + 36.0, y, &x.title, F::Secondary.semibold(), t.text1, r.width() - 44.0);
            }
        }
    }

    /// The results panel in `r`.
    pub(crate) fn chat_search_panel(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect) {
        let ctx = ui.ctx().clone();
        let Some(run) = get(&ctx).run else { return };
        let key = run.key();
        let (hits, running) = self.message_search(&ctx, &key);
        let end = self.search_at_end(&key);
        let p = ui.painter_at(r);
        p.rect_filled(r, 0.0, t.c(C::SearchPanel));
        p.vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0_f32, t.sep));
        // The header: how many were found (a "+" while the service may have more).
        let head = Rect::from_min_size(r.min, Vec2::new(r.width(), 48.0));
        let n = hits.len();
        let count = if n == 0 && running { crate::tr!("GlobalSearchController", "Searching...").into_owned() }
            else { format!("{n}{} {}", if end || n == 0 { "" } else { "+" }, tr(if n == 1 { "Result" } else { "Results" })) };
        p.text(pos2(head.left() + 16.0, head.center().y), egui::Align2::LEFT_CENTER, count, F::Body.semibold(), t.text1);
        p.hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, t.sep));
        let list = Rect::from_min_max(pos2(r.left() + 1.0, head.bottom()), r.max);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(list).layout(egui::Layout::top_down(egui::Align::Min)));
        c.set_clip_rect(list.intersect(ui.clip_rect()));
        let q = key.0.clone();
        let mut open: Option<usize> = None;
        let mut more = false;
        crate::ui::widgets::vscroll().id_salt("chat-search-results").auto_shrink([false; 2]).show(&mut c, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(8.0);
            if hits.is_empty() {
                let (nr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 176.0), Sense::hover());
                gs::paint_note(ui, &mut self.icons, nr.shrink2(Vec2::new(16.0, 0.0)), (!running).then_some("We can't find any messages that match your search."), t.text2);
                return;
            }
            for (space, idx) in group(&hits) {
                let sp = self.spaces.iter().find(|s| s.id == space).cloned().unwrap_or_default();
                let (hr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::hover());
                self.icons.paint(ui, if sp.direct { "mention-regular" } else { "number-regular" }, Rect::from_center_size(pos2(hr.left() + 24.0, hr.center().y), Vec2::splat(14.0)), t.text2);
                super::chrome::fit_text(ui.painter(), hr.left() + 36.0, hr.center().y, &sp.title, F::Secondary.semibold(), t.text2, hr.width() - 52.0);
                for i in idx {
                    if self.chat_search_card(ui, t, &hits[i].1, &q) { open = Some(i); }
                }
            }
            if running { wait(ui, t); }
            else if !end {
                let (br, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::hover());
                let b = Rect::from_center_size(br.center(), Vec2::new(120.0, 32.0));
                let resp = ui.interact(b, key_id().with("more"), Sense::click());
                ui.painter().rect_filled(b, 4.0, if resp.hovered() { t.selected } else { t.pill });
                ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, tr("Load more"), F::Secondary.semibold(), t.text1);
                if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                more = resp.clicked();
            }
            ui.add_space(8.0);
        });
        if more { self.search_more(&key); }
        if let Some((space, m)) = open.and_then(|i| hits.get(i)) { self.open_hit(&ctx, space, m); }
    }

    /// One result as a message row on a card: picture, name, time, the text with the match marked, attachments as chips,
    /// "Jump" while the pointer is over it. True when it was clicked.
    fn chat_search_card(&mut self, ui: &mut egui::Ui, t: &Th, m: &Message, q: &str) -> bool {
        let ctx = ui.ctx().clone();
        let w = ui.available_width();
        let tx = 12.0 + 12.0 + 40.0 + 12.0; // card margin, padding, picture, gap
        let text = body(m);
        let gal = (!text.is_empty()).then(|| ui.painter().layout_job(mark_job(&text, q, F::Body.px(), t.text1, t.c(C::SearchPanelMatch), w - tx - 24.0, 8)));
        let files: Vec<&str> = m.files.iter().chain(m.images.iter()).map(|a| a.name.as_str()).filter(|n| !n.is_empty()).collect();
        let h = 12.0 + 20.0 + gal.as_ref().map_or(0.0, |g| g.size().y + 2.0) + if files.is_empty() { 0.0 } else { 28.0 } + 12.0;
        let (full, _) = ui.allocate_exact_size(Vec2::new(w, h.max(64.0) + 8.0), Sense::hover());
        let card = Rect::from_min_max(full.min + Vec2::new(12.0, 0.0), full.max - Vec2::new(12.0, 8.0));
        if !ui.is_rect_visible(card) { return false; }
        let resp = ui.interact(card, key_id().with(("card", &m.id)), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(card, 8.0, t.c(C::SearchPanelCard));
        if resp.hovered() { p.rect_filled(card, 8.0, t.c(C::SearchPanelCardHover)); }
        let ph = self.photo_for(&ctx, "", &m.email);
        let mut av = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(card.min + Vec2::new(12.0, 12.0), Vec2::splat(40.0))));
        avatar_photo(&mut av, &mut self.icons, t, &m.author, 40.0, false, None, None, ph);
        let x = card.left() + 64.0;
        let name = super::chrome::fit_text(&p, x, card.top() + 22.0, &m.author, F::Body.semibold(), t.text1, card.width() - 64.0 - 120.0);
        p.text(pos2(name.right() + 8.0, card.top() + 23.0), egui::Align2::LEFT_CENTER, super::space_tabs::when(m), F::Small.font(), t.text2);
        let mut y = card.top() + 34.0;
        if let Some(g) = gal { let gh = g.size().y; p.galley(pos2(x, y), g, t.text1); y += gh + 4.0; }
        let mut cx = x;
        for f in files {
            let mut job = egui::text::LayoutJob::simple_singleline(f.to_string(), F::Small.font(), t.text1);
            job.wrap = egui::text::TextWrapping { max_width: 160.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
            let fg = ui.painter().layout_job(job);
            let cr = Rect::from_min_size(pos2(cx, y), Vec2::new(fg.size().x + 30.0, 22.0));
            if cr.right() > card.right() - 12.0 { break; }
            p.rect_filled(cr, 4.0, t.pill);
            self.icons.paint(ui, "attachment-regular", Rect::from_center_size(pos2(cr.left() + 12.0, cr.center().y), Vec2::splat(12.0)), t.text2);
            p.galley(pos2(cr.left() + 22.0, cr.center().y - fg.size().y / 2.0), fg, t.text1);
            cx = cr.right() + 6.0;
        }
        // "Jump" at the top right while the pointer is over the card.
        let mut clicked = resp.clicked();
        if resp.hovered() || ui.rect_contains_pointer(card) {
            let jr = Rect::from_min_size(pos2(card.right() - 8.0 - 52.0, card.top() + 8.0), Vec2::new(52.0, 22.0));
            let j = ui.interact(jr, key_id().with(("jump", &m.id)), Sense::click());
            p.rect_filled(jr, 4.0, if j.hovered() { t.selected } else { t.c(C::SearchPanel) });
            p.text(jr.center(), egui::Align2::CENTER_CENTER, tr("Jump"), F::Small.semibold(), t.text1);
            clicked |= j.clicked();
        }
        if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
        clicked
    }

    /// `WEBOX_SHOT_CHAT_SEARCH=<text>|1` (screenshots only): the box in use with that text typed (1: none, with two made-up
    /// recent searches); `WEBOX_SHOT_CHAT_SEARCH_RUN=1` also runs it (the results panel).
    pub(crate) fn chat_search_shot(&mut self, ctx: &egui::Context) {
        let Ok(q) = std::env::var("WEBOX_SHOT_CHAT_SEARCH") else { return };
        if q == "1" {
            self.settings[RECENT] = serde_json::json!([{ "text": "budget", "filters": [] }, { "text": "", "filters": [{ "has": "file" }] }]);
        }
        let mut s = Cs { q: if q == "1" { String::new() } else { q }, focus: true, pop: true, space: self.selected.clone().unwrap_or_default(), ..Default::default() };
        if std::env::var("WEBOX_SHOT_CHAT_SEARCH_RUN").is_ok_and(|v| v == "1") { let sp = s.space.clone(); self.chat_search_submit(&mut s, sp); s.focus = false; }
        set(ctx, s);
    }
}

/// The clear button of the "History" heading `r`.
fn history_x(r: Rect) -> Rect { Rect::from_center_size(pos2(r.right() - 14.0, r.bottom() - 9.0), Vec2::splat(18.0)) }

fn wait(ui: &mut egui::Ui, t: &Th) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, crate::tr!("GlobalSearchController", "Searching..."), F::Secondary.font(), t.text2);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_sits_at_the_right_end_of_the_header() {
        let bar = Rect::from_min_max(pos2(300.0, 0.0), pos2(1300.0, 49.0));
        let b = box_rect(bar, 24.5, 0.0);
        assert_eq!((b.width(), b.height()), (BOX_W, BOX_H));
        assert_eq!(b.right(), bar.right() - BOX_PAD);
        assert_eq!(b.center().y, 24.5);
        let f = box_rect(bar, 24.5, 1.0);
        assert_eq!((f.width(), f.right()), (BOX_W_FOCUSED, b.right()), "in use it grows to the left");
        assert!(box_rect(bar, 24.5, 0.5).width() > BOX_W && box_rect(bar, 24.5, 0.5).width() < BOX_W_FOCUSED);
        // The header's own content ends before it.
        let rest = header_rest(bar, b);
        assert_eq!((rest.left(), rest.top(), rest.bottom()), (bar.left(), bar.top(), bar.bottom()));
        assert!(rest.right() < b.left() && rest.right() > b.left() - BOX_PAD);
        // A narrow header keeps room for its own content.
        let narrow = Rect::from_min_max(pos2(0.0, 0.0), pos2(420.0, 49.0));
        assert!(box_rect(narrow, 24.5, 1.0).width() <= 420.0 * 0.45);
    }

    #[test]
    fn the_panel_takes_the_right_of_the_conversation() {
        let full = Rect::from_min_max(pos2(300.0, 32.0), pos2(1300.0, 800.0));
        let r = panel_rect(full, 81.0).unwrap();
        assert_eq!((r.width(), r.right(), r.top(), r.bottom()), (PANEL_W, full.right(), 81.0, full.bottom()));
        assert!(r.left() - full.left() >= MIN_REST, "the messages keep their room");
        assert_eq!(panel_rect(Rect::from_min_max(pos2(0.0, 0.0), pos2(PANEL_W + MIN_REST - 1.0, 600.0)), 49.0), None);
    }

    #[test]
    fn filter_words_wait_for_their_value() {
        assert_eq!(pending("from:"), Some((Pre::From, 0, "")));
        assert_eq!(pending("budget from: an"), Some((Pre::From, 7, "an")));
        assert_eq!(pending("budget In: gen"), Some((Pre::In, 7, "gen")), "any case");
        assert_eq!(pending("from: x has:fi"), Some((Pre::Has, 8, "fi")), "the last word counts");
        assert_eq!(pending("within: x"), None, "only at the start of a word");
        assert_eq!(pending("budget"), None);
        assert_eq!(pending("before: 2026-01-02"), Some((Pre::Before, 0, "2026-01-02")));
    }

    #[test]
    fn options_follow_the_word_being_typed() {
        assert_eq!(options(""), Pre::ALL.to_vec());
        assert_eq!(options("f"), vec![Pre::From]);
        assert_eq!(options("B"), vec![Pre::Before]);
        assert_eq!(options("budget"), vec![]);
        assert_eq!(last_word("budget fr"), (7, "fr"));
        assert_eq!(last_word("budget "), (7, ""));
        assert_eq!(cut("budget from: an", 7), "budget ");
        assert_eq!(cut("from: an", 0), "");
    }

    #[test]
    fn days_are_checked() {
        assert_eq!(valid_day("2026-1-5").as_deref(), Some("2026-01-05"));
        assert_eq!(valid_day("2024-02-29").as_deref(), Some("2024-02-29"));
        for d in ["2026-02-29", "2026-13-01", "2026-00-10", "2026-01-32", "26-01-01", "2026-01", "2026-01-01-1", "x"] { assert_eq!(valid_day(d), None, "{d}"); }
    }

    #[test]
    fn a_search_without_in_searches_the_open_chat() {
        let ann = Mod { kind: Kind::From, id: "p1".into(), label: "Ann".into(), email: "ann@example.com".into() };
        let r = Run { text: "budget".into(), filters: vec![Filter::Mod(ann.clone()), Filter::File, Filter::Before("2026-01-01".into())], space: "s2".into() };
        let (text, mods, files, before) = r.key();
        assert_eq!((text.as_str(), files, before.as_str()), ("budget", true, "2026-01-01"));
        assert_eq!(mods.len(), 2);
        assert!(mods.contains(&ann) && mods.iter().any(|m| m.kind == Kind::In && m.id == "s2"));
        let general = Mod { kind: Kind::In, id: "s6".into(), label: "General".into(), email: String::new() };
        let r = Run { filters: vec![Filter::Mod(general.clone())], ..r };
        assert_eq!(r.key().1, vec![general], "an in: filter replaces the open chat");
        assert_eq!(Run { space: String::new(), ..Run::default() }.key().1, vec![], "the popup's search looks everywhere");
    }

    #[test]
    fn recent_searches_keep_their_filters() {
        let r = Run { text: "budget".into(), filters: vec![Filter::Mod(Mod { kind: Kind::In, id: "s6".into(), label: "General".into(), email: String::new() }), Filter::File, Filter::Before("2026-01-01".into())], space: "s2".into() };
        let back = Run::from_json(&r.to_json()).unwrap();
        assert_eq!((back.text, back.filters), (r.text.clone(), r.filters.clone()));
        assert_eq!(r.label(), "in: General has: file before: 2026-01-01 budget");
    }

    #[test]
    fn results_are_grouped_by_chat() {
        let m = |id: &str| Message { id: id.into(), ..Default::default() };
        let hits = vec![("a".to_string(), m("1")), ("b".to_string(), m("2")), ("a".to_string(), m("3"))];
        assert_eq!(group(&hits), vec![("a".to_string(), vec![0, 2]), ("b".to_string(), vec![1])]);
    }

    #[test]
    fn the_match_is_marked() {
        let j = mark_job("The quarterly budget, budgeted", "budget quar", 14.0, Color32::WHITE, Color32::RED, 300.0, 4);
        let marked: Vec<&str> = j.sections.iter().filter(|s| s.format.background == Color32::RED).map(|s| &j.text[s.byte_range.clone()]).collect();
        assert_eq!(marked, vec!["quar", "budget", "budget"]);
        assert_eq!(body(&Message { text: "see this\n📎 report.pdf".into(), ..Default::default() }), "see this");
    }
}
