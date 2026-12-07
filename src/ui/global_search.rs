//! The global search: the header's search field ("Search, meet, and call", Ctrl+F) and the result menu under it.
//!
//! Like the official client's GlobalSearchList: the field itself is typed in; the menu opens with the first character
//! (620 wide, at most 560 high, at y 45, 50 left of the window's middle) on `modal-primary-background` with a 2 pt
//! `modal-primary-border`. First row (50 pt) "Search messages, files, and more for '…'" (the full search,
//! ui/search_results.rs); then per section a heading (32 pt, `text-secondary`) and up to 3 rows (50 pt, radius 25, 32 pt avatar at
//! 8 pt, title on `listitem-textprimary`, second line `text-secondary`, a space's activity time at the right), "Searching..."
//! or the no-result picture and text (176 pt) and "Show more" (28 pt, link colour). "Show more" shows that section alone with
//! a "Show less" row. Sections: People, Spaces (Webox has no Outlook contacts and no devices). An e-mail address is offered as
//! a row of its own. The first result is selected; Up / Down move, Enter opens, Ctrl+Enter calls with video, Ctrl+Shift+Enter calls,
//! Esc ends the search. Call buttons (28 pt) show on the hovered and the selected row.
//! People come from the known people (1:1 chats first, newest first), then from the directory (3 characters or more, when fewer
//! than 3 are known). Words match from their start. Webox's own choices: the corner radius and the bold match.
use crate::*;
use super::search_results::DELAY;

