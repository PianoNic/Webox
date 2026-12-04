//! Discord's Quick Switcher, for layouts with the `header` variant `search: switcher` (WebCord and the Discord theme): what
//! opens the search (the list's "Find or start a conversation", Ctrl+F without an open chat, Ctrl+K) shows a centred modal
//! over the dimmed window instead of the header's search field and its result menu.
//!
//! The modal (570 pt, `dialog.*` colours and corners): a large field "Where would you like to go?", the results, and a muted
//! hint line in a footer strip. Without text it lists the recent conversations; with text the matching conversations, then
//! the matching people (the known ones, then the directory's, as the search field finds them) and a typed e-mail address.
//! Up / Down choose, Enter (or a click) opens: a conversation, a person's 1:1 (started when there is none). Esc, a click on
//! the dimmed window or opening something closes it. The state is the global search's (ui/global_search.rs).
use crate::*;
use crate::ui::layout::Component;
use crate::ui::theme::values::{C, L};
use super::global_search::{self as gs, Gs};

/// The modal's width, the field's height, a result row's height and the most rows shown without scrolling.
pub(crate) const W: f32 = 570.0;
const FIELD_H: f32 = 56.0;
const ROW_H: f32 = 40.0;
const ROWS_SHOWN: usize = 9;
const PAD: f32 = 16.0;
const FOOTER_H: f32 = 40.0;
/// Results at most.
const MAX: usize = 20;

/// A result.
#[derive(Clone, Debug)]
pub(crate) enum Hit { Space(Space), Person(Person) }

/// The results for `q` from the conversations (in list order) and the people found: without text the recent conversations;
/// with text the matching conversations, then the people who have no 1:1 among them.
pub(crate) fn hits(spaces: &[Space], people: Vec<Person>, q: &str) -> Vec<Hit> {
    let q = q.trim();
    let shown = spaces.iter().filter(|s| !s.hidden);
    if q.is_empty() { return shown.take(10).cloned().map(Hit::Space).collect(); }
    let mut v: Vec<Hit> = shown.filter(|s| gs::hit(&[&s.title], q)).take(MAX).cloned().map(Hit::Space).collect();
    let direct = |p: &Person| v.iter().any(|h| matches!(h, Hit::Space(s) if s.direct && (s.title == p.name
        || s.participants.iter().any(|x| (!p.id.is_empty() && x.id == p.id) || (!p.email.is_empty() && x.email.eq_ignore_ascii_case(&p.email))))));
    let people: Vec<Hit> = people.into_iter().filter(|p| !direct(p)).map(Hit::Person).collect();
    v.extend(people);
    if let Some(a) = gs::address(q) {
        if !v.iter().any(|h| matches!(h, Hit::Person(p) if p.email.eq_ignore_ascii_case(&a))) { v.push(Hit::Person(Person { email: a.clone(), name: a, ..Default::default() })); }
    }
    v.truncate(MAX);
    v
}

/// The modal for `n` results in `screen`: centred across, its top a fixed distance above the middle so it does not jump as
/// the results change.
pub(crate) fn card_rect(screen: Rect, n: usize) -> Rect {
    let w = W.min(screen.width() - 32.0);
    let list = (n.clamp(1, ROWS_SHOWN) as f32) * ROW_H;
    let h = (PAD + FIELD_H + 12.0 + list + PAD + FOOTER_H).min(screen.height() - 32.0);
    let top = (screen.center().y - 220.0).max(screen.top() + 16.0).min(screen.bottom() - 16.0 - h);
    Rect::from_min_size(pos2(screen.center().x - w / 2.0, top), Vec2::new(w, h))
}

/// The selection after a key: Down / Up move by `d` and wrap around; `None` = the first.
pub(crate) fn step(sel: Option<usize>, d: isize, n: usize) -> Option<usize> {
    if n == 0 { return None; }
    let at = sel.unwrap_or(0).min(n - 1) as isize;
    Some((at + d).rem_euclid(n as isize) as usize)
}

impl App {
    /// The layout asks for Discord's Quick Switcher (`header` variant `search: switcher`).
    pub(crate) fn quick_switch_on(&self) -> bool { self.layout.variant(Component::Header, "search") == "switcher" }