/// A search modifier: "From: <person>" or "In: <space>" (`id` = person / space id).
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Mod { pub kind: Kind, pub id: String, pub label: String, pub email: String }
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind { In, From }
impl Kind { fn label(self) -> &'static str { match self { Kind::In => "In:", Kind::From => "From:" } } }

/// The full search's tabs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Full { People, Spaces, Messages, Files }

#[derive(Clone, Default, PartialEq)]
pub(crate) struct Gs {
    /// The field is in use (focused, or it has text).
    pub on: bool, pub q: String, pub mods: Vec<Mod>,
    /// "From:" / "In:" was typed and its value is being chosen; the text that stood before it.
    pub picking: Option<(Kind, String)>,
    /// The full search is on (results in the list column).
    pub full: Option<Full>,
    /// The selected row; `None` = the default one.
    pub sel: Option<usize>,
    /// "Show more" of a section.
    more: Option<usize>,
    pub focus: bool,
    /// When the text last changed (egui time), and the directory search asked last (text, time).
    since: f64, asked: (String, f64),
}
fn key() -> egui::Id { egui::Id::new("global-search-state") }
pub(crate) fn get(ctx: &egui::Context) -> Gs { ctx.data(|d| d.get_temp::<Gs>(key())).unwrap_or_default() }
pub(crate) fn set(ctx: &egui::Context, g: Gs) { ctx.data_mut(|d| d.insert_temp(key(), g)); }
fn pill_key() -> egui::Id { egui::Id::new("global-search-pill") }
pub(crate) fn input_id() -> egui::Id { egui::Id::new("gs-input") }

/// Puts the cursor into the search field.
pub(crate) fn open(ctx: &egui::Context) { let g = get(ctx); set(ctx, Gs { on: true, focus: true, ..g }); }
/// The full search with a modifier ("Search in space").
pub(crate) fn open_in(ctx: &egui::Context, m: Mod) { set(ctx, Gs { on: true, focus: true, mods: vec![m], full: Some(Full::Messages), ..Default::default() }); }
fn end(ctx: &egui::Context) { set(ctx, Gs::default()); ctx.memory_mut(|m| m.surrender_focus(input_id())); ctx.request_repaint(); }
/// Ends the search (the quick switcher closing).
pub(crate) fn close(ctx: &egui::Context) { end(ctx) }
/// The text was changed (the quick switcher): the directory search waits for the typing to pause, the selection starts over.
pub(crate) fn typed(g: &mut Gs, now: f64) { g.since = now; g.sel = None; g.more = None; }
/// The header pill's rect (the field's place).
pub(crate) fn set_pill(ctx: &egui::Context, r: Rect) { ctx.data_mut(|d| d.insert_temp(pill_key(), r)); }
/// `WEBOX_SHOT_SEARCH=<query>` (screenshots only): the search with that query typed; `WEBOX_SHOT_SEARCH_FULL=people|spaces|messages|files`
/// with the full search on.
pub(crate) fn shot_open(ctx: &egui::Context, q: &str) {
    let full = match std::env::var("WEBOX_SHOT_SEARCH_FULL").as_deref() { Ok("people") => Some(Full::People), Ok("spaces") => Some(Full::Spaces), Ok("messages") => Some(Full::Messages), Ok("files") => Some(Full::Files), _ => None };
    set(ctx, Gs { on: true, q: q.into(), full, ..Default::default() });
}

const LIMIT: usize = 3; // results per section before "Show more"
const DIR_MIN: usize = 3; // characters before the directory is asked
const NAMES: [&str; 2] = ["People", "Spaces"];
const NONE: [&str; 2] = ["We can't find anyone who matches your search.", "We can't find any spaces in your list that match your search."];
const MENU: Vec2 = Vec2::new(620.0, 560.0);

#[derive(Clone)]
enum Row { All, Call(String), Section(usize), Person(Person), Space(Space), More(usize), Less(usize), Waiting, NoResult(usize) }
impl Row {
    fn selectable(&self) -> bool { !matches!(self, Row::Section(_) | Row::Waiting | Row::NoResult(_)) }
    fn height(&self) -> f32 { match self { Row::Section(_) => 32.0, Row::More(_) | Row::Less(_) => 28.0, Row::Waiting | Row::NoResult(_) => 176.0, _ => 50.0 } }
}

/// The words of `s`, lower case without accents.
fn words(s: &str) -> Vec<String> { crate::extras::data::query::fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect() }

/// Every word of `q` is the start of a word in one of `fields`. An empty `q` (no words) matches nothing.
pub(crate) fn hit(fields: &[&str], q: &str) -> bool {
    let q = words(q);
    if q.is_empty() { return false; }
    let hay: Vec<String> = fields.iter().flat_map(|f| words(f)).collect();
    q.iter().all(|w| hay.iter().any(|h| h.starts_with(w.as_str())))
}

/// "From:" / "In:" (English or translated) typed as a word: the kind, the text before it, the text after it.
fn typed_modifier(q: &str) -> Option<(Kind, String, String)> {
    for kind in [Kind::From, Kind::In] {
        let own = crate::tr!("SearchModifierInputWidget", kind.label()).into_owned();
        for label in [kind.label(), own.as_str()] {
            let n = label.len();
            let at = (0..q.len().saturating_sub(n - 1)).find(|&i| q.get(i..i + n).is_some_and(|s| s.to_lowercase() == label.to_lowercase())
                && q[..i].chars().next_back().is_none_or(char::is_whitespace));
            if let Some(i) = at { return Some((kind, q[..i].trim().to_string(), q[i + n..].trim_start().to_string())); }
        }
    }
    None
}

/// An e-mail address (a row of its own: call / chat).
pub(crate) fn address(q: &str) -> Option<String> {
    let (user, host) = q.split_once('@')?;
    let ok = !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !q.contains(char::is_whitespace) && !host.contains('@');
    ok.then(|| q.to_string())
}

/// Up / Down / Enter of a result list while the field has the focus: (Enter, the selection moved).
pub(crate) fn list_keys(ctx: &egui::Context, focused: bool, sel: &mut Option<usize>, n: usize) -> (bool, bool) {
    if !focused || n == 0 { return (false, false); }
    let (down, up, enter) = ctx.input_mut(|i| (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter)));
    let at = sel.unwrap_or(0).min(n - 1);
    if down { *sel = Some((at + 1).min(n - 1)); } else if up { *sel = Some(at.saturating_sub(1)); } else if sel.is_none() || enter { *sel = Some(at); }
    (enter, down || up)
}

/// The empty result ("No result" picture and text), or "Searching..." without a text.
pub(crate) fn paint_note(ui: &egui::Ui, ic: &mut icons::Icons, r: Rect, text: Option<&str>, col: Color32) {
    let Some(text) = text else {
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, crate::tr!("GlobalSearchController", "Searching..."), F::Secondary.font(), col);
        return;
    };
    ic.art(ui, "desert-open-results-192-cobalt-lime", Rect::from_center_size(pos2(r.left() + 40.0, r.center().y), Vec2::splat(80.0)));
    let gal = ui.painter().layout(crate::trq!(text).into_owned(), F::Secondary.font(), col, (r.width() - 100.0).max(40.0));
    ui.painter().galley(pos2(r.left() + 96.0, r.center().y - gal.size().y / 2.0), gal, col);
}

/// Title with the matched words in semibold.
fn hl(text: &str, q: &str, size: f32, col: Color32, max_w: f32) -> egui::text::LayoutJob {
    use egui::text::{LayoutJob, TextFormat};
    let mut job = LayoutJob::default();
    let reg = TextFormat { font_id: FontId::proportional(size), color: col, ..Default::default() };
    let bold = TextFormat { font_id: semibold(size), color: col, ..Default::default() };
    let qw = words(q);
    for w in text.split_inclusive(|c: char| !c.is_alphanumeric()) {
        let folded = words(w).pop().unwrap_or_default();
        let n = qw.iter().filter(|x| folded.starts_with(x.as_str())).map(|x| x.chars().count()).max().unwrap_or(0);
        let cut = w.char_indices().nth(n).map_or(w.len(), |c| c.0);
        if n > 0 { job.append(&w[..cut], 0.0, bold.clone()); }
        job.append(&w[if n > 0 { cut } else { 0 }..], 0.0, reg.clone());
    }
    job.wrap = egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    job
}

impl App {
    /// The people for `q`: known ones (with a 1:1 chat first, newest first), then the directory's. Asks the directory when due
    /// (`all`: whatever is known already, else only with fewer than `LIMIT`).
    pub(crate) fn gs_people(&mut self, ctx: &egui::Context, g: &mut Gs, q: &str, all: bool) -> Vec<Person> {
        let mut v: Vec<(usize, Person)> = self.people.iter().filter(|p| hit(&[&p.name, &p.email], q)).map(|p| {
            let chat = self.spaces.iter().position(|s| s.direct && (s.title == p.name || s.participants.iter().any(|x| x.id == p.id)));
            (chat.unwrap_or(usize::MAX), p.clone())
        }).collect();
        v.sort_by_key(|x| x.0);
        let mut v: Vec<Person> = v.into_iter().map(|x| x.1).collect();
        if q.chars().count() >= DIR_MIN && (all || v.len() < LIMIT) {
            if let Some(c) = self.client.as_ref().filter(|_| g.asked.0 != q) {
                let now = ctx.input(|i| i.time);
                let left = g.since + DELAY.as_secs_f64() - now;
                if left > 0.0 { ctx.request_repaint_after(std::time::Duration::from_secs_f64(left)); }
                else { c.req(Req::DirectorySearch(q.to_string())); g.asked = (q.to_string(), now); }
            }
            v = super::new_message::merged_people(&v, &super::new_message::directory_for(q));
        }
        v
    }

    /// The directory search for `q` is due or running.
    pub(crate) fn gs_waiting(&self, ctx: &egui::Context, g: &Gs, q: &str) -> bool {
        self.client.is_some() && q.chars().count() >= DIR_MIN && !super::new_message::directory_done(q) && (g.asked.0 != q || ctx.input(|i| i.time) < g.asked.1 + 15.0)
    }

    pub(crate) fn gs_spaces(&self, q: &str) -> Vec<Space> { self.spaces.iter().filter(|s| !s.hidden && !s.direct && hit(&[&s.title], q)).cloned().collect() }

    fn gs_rows(&mut self, ctx: &egui::Context, g: &mut Gs) -> Vec<Row> {
        let q = g.q.trim().to_string();
        let mut rows = vec![Row::All];
        if g.more.is_none() { rows.extend(address(&q).map(Row::Call)); }
        let people = if g.more == Some(1) { vec![] } else { self.gs_people(ctx, g, &q, g.more == Some(0)) };
        let wait = self.gs_waiting(ctx, g, &q) && (people.len() < LIMIT || g.more == Some(0));
        let spaces = if g.more == Some(0) { vec![] } else { self.gs_spaces(&q) };
        for (i, items) in [people.into_iter().map(Row::Person).collect::<Vec<_>>(), spaces.into_iter().map(Row::Space).collect()].into_iter().enumerate() {
            if g.more.is_some_and(|m| m != i) { continue; }
            rows.push(if g.more == Some(i) { Row::Less(i) } else { Row::Section(i) });
            let n = items.len();
            rows.extend(items.into_iter().take(if g.more == Some(i) { usize::MAX } else { LIMIT }));
            if n > LIMIT && g.more.is_none() { rows.push(Row::More(i)); }
            else if n == 0 { rows.push(if i == 0 && wait { Row::Waiting } else { Row::NoResult(i) }); }
        }
        rows
    }