    /// Ctrl+K opens the switcher (before the composer would take it for a link), as in Discord.
    pub(crate) fn quick_switch_keys(&mut self, ctx: &egui::Context) {
        if !self.quick_switch_on() || self.need_login { return; }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::K)) {
            if gs::get(ctx).on { gs::close(ctx) } else { gs::open(ctx) }
        }
    }

    /// The switcher while the search is on (instead of the header's field and menu).
    pub(crate) fn quick_switcher(&mut self, ctx: &egui::Context, t: &Th, now: f64, mut g: Gs) {
        let start = g.clone();
        let q = g.q.trim().to_string();
        let people = if q.is_empty() { vec![] } else { self.gs_people(ctx, &mut g, &q, false) };
        let list = hits(&self.visible(), people, &q);
        let waiting = !q.is_empty() && self.gs_waiting(ctx, &g, &q);
        let focused = ctx.memory(|m| m.has_focus(gs::input_id()));
        let mut open: Option<usize> = None;
        let mut moved = false;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) { g.sel = step(g.sel, 1, list.len()); moved = true; }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) { g.sel = step(g.sel, -1, list.len()); moved = true; }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) && !list.is_empty() { open = Some(g.sel.unwrap_or(0).min(list.len() - 1)); }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) { return gs::close(ctx); }

        let screen = ctx.screen_rect();
        let card = card_rect(screen, list.len());
        let mut close = false;
        egui::Area::new(egui::Id::new("quick-switch-dim")).fixed_pos(screen.min).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.painter().rect_filled(screen, 0.0, t.c(C::DialogBackdrop));
            if ui.allocate_rect(screen, Sense::click()).clicked() { close = true; }
        });
        let before = g.q.clone();
        let hover_moves = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);
        egui::Area::new(egui::Id::new("quick-switch")).fixed_pos(card.min).order(egui::Order::Tooltip).show(ctx, |ui| {
            ui.allocate_exact_size(card.size(), Sense::click()); // a click on the card stays on it
            let p = ui.painter().clone();
            let radius = L::DialogRadius.get();
            p.add(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 90 }) }.as_shape(card, radius));
            p.rect_filled(card, radius, t.c(C::DialogBackground));
            // The field.
            let field = Rect::from_min_size(card.min + Vec2::splat(PAD), Vec2::new(card.width() - 2.0 * PAD, FIELD_H));
            p.rect_filled(field, 4.0, t.c(C::DialogInput));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(field.shrink2(Vec2::new(16.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let r = c.add(egui::TextEdit::singleline(&mut g.q).id(gs::input_id()).frame(false).margin(Vec2::ZERO).desired_width(field.width() - 32.0)
                .font(FontId::proportional(20.0)).text_color(t.c(C::DialogInputText))
                .hint_text(RichText::new(tr("Where would you like to go?")).size(20.0).color(t.text2)));
            if std::mem::take(&mut g.focus) || !focused && !r.has_focus() { r.request_focus(); }
            // The results.
            let body = Rect::from_min_max(pos2(card.left() + PAD, field.bottom() + 12.0), pos2(card.right() - PAD, card.bottom() - PAD - FOOTER_H));
            let mut lst = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
            lst.set_clip_rect(body.intersect(ui.clip_rect()));
            if list.is_empty() {
                let text = if waiting { crate::tr!("GlobalSearchController", "Searching...").into_owned() } else { tr("No results").to_string() };
                p.text(pos2(body.left() + 8.0, body.top() + ROW_H / 2.0), egui::Align2::LEFT_CENTER, text, F::Body.font(), t.text2);
            }
            crate::ui::widgets::vscroll().id_salt("quick-switch-rows").auto_shrink([false; 2]).show(&mut lst, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (i, h) in list.iter().enumerate() {
                    let (rr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::hover());
                    let resp = ui.interact(rr, egui::Id::new(("quick-switch-row", i)), Sense::click());
                    if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); if hover_moves { g.sel = Some(i); } }
                    let on = g.sel.unwrap_or(0) == i;
                    if on { ui.painter().rect_filled(rr, 4.0, t.selected); } else if resp.hovered() { ui.painter().rect_filled(rr, 4.0, t.hover); }
                    if on && moved { ui.scroll_to_rect(rr, None); }
                    if resp.clicked() { open = Some(i); }
                    self.quick_switch_row(ui, t, rr, h, on);
                }
            });
            // The footer with the hint.
            let foot = Rect::from_min_max(pos2(card.left(), card.bottom() - FOOTER_H), card.max);
            p.rect_filled(foot, egui::CornerRadius { nw: 0, ne: 0, sw: radius.round() as u8, se: radius.round() as u8 }, t.c(C::DialogFooter));
            super::chrome::fit_text(&p, foot.left() + PAD, foot.center().y, tr("Find a conversation or a person. Up and Down choose, Enter opens, Esc closes."),
                F::Small.font(), t.text2, foot.width() - 2.0 * PAD);
        });
        if g.q != before { gs::typed(&mut g, now); }
        if close { return gs::close(ctx); }
        if let Some(h) = open.and_then(|i| list.get(i)).cloned() {
            gs::close(ctx);
            self.filter = Filter::None; self.list_tab = ListTab::All; self.team_sel = None;
            if self.tab != Tab::Messaging { self.set_tab(Tab::Messaging); }
            match h {
                Hit::Space(s) => self.open_space(s.id),
                Hit::Person(p) => { self.open_or_create_direct(&p, now); }
            }
            return;
        }
        if g != start { ctx.request_repaint(); }
        gs::set(ctx, g);
    }

    /// A result row: the picture (a group space: its icon), the name, and muted at the right the team or the e-mail address.
    fn quick_switch_row(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, h: &Hit, on: bool) {
        let ctx = ui.ctx().clone();
        let y = r.center().y;
        let av_rect = Rect::from_center_size(pos2(r.left() + 22.0, y), Vec2::splat(24.0));
        let (name, sub) = match h {
            Hit::Space(s) if s.direct => {
                let p = self.direct_person(s);
                let ph = p.as_ref().and_then(|p| self.photo_for(&ctx, &p.id, &p.email));
                let status = p.as_ref().map(|p| self.live_person(p).status);
                let mut av = ui.new_child(egui::UiBuilder::new().max_rect(av_rect));
                avatar_photo(&mut av, &mut self.icons, t, &s.title, 24.0, false, None, status.as_deref(), ph);
                (s.title.clone(), String::new())
            }
            Hit::Space(s) => {
                self.icons.paint(ui, "number-regular", Rect::from_center_size(av_rect.center(), Vec2::splat(18.0)), t.text2);
                (s.title.clone(), self.teams.iter().find(|x| !s.team.is_empty() && x.id == s.team).map(|x| x.name.clone()).unwrap_or_default())
            }
            Hit::Person(p) => {
                let ph = self.photo_for(&ctx, &p.id, &p.email);
                let mut av = ui.new_child(egui::UiBuilder::new().max_rect(av_rect));
                avatar_photo(&mut av, &mut self.icons, t, &p.name, 24.0, false, None, None, ph);
                (p.name.clone(), p.email.clone())
            }
        };
        // The muted line at the right (at most 200 pt), the name in what is left.
        let mut job = egui::text::LayoutJob::simple_singleline(sub, F::Small.font(), t.text2);
        job.wrap = egui::text::TextWrapping::truncate_at_width(200.0);
        let gal = ui.painter().layout_job(job);
        let sub_w = gal.size().x;
        ui.painter().galley(pos2(r.right() - 12.0 - sub_w, y - gal.size().y / 2.0), gal, t.text2);
        let x = r.left() + 44.0;
        super::chrome::fit_text(ui.painter(), x, y, &name, F::Body.semibold(), if on { t.text1 } else { t.text2 }, r.right() - 12.0 - sub_w - 12.0 - x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sp(id: &str, title: &str, direct: bool) -> Space { Space { id: id.into(), title: title.into(), direct, ..Default::default() } }
    fn person(name: &str, email: &str) -> Person { Person { name: name.into(), email: email.into(), ..Default::default() } }
    fn names(h: &[Hit]) -> Vec<String> { h.iter().map(|x| match x { Hit::Space(s) => format!("s:{}", s.title), Hit::Person(p) => format!("p:{}", p.name) }).collect() }

    #[test]
    fn without_text_the_recent_conversations_show() {
        let spaces: Vec<Space> = (0..15).map(|i| sp(&format!("s{i}"), &format!("Space {i}"), false)).collect();
        let h = hits(&spaces, vec![], "  ");
        assert_eq!(h.len(), 10);
        assert_eq!(names(&h)[0], "s:Space 0", "in list order");
        let hidden = vec![Space { hidden: true, ..sp("h", "Hidden", false) }];
        assert!(hits(&hidden, vec![], "").is_empty());
    }

    #[test]
    fn conversations_come_before_people_without_a_chat() {
        let spaces = vec![sp("s1", "Jonas Weber", true), sp("s2", "Development", false), sp("s3", "Jo's team", false)];
        let people = vec![person("Jonas Weber", "jonas@example.com"), person("Joana Roth", "joana@example.com")];
        let h = hits(&spaces, people, "jo");
        assert_eq!(names(&h), ["s:Jonas Weber", "s:Jo's team", "p:Joana Roth"],
            "Jonas has a chat, so he shows once");
        let h = hits(&spaces, vec![], "new@example.com");
        assert_eq!(names(&h), ["p:new@example.com"], "an address starts a chat");
    }

    #[test]
    fn the_modal_is_centred_and_keeps_its_top() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1280.0, 800.0));
        let a = card_rect(screen, 2);
        let b = card_rect(screen, 9);
        assert_eq!((a.width(), a.center().x), (W, 640.0));
        assert_eq!(a.top(), b.top(), "the top stays as the results change");
        assert!(b.height() > a.height());
        assert_eq!(card_rect(screen, 40).height(), b.height(), "more rows scroll");
        let small = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(500.0, 300.0));
        let c = card_rect(small, 9);
        assert!(small.contains_rect(c) && c.width() == 468.0);
    }

    #[test]
    fn up_and_down_wrap_around() {
        assert_eq!(step(None, 1, 3), Some(1));
        assert_eq!(step(Some(2), 1, 3), Some(0));
        assert_eq!(step(None, -1, 3), Some(2));
        assert_eq!(step(Some(5), 0, 3), Some(2));
        assert_eq!(step(Some(1), 1, 0), None);
    }
}