    /// Picks a result: the chat / space / card, or the full search; `how` 1 = chat, 2 = call, 3 = video call.
    fn gs_pick(&mut self, ctx: &egui::Context, g: &mut Gs, row: &Row, how: u8, now: f64) {
        match row {
            Row::All => { g.full = Some(Full::Messages); g.sel = None; g.focus = true; if self.tab != Tab::Messaging && self.tab != Tab::Teams { self.set_tab(Tab::Messaging); } return; }
            Row::More(k) => { g.more = Some(*k); g.sel = None; return; }
            Row::Less(_) => { g.more = None; g.sel = None; return; }
            Row::Person(p) if how >= 2 => if p.email.is_empty() { self.toast("Calls work in direct spaces", now) } else { self.start_call_with(&p.email, &p.name, now, how == 3) },
            Row::Person(p) => { self.gs_default_list(); if !self.nav_open_chat(p) { Self::contact_card_open(ctx, p); } }
            Row::Call(a) if how == 1 => { let p = Person { email: a.clone(), name: a.clone(), ..Default::default() }; self.open_or_create_direct(&p, now); }
            Row::Call(a) => self.start_call_with(a, a, now, how == 3),
            Row::Space(s) => { self.gs_default_list(); self.open_space(s.id.clone()) }
            _ => return,
        }
        *g = Gs::default();
        ctx.memory_mut(|m| m.surrender_focus(input_id()));
    }

    /// A chosen chat shows in the unfiltered list.
    fn gs_default_list(&mut self) { self.filter = Filter::None; self.list_tab = ListTab::All; self.team_sel = None; if self.tab == Tab::Teams { self.tab = Tab::Messaging; } }

    /// A person's row (avatar, name, presence line); `room` stays free at the right.
    pub(crate) fn gs_person_row(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, p: &Person, q: &str, room: f32) {
        let ctx = ui.ctx().clone();
        let live = self.live_person(p);
        let photo = self.photo_for(&ctx, &live.id, &live.email);
        let sub = self.person_line(&live, super::chrome::now_ms());
        let mut av = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min + Vec2::new(8.0, (r.height() - 32.0) / 2.0), Vec2::splat(32.0))));
        avatar_photo(&mut av, &mut self.icons, t, &live.name, 32.0, false, None, Some(&live.status), photo);
        two_lines(ui, t, r, &live.name, q, &sub, t.text2, r.right() - 12.0 - room);
    }

    /// A space's row (avatar, title, team, activity time).
    pub(crate) fn gs_space_row(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, s: &Space, q: &str) {
        let team = self.teams.iter().find(|x| x.id == s.team).map(|x| x.name.clone());
        let (sub, col) = match &team { Some(n) => (n.clone(), team_color(t, &s.team)), None if s.public => (tr("Public").to_string(), hex(0xACB2D7)), None => (String::new(), t.text2) };
        let bg = Some(team.as_ref().map_or(t.avatar, |_| team_color(t, &s.team).gamma_multiply(0.62)));
        let mut av = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(r.min + Vec2::new(8.0, (r.height() - 32.0) / 2.0), Vec2::splat(32.0))));
        avatar_photo(&mut av, &mut self.icons, t, &s.title, 32.0, !s.direct, bg.filter(|_| !s.direct), None, None);
        let time = if s.last.is_empty() { 0.0 } else { ui.painter().text(pos2(r.right() - 12.0, r.center().y - 8.0), egui::Align2::RIGHT_CENTER, &s.last, F::Small.font(), t.text2).width() + 20.0 };
        two_lines(ui, t, r, &s.title, q, &sub, col, r.right() - 12.0 - time);
    }

    pub(crate) fn global_search_popup(&mut self, ctx: &egui::Context, t: &Th, now: f64) {
        self.search_goto_tick(ctx, now);
        let mut g = get(ctx);
        if !g.on && g.full.is_none() { return; }
        // Discord's Quick Switcher (`header` variant `search: switcher`) instead of the field and its menu.
        if self.quick_switch_on() { return self.quick_switcher(ctx, t, now, g); }
        let start = g.clone();
        let screen = ctx.screen_rect();
        let pill: Rect = ctx.data(|d| d.get_temp(pill_key())).unwrap_or(Rect::from_center_size(pos2(screen.center().x, 18.0), Vec2::new(354.0, 28.0)));
        let field = if pill.height() >= 20.0 { pill } else { Rect::from_min_size(pos2(pill.left(), pill.top()), Vec2::new(pill.width(), 28.0)) };
        let focused = ctx.memory(|m| m.has_focus(input_id()));
        let menu = g.full.is_none() && g.picking.is_none() && g.mods.is_empty() && !g.q.trim().is_empty();
        let rows = if menu { self.gs_rows(ctx, &mut g) } else { vec![] };
        let mut action: Option<(usize, u8)> = None;
        let mut moved = false;
        // Keyboard (before the field sees the keys). The default selection is the first result after the headings.
        let first = (1..rows.len()).find(|&i| rows[i].selectable() && !matches!(rows[i], Row::Less(_))).unwrap_or(0);
        let sel = g.sel.filter(|&i| rows.get(i).is_some_and(Row::selectable)).unwrap_or(first);
        if menu && (focused || g.focus) {
            let step = |d: isize| { let mut i = sel as isize + d; while i >= 0 && (i as usize) < rows.len() { if rows[i as usize].selectable() { return i as usize; } i += d; } sel };
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) { g.sel = Some(step(1)); moved = true; }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) { g.sel = Some(step(-1)); moved = true; }
            let call = ctx.input_mut(|i| if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Enter) { 2 } else if i.consume_key(Modifiers::CTRL, Key::Enter) { 3 } else { 0 });
            if call > 0 { if matches!(rows.get(sel), Some(Row::Person(_) | Row::Call(_))) { action = Some((sel, call)); } }
            else if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) { action = Some((sel, 0)); }
        }
        if (focused || menu) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { return end(ctx); }
        if focused && g.q.is_empty() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Backspace)) {
            match g.picking.take() { Some((_, kept)) => g.q = kept, None => { g.mods.pop(); } }
            g.sel = None;
        }

        // The field, drawn over the header's pill.
        let before = g.q.clone();
        let mut lost = false;
        egui::Area::new(egui::Id::new("gs-field-area")).fixed_pos(field.min).order(egui::Order::Middle).show(ctx, |ui| {
            ui.allocate_exact_size(field.size(), Sense::hover());
            let p = ui.painter().clone();
            p.rect_filled(field, 14.0, t.c(C::SearchField));
            p.rect_stroke(field, 14.0, Stroke::new(1.0_f32, t.accent), egui::StrokeKind::Inside);
            self.icons.paint(ui, "search-regular", Rect::from_center_size(field.left_center() + Vec2::new(24.0, 0.0), Vec2::splat(16.0)), t.at(tok!("globalHeader-textfield-searchIcon")));
            let mut x = field.left() + 40.0;
            let mut remove = None;
            for (i, m) in g.mods.iter().enumerate() {
                x = chip(ui, &format!("{} {}", crate::tr!("SearchModifierInputWidget", m.kind.label()), m.label), x, field, Some((&mut remove, i)));
            }
            if let Some((k, _)) = &g.picking { x = chip(ui, &crate::tr!("SearchModifierInputWidget", k.label()), x, field, None); }
            if let Some(i) = remove { g.mods.remove(i); g.sel = None; }
            let clear = !g.q.is_empty() || !g.mods.is_empty() || g.full.is_some();
            let room = field.right() - x - if clear { 30.0 } else { 12.0 };
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(x, field.top()), pos2(x + room, field.bottom()))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let hint = if g.mods.is_empty() && g.picking.is_none() { tr("Search, meet, and call") } else { "" };
            let r = c.add(egui::TextEdit::singleline(&mut g.q).id(input_id()).hint_text(RichText::new(hint).color(t.text2).size(14.5)).font(F::BodyLarge.font()).frame(false).margin(Vec2::ZERO).desired_width(room));
            if std::mem::take(&mut g.focus) { r.request_focus(); }
            lost = r.lost_focus();
            if clear {
                let xr = Rect::from_center_size(pos2(field.right() - 17.0, field.center().y), Vec2::splat(20.0));
                let xresp = ui.interact(xr, egui::Id::new("gs-close"), Sense::click());
                if xresp.hovered() { p.circle_filled(xr.center(), 10.0, t.ink_a(0.12)); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                self.icons.paint(ui, "cancel_16", Rect::from_center_size(xr.center(), Vec2::splat(14.0)), t.text1);
                if xresp.on_hover_text(crate::trq!("Clear search")).clicked() { g = Gs { on: true, focus: true, ..Default::default() }; }
            }
        });
        if g.q != before {
            g.since = now; g.sel = None; g.more = None;
            // Discord's search (`search: side`) takes its filters in the chat header's box, not here.
            if g.picking.is_none() && !self.chat_search_side() {
                if let Some((k, kept, rest)) = typed_modifier(&g.q) {
                    g.picking = Some((k, kept)); g.q = rest;
                }
            }
        }
        // A modifier turns the full search on; without text and modifiers it is off.
        if (!g.mods.is_empty() || g.picking.is_some()) && g.full.is_none() { g.full = Some(Full::Messages); if self.tab != Tab::Messaging && self.tab != Tab::Teams { self.set_tab(Tab::Messaging); } }
        if g.q.trim().is_empty() && g.mods.is_empty() && g.picking.is_none() { g.full = None; if lost { g.on = false; } }

        // The result menu.
        let w = MENU.x.min(screen.width() - 16.0);
        let x = if pill.height() >= 20.0 { (screen.width() - w) / 2.0 - 50.0 } else { (screen.width() - w) / 2.0 };
        let y = (field.bottom() + 12.6).max(45.0);
        let h = MENU.y.min((screen.height() - y - 4.0).max(200.0));
        let outer = Rect::from_min_size(pos2((screen.left() + x).max(screen.left() + 8.0), screen.top() + y), Vec2::new(w, h));
        if menu && g.full.is_none() {
            let hover_moves = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);
            let q = g.q.trim().to_string();
            egui::Area::new(egui::Id::new("global-search-area")).fixed_pos(outer.min).order(egui::Order::Foreground).show(ctx, |ui| {
                ui.allocate_exact_size(outer.size(), Sense::hover());
                let light = super::menu::light(t);
                let (bg, border) = if light { (Color32::WHITE, alpha(Color32::BLACK, 0.2)) } else { (hex(0x000000), alpha(Color32::WHITE, 0.2)) };
                let p = ui.painter().clone();
                p.add(egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if light { 50 } else { 170 }) }.as_shape(outer, 8.0));
                p.rect_filled(outer, 8.0, bg);
                p.rect_stroke(outer, 8.0, Stroke::new(2.0_f32, border), egui::StrokeKind::Inside);
                let body = outer.shrink2(Vec2::new(2.0, 8.0));
                let mut lst = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
                lst.set_clip_rect(body.intersect(ui.clip_rect()));
                crate::ui::widgets::vscroll().id_salt("gs-scroll").auto_shrink([false; 2]).show(&mut lst, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (i, row) in rows.iter().enumerate() {
                        let (full, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row.height()), Sense::hover());
                        let r = full.shrink2(Vec2::new(8.0, 0.0));
                        let resp = ui.interact(r, ui.id().with(("gs-row", i)), if row.selectable() { Sense::click() } else { Sense::hover() });
                        let on = row.selectable() && (sel == i && g.sel.is_none_or(|s| s == i) || resp.hovered());
                        if row.selectable() {
                            if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); if hover_moves { g.sel = Some(i); } }
                            if on { ui.painter().rect_filled(r, r.height() / 2.0, t.ink_a(0.05)); }
                            if moved && g.sel == Some(i) { ui.scroll_to_rect(r, None); }
                            if resp.clicked() { action = Some((i, 0)); }
                        }
                        // Round S buttons (28 pt) on the hovered / selected row: chat (an address only), call, video call.
                        let btns: &[(&str, u8, &str)] = match row {
                            Row::Person(p) if on && self.person_callable(p) => &[("handset-bold", 2, "Call"), ("video-bold", 3, "Video call")],
                            Row::Call(a) if on && !self.person_callable(&Person { email: a.clone(), ..Default::default() }) => &[("chat-bold", 1, "Chat")],
                            Row::Call(_) if on => &[("chat-bold", 1, "Chat"), ("handset-bold", 2, "Call"), ("video-bold", 3, "Video call")],
                            _ => &[],
                        };
                        let room = btns.len() as f32 * 36.0;
                        match row {
                            Row::All => {
                                self.icons.paint(ui, "search_12", Rect::from_center_size(pos2(r.left() + 16.0, r.center().y), Vec2::splat(16.0)), t.text1);
                                let label = crate::trq!("Search messages, files, and more for '%1'", q);
                                super::chrome::fit_text(ui.painter(), r.left() + 32.0, r.center().y, &label, F::Secondary.font(), t.text1, r.width() - 80.0);
                                let c = pos2(r.right() - 22.0, r.center().y);
                                ui.painter().circle_filled(c, 14.0, t.at(tok!("button-primary-background")));
                                self.icons.paint(ui, "arrow-right-bold", Rect::from_center_size(c, Vec2::splat(16.0)), t.at(tok!("button-primary-text")));
                            }
                            Row::Call(a) => { super::chrome::fit_text(ui.painter(), r.left() + 18.0, r.center().y, a, F::BodyLarge.font(), t.text1, r.width() - 30.0 - room); }
                            Row::Section(k) => { ui.painter().text(pos2(r.left() + 4.0, r.center().y), egui::Align2::LEFT_CENTER, tr(NAMES[*k]), F::Secondary.font(), t.text2); }
                            Row::More(_) => { ui.painter().text(pos2(r.left() + 4.0, r.center().y), egui::Align2::LEFT_CENTER, tr("Show more"), F::Body.font(), t.link); }
                            Row::Less(k) => {
                                ui.painter().text(pos2(r.left() + 4.0, r.center().y), egui::Align2::LEFT_CENTER, tr(NAMES[*k]), F::Secondary.font(), t.text2);
                                ui.painter().text(pos2(r.right() - 4.0, r.center().y), egui::Align2::RIGHT_CENTER, tr("Show less"), F::Body.font(), t.link);
                            }
                            Row::Waiting => paint_note(ui, &mut self.icons, r, None, t.text2),
                            Row::NoResult(k) => paint_note(ui, &mut self.icons, r, Some(NONE[*k]), t.text2),
                            Row::Person(p) => self.gs_person_row(ui, t, r, p, &q, room),
                            Row::Space(s) => self.gs_space_row(ui, t, r, s, &q),
                        }
                        for (k, (icon, how, tip)) in btns.iter().enumerate() {
                            // Message style = button-message-fill-background, Join style = button-join-fill-background (the same in MomentumDark and
                            // MomentumDefault): normal / hovered / pressed.
                            let fill = if *how == 1 { [hex(0x1170CF), hex(0x0353A8), hex(0x063A75)] } else { [hex(0x1D805F), hex(0x185E46), hex(0x134231)] };
                            let br = Rect::from_center_size(pos2(r.right() - 12.0 - 14.0 - (btns.len() - 1 - k) as f32 * 36.0, r.center().y), Vec2::splat(28.0));
                            let b = ui.interact(br, ui.id().with(("gs-btn", i, how)), Sense::click());
                            if b.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                            ui.painter().circle_filled(br.center(), 14.0, if b.is_pointer_button_down_on() { fill[2] } else if b.hovered() { fill[1] } else { fill[0] });
                            self.icons.paint(ui, icon, Rect::from_center_size(br.center(), Vec2::splat(16.0)), Color32::WHITE);
                            if b.on_hover_text(tr(tip)).clicked() { action = Some((i, *how)); }
                        }
                    }
                });
            });
            // A press outside ends the search (the field keeps it).
            if let Some(pt) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
                if !outer.expand(2.0).contains(pt) && !field.contains(pt) && !super::menu::menu_is_open(ctx, "contact-more") { return end(ctx); }
            }
        }
        if let Some((i, how)) = action { if let Some(row) = rows.get(i).cloned() { self.gs_pick(ctx, &mut g, &row, how, now); } }
        // Discord's search (`search: side`): the full search runs in the results panel beside the chat, not in the list.
        if g.full.is_some() && g.picking.is_none() && self.chat_search_side() {
            let (q, mods) = (g.q.trim().to_string(), g.mods.clone());
            end(ctx);
            return self.chat_search_take(ctx, &q, &mods);
        }
        // One more frame only when the state changed; input, the text cursor and arriving data wake it otherwise.
        if g != start { ctx.request_repaint(); }
        set(ctx, g);
    }
}

/// Title (with the match) over a second line; the title alone is centred.
fn two_lines(ui: &egui::Ui, t: &Th, r: Rect, title: &str, q: &str, sub: &str, sub_col: Color32, right: f32) {
    let tx = r.left() + 50.0;
    let lay = ui.painter().layout_job(hl(title, q, 15.0, t.text1, right - tx));
    ui.painter().galley(pos2(tx, if sub.is_empty() { r.center().y - lay.size().y / 2.0 } else { r.center().y - 17.0 }), lay, t.text1);
    if !sub.is_empty() { super::chrome::fit_text(ui.painter(), tx, r.center().y + 10.0, sub, F::Secondary.font(), sub_col, right - tx); }
}

/// A modifier in the field (wx-ghSearchModifier: gray-05 with black text); a click removes it. Returns where the next thing starts.
fn chip(ui: &mut egui::Ui, text: &str, x: f32, field: Rect, remove: Option<(&mut Option<usize>, usize)>) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), F::Secondary.font(), Color32::BLACK);
    job.wrap = egui::text::TextWrapping { max_width: 130.0, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let gal = ui.painter().layout_job(job);
    let r = Rect::from_min_size(pos2(x, field.center().y - 10.0), Vec2::new(gal.size().x + 12.0, 20.0));
    if r.right() > field.right() - 60.0 { return x; }
    ui.painter().rect_filled(r, 4.0, hex(0xF7F7F7));
    ui.painter().galley(pos2(r.left() + 6.0, r.center().y - gal.size().y / 2.0), gal, Color32::BLACK);
    if let Some((out, i)) = remove {
        let resp = ui.interact(r, egui::Id::new(("gs-chip", i)), Sense::click());
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if resp.on_hover_text(crate::trq!("Remove")).clicked() { *out = Some(i); }
    }
    r.right() + 6.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_match_from_their_start() {
        assert!(hit(&["Jonas Weber", "jonas@example.com"], "web"));
        assert!(hit(&["Jonas Weber"], "we jo"));
        assert!(hit(&["Zoë Roth"], "zoe"));
        assert!(hit(&["Jonas Weber", "jw@contoso.example"], "contoso"));
        assert!(!hit(&["Jonas Weber"], "eber"), "not the middle of a word");
        assert!(!hit(&["Jonas Weber"], "jonas x"));
        assert!(!hit(&["Jonas Weber"], " . "), "nothing to look for");
    }

    #[test]
    fn modifiers_are_recognised_as_words() {
        assert_eq!(typed_modifier("from:"), Some((Kind::From, "".into(), "".into())));
        assert_eq!(typed_modifier("budget In: mark"), Some((Kind::In, "budget".into(), "mark".into())));
        assert_eq!(typed_modifier("within: x"), None);
        assert_eq!(typed_modifier("Grüße from"), None);
    }

    #[test]
    fn an_address_is_a_row_of_its_own() {
        assert_eq!(address("a@example.com").as_deref(), Some("a@example.com"));
        for q in ["a@example", "@example.com", "a b@example.com", "a@b@c.de", "name"] { assert_eq!(address(q), None, "{q}"); }
    }

    #[test]
    fn matches_are_marked() {
        let j = hl("Jonas Weber", "we", 15.0, Color32::WHITE, 100.0);
        let bold: Vec<&str> = j.sections.iter().filter(|s| s.format.font_id == semibold(15.0)).map(|s| &j.text[s.byte_range.clone()]).collect();
        assert_eq!((j.text.as_str(), bold), ("Jonas Weber", vec!["We"]));
    }
}
