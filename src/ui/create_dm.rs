//! Discord's way of starting a conversation, for theme packages with `"popups": "flat"` (WebCord, Discord), in place of the
//! "Create a space" pane (create_space.rs), which these themes never show:
//!
//! - "Select Friends": the + next to "Direct messages" (and every other "Create a space" action, `space.new`) opens a popout
//!   under what was clicked, `W` wide on the `popout.background` surface: a bold title and a muted line, a search field that
//!   turns the chosen people into removable chips, a list of people (recent direct chats first, then the contacts, then the
//!   directory's answer for what is typed; an e-mail address can be added as it is), each row with its picture and presence,
//!   name, e-mail and a check box, and a full-width "Create DM" button that waits for someone to be chosen. One person opens
//!   (or creates) the direct chat; several create a space with them, named in the "Group name" field that shows up for two or
//!   more (empty: their first names, "Anna, Ben, Chris", as Discord names group DMs), with "Make public" beside it (Webex
//!   only; explained in its tooltip). Esc or a click outside closes it, Enter creates.
//! - "Create a space": the server bar's + opens a dialog in the footer look (Discord's "Create a server") with the name field
//!   and Back / Create; from a team's page the space goes into that team.
use crate::*;
use super::menu::{self, Button};

/// The popout's width and padding, the search field's chips, the list rows, the footer's button (pt).
const W: f32 = 440.0;
const PAD: f32 = 16.0;
const CHIP_H: f32 = 24.0;
const CHIP_GAP: f32 = 4.0;
const FIELD_PAD: f32 = 5.0;
const ROW_H: f32 = 40.0;
const ROW_PITCH: f32 = 42.0;
const MAX_ROWS: usize = 5;
const NAME_H: f32 = 40.0;
const CHECK_H: f32 = 24.0;
const BUTTON_H: f32 = 38.0;
/// The text field after the chips keeps at least this much room on their last line.
const TEXT_MIN: f32 = 120.0;
/// Seconds without typing before the directory is asked.
const DEBOUNCE: f64 = 0.3;

/// The open popout (egui memory).
#[derive(Clone)]
struct Pop { anchor: Rect, query: String, picked: Vec<Person>, name: String, public: bool, asked: String, typed: f64, focus: bool, sel: Option<usize> }
impl Default for Pop {
    fn default() -> Self {
        Pop { anchor: Rect::NOTHING, query: String::new(), picked: vec![], name: String::new(), public: false, asked: String::new(), typed: 0.0, focus: false, sel: None }
    }
}

/// The open "Create a space" dialog.
#[derive(Clone, Default)]
struct Srv { name: String, team: Option<String>, focus: bool }

fn pop_key() -> egui::Id { egui::Id::new("create-dm-popout") }
fn srv_key() -> egui::Id { egui::Id::new("create-space-modal") }
const SRV: &str = "create-space-modal";

/// Whether these popups replace the "Create a space" pane: a theme package with `"popups": "flat"`.
pub(crate) fn on() -> bool { super::look::get().popups_flat }
pub(crate) fn is_open(ctx: &egui::Context) -> bool { ctx.data(|d| d.get_temp::<Pop>(pop_key()).is_some()) }

/// What "Create DM" does with the chosen people.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Plan { Nothing, Direct(String), Group { title: String, who: Vec<String> } }

fn who_of(p: &Person) -> String { if p.id.is_empty() { p.email.clone() } else { p.id.clone() } }
fn same(a: &Person, b: &Person) -> bool { (!a.id.is_empty() && a.id == b.id) || (!a.email.is_empty() && a.email.eq_ignore_ascii_case(&b.email)) }

/// One person: their direct chat. Several: a space with them, named `name` or, left empty, by [`default_name`].
pub(crate) fn plan(picked: &[Person], name: &str) -> Plan {
    match picked {
        [] => Plan::Nothing,
        [p] => Plan::Direct(who_of(p)),
        _ => {
            let title = match name.trim() { "" => default_name(picked), n => n.to_string() };
            Plan::Group { title, who: picked.iter().map(who_of).collect() }
        }
    }
}

/// The people's first names joined ("Anna, Ben, Chris"); someone known only by address by the part before the @.
pub(crate) fn default_name(people: &[Person]) -> String {
    people.iter().map(|p| match p.name.split_whitespace().next() {
        Some(first) if !p.name.contains('@') => first.to_string(),
        _ => { let s = if p.name.is_empty() { &p.email } else { &p.name }; s.split('@').next().unwrap_or(s).to_string() }
    }).collect::<Vec<_>>().join(", ")
}

/// `q` as a person to add by address, when it looks like one.
pub(crate) fn email_entry(q: &str) -> Option<Person> {
    let q = q.trim();
    let (user, host) = q.split_once('@')?;
    let ok = !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !q.contains(char::is_whitespace);
    ok.then(|| Person { name: q.to_string(), email: q.to_string(), ..Default::default() })
}

/// The list for query `q`: recent direct chats first, then contacts, then the directory's answer, then the chosen people the
/// others don't have; each person once (same id or e-mail), never `me`, only those whose name or e-mail contains `q`. An
/// address nobody in the list has comes last, to be added as it is.
pub(crate) fn candidates(recent: &[Person], contacts: &[Person], dir: &[Person], picked: &[Person], q: &str, me: &Person) -> Vec<Person> {
    let ql = q.trim().to_lowercase();
    let mut v: Vec<Person> = vec![];
    for p in recent.iter().chain(contacts).chain(dir).chain(picked) {
        if same(p, me) || v.iter().any(|x| same(x, p)) { continue; }
        if ql.is_empty() || p.name.to_lowercase().contains(&ql) || p.email.to_lowercase().contains(&ql) { v.push(p.clone()); }
        if v.len() >= 200 { break; }
    }
    if let Some(e) = email_entry(q) { if !v.iter().any(|x| same(x, &e)) && !same(&e, me) { v.push(e); } }
    v
}

/// Where the popout of `size` goes: under `anchor` with a gap of 8, its left edge on the anchor's; above it when there is no
/// room below; always 8 inside `screen`.
pub(crate) fn place(anchor: Rect, size: Vec2, screen: Rect) -> Rect {
    const GAP: f32 = 8.0;
    let x = anchor.left().min(screen.right() - GAP - size.x).max(screen.left() + GAP);
    let y = if anchor.bottom() + GAP + size.y <= screen.bottom() - GAP { anchor.bottom() + GAP }
        else if anchor.top() - GAP - size.y >= screen.top() + GAP { anchor.top() - GAP - size.y }
        else { (screen.bottom() - GAP - size.y).max(screen.top() + GAP) };
    Rect::from_min_size(pos2(x, y), size)
}

/// Chips of these widths in a field `inner_w` wide: their offsets, where the text field starts, and the number of lines.
pub(crate) fn chip_flow(widths: &[f32], inner_w: f32) -> (Vec<Vec2>, Vec2, usize) {
    let (mut x, mut y) = (0.0_f32, 0.0_f32);
    let mut at = vec![];
    for &w in widths {
        let w = w.min(inner_w);
        if x > 0.0 && x + w > inner_w { x = 0.0; y += CHIP_H + CHIP_GAP; }
        at.push(Vec2::new(x, y));
        x += w + CHIP_GAP;
    }
    if x > 0.0 && x + TEXT_MIN > inner_w { x = 0.0; y += CHIP_H + CHIP_GAP; }
    (at, Vec2::new(x, y), (y / (CHIP_H + CHIP_GAP)).round() as usize + 1)
}

/// The popout's height: header, search field of `lines` lines, `rows` list rows (at least one, at most five), the group
/// section for two or more people, the footer.
pub(crate) fn height(lines: usize, rows: usize, group: bool) -> f32 {
    let field = lines as f32 * CHIP_H + (lines as f32 - 1.0) * CHIP_GAP + 2.0 * FIELD_PAD;
    let list = rows.clamp(1, MAX_ROWS) as f32 * ROW_PITCH + 8.0;
    PAD + 24.0 + 4.0 + 16.0 + 16.0 + field + 8.0 + list + if group { 8.0 + NAME_H + 8.0 + CHECK_H } else { 0.0 } + 8.0 + 1.0 + PAD + BUTTON_H + PAD
}

impl App {
    /// `space.new` (the + next to "Direct messages", Ctrl+Shift+N): "Select Friends" under what was clicked in the flat look
    /// (a second click closes it), else the "Create a space" pane.
    pub(crate) fn create_space_act(&mut self, ctx: &egui::Context) {
        if !on() { self.set_tab(Tab::Messaging); self.new_space = Some(String::new()); return; }
        if is_open(ctx) { ctx.data_mut(|d| d.remove::<Pop>(pop_key())); return; }
        let anchor = super::user_popout::click_anchor(ctx);
        ctx.data_mut(|d| d.insert_temp(pop_key(), Pop { anchor, focus: true, ..Default::default() }));
    }

    /// The server bar's + (and "Create a space for this team" in the flat look): the "Create a space" dialog; other looks
    /// keep the pane.
    pub(crate) fn create_server_open(&mut self, ctx: &egui::Context, team: Option<String>) {
        if !on() { return match team { Some(tm) => self.create_space_in_team(ctx, &tm), None => self.create_space_act(ctx) }; }
        ctx.data_mut(|d| { d.remove::<Pop>(pop_key()); d.insert_temp(srv_key(), Srv { team, focus: true, ..Default::default() }); });
    }

    /// The popout and the dialog while open (once per frame, over everything).
    pub(crate) fn create_dm_frame(&mut self, ctx: &egui::Context, t: &Th, now: f64) {
        self.create_dm_shot(ctx);
        if let Some(s) = ctx.data(|d| d.get_temp::<Srv>(srv_key())) { self.create_space_modal(ctx, t, s, now); }
        if let Some(p) = ctx.data(|d| d.get_temp::<Pop>(pop_key())) {
            match self.select_friends(ctx, t, p, now) {
                Some(p) => ctx.data_mut(|d| d.insert_temp(pop_key(), p)),
                None => ctx.data_mut(|d| d.remove::<Pop>(pop_key())),
            }
        }
    }

    /// `WEBOX_SHOT_SELECT_FRIENDS=<n>` (screenshots only): the popout under the + next to "Direct messages" with the first n
    /// people of its list chosen; `WEBOX_SHOT_CREATE_SERVER=1`: the "Create a space" dialog.
    fn create_dm_shot(&mut self, ctx: &egui::Context) {
        if self.shot.is_none() || self.frames != 40 { return; }
        if let Some(n) = std::env::var("WEBOX_SHOT_SELECT_FRIENDS").ok().and_then(|v| v.parse::<usize>().ok()) {
            let picked: Vec<Person> = self.people_pool("", &[]).into_iter().take(n).collect();
            let anchor = Rect::from_min_size(pos2(343.0, 230.0), Vec2::splat(16.0));
            ctx.data_mut(|d| d.insert_temp(pop_key(), Pop { anchor, picked, ..Default::default() }));
        }
        if std::env::var("WEBOX_SHOT_CREATE_SERVER").is_ok() { ctx.data_mut(|d| d.insert_temp(srv_key(), Srv::default())); }
    }

    /// The people the popout lists for `q` (see [`candidates`]).
    fn people_pool(&self, q: &str, picked: &[Person]) -> Vec<Person> {
        let recent: Vec<Person> = self.spaces.iter().filter(|s| s.direct && !s.hidden).take(40).filter_map(|s| self.direct_person(s)).collect();
        let dir = if q.trim().is_empty() { vec![] } else { super::new_message::directory_for(q.trim()) };
        candidates(&recent, &self.people, &dir, picked, q, &self.me)
    }

    /// Draws "Select Friends"; None when it closes.
    fn select_friends(&mut self, ctx: &egui::Context, t: &Th, mut s: Pop, now: f64) -> Option<Pop> {
        // The directory is asked once typing pauses (signed in only; read-only).
        let q = s.query.trim().to_string();
        if !q.is_empty() && q != s.asked {
            if now - s.typed >= DEBOUNCE { if let Some(c) = &self.client { c.req(Req::DirectorySearch(q.clone())); } s.asked = q.clone(); }
            else { ctx.request_repaint_after(std::time::Duration::from_secs_f64(DEBOUNCE - (now - s.typed) + 0.01)); }
        }
        let rows = self.people_pool(&s.query, &s.picked);
        let group = s.picked.len() >= 2;
        let label = |p: &Person| if p.name.is_empty() { p.email.clone() } else { p.name.clone() };
        let chip_font = FontId::proportional(14.0);
        let widths: Vec<f32> = s.picked.iter().map(|p| ctx.fonts(|f| f.layout_no_wrap(label(p), chip_font.clone(), Color32::WHITE).size().x) + 8.0 + 22.0).collect();
        let inner_w = W - 2.0 * PAD - 2.0 * FIELD_PAD - 4.0;
        let (chip_at, text_at, lines) = chip_flow(&widths, inner_w);
        let outer = place(s.anchor, Vec2::new(W, height(lines, rows.len(), group)), ctx.screen_rect());
        let bg = t.c(C::Popout);
        let rad = L::MenuRadius.get().max(8.0);
        let input_bg = t.c(C::DialogInput);
        let mut close = false;
        let mut create = false;
        let mut toggle: Option<Person> = None;
        let mut field_focused = false;
        let mut field_enter = false;
        egui::Area::new(egui::Id::new("create-dm-area")).fixed_pos(outer.min).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.set_clip_rect(outer.expand(24.0));
            let _ = ui.allocate_exact_size(outer.size(), Sense::click()); // clicks on the card stay in it
            let pt = ui.painter().clone();
            pt.add(egui::Shadow { offset: [0, 8], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 61 }) }.as_shape(outer, rad));
            pt.rect_filled(outer, rad, bg);
            let (x0, iw) = (outer.left() + PAD, W - 2.0 * PAD);
            let mut y = outer.top() + PAD;
            // Header: the title and the muted line.
            super::chrome::fit_text(&pt, x0, y + 12.0, tr("Select Friends"), semibold(20.0), t.text1, iw);
            y += 28.0;
            let sub = if s.picked.is_empty() { tr("Choose one person for a DM, or several for a group.").to_string() }
                else { crate::i18n::args(tr("%1 selected"), &[&s.picked.len() as &dyn std::fmt::Display]) };
            super::chrome::fit_text(&pt, x0, y + 8.0, &sub, FontId::proportional(12.0), t.text2, iw);
            y += 16.0 + 16.0;
            // The search field with the chosen people as chips.
            let fh = lines as f32 * CHIP_H + (lines as f32 - 1.0) * CHIP_GAP + 2.0 * FIELD_PAD;
            let field = Rect::from_min_size(pos2(x0, y), Vec2::new(iw, fh));
            pt.rect_filled(field, 4.0, input_bg);
            let origin = field.min + Vec2::new(FIELD_PAD + 2.0, FIELD_PAD);
            for (i, p) in s.picked.iter().enumerate() {
                let chip = Rect::from_min_size(origin + chip_at[i], Vec2::new(widths[i].min(inner_w), CHIP_H));
                let resp = ui.interact(chip, egui::Id::new(("create-dm-chip", i)), Sense::click());
                pt.rect_filled(chip, 4.0, if resp.hovered() { t.hover } else { t.selected });
                super::chrome::fit_text(&pt, chip.left() + 8.0, chip.center().y, &label(p), chip_font.clone(), t.text1, chip.width() - 30.0);
                self.icons.paint(ui, "cancel-regular", Rect::from_center_size(pos2(chip.right() - 11.0, chip.center().y), Vec2::splat(12.0)), if resp.hovered() { t.text1 } else { t.text2 });
                if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                if resp.clicked() { toggle = Some(p.clone()); }
            }
            let tr_rect = Rect::from_min_max(origin + text_at, pos2(field.right() - FIELD_PAD, origin.y + text_at.y + CHIP_H));
            let mut fu = ui.new_child(egui::UiBuilder::new().max_rect(tr_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let before = s.query.clone();
            let hint = if s.picked.is_empty() { tr("Type a name or email address") } else { "" };
            let te = fu.add(egui::TextEdit::singleline(&mut s.query).id(egui::Id::new("create-dm-field")).frame(false).margin(Vec2::ZERO)
                .font(FontId::proportional(16.0)).text_color(t.c(C::DialogInputText)).desired_width(tr_rect.width()).hint_text(RichText::new(hint).color(t.text2)));
            if std::mem::take(&mut s.focus) { te.request_focus(); }
            if s.query != before { s.typed = now; s.sel = None; }
            field_focused = te.has_focus();
            field_enter = te.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
            // Backspace in the empty field takes the last chip off.
            if te.has_focus() && before.is_empty() && s.query.is_empty() && ctx.input(|i| i.key_pressed(Key::Backspace)) { toggle = s.picked.last().cloned(); }
            y = field.bottom() + 8.0;

            // The list: whole rows toggle, the check box at the right.
            let lh = rows.len().clamp(1, MAX_ROWS) as f32 * ROW_PITCH + 8.0;
            let list = Rect::from_min_size(pos2(outer.left() + 8.0, y), Vec2::new(W - 16.0, lh));
            let mut lu = ui.new_child(egui::UiBuilder::new().max_rect(list).layout(egui::Layout::top_down(egui::Align::Min)));
            lu.set_clip_rect(list);
            if rows.is_empty() {
                pt.text(list.center(), egui::Align2::CENTER_CENTER, tr("No one found."), FontId::proportional(14.0), t.text2);
            } else {
                super::look::thin_scroll(&mut lu);
                egui::ScrollArea::vertical().id_salt("create-dm-list").max_height(lh).auto_shrink([false, false]).show(&mut lu, |ui| {
                    ui.spacing_mut().item_spacing.y = ROW_PITCH - ROW_H;
                    for (i, p) in rows.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), Sense::click());
                        let on = s.picked.iter().any(|x| same(x, p));
                        let hot = resp.hovered() || s.sel == Some(i);
                        if hot { ui.painter().rect_filled(r, 4.0, t.hover); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                        if s.sel == Some(i) { resp.scroll_to_me(None); }
                        let lp = self.live_person(p);
                        let name = label(&lp);
                        let av = Rect::from_center_size(pos2(r.left() + 8.0 + 16.0, r.center().y), Vec2::splat(32.0));
                        let photo = self.photo_for(ctx, &lp.id, &lp.email);
                        let mut ac = ui.new_child(egui::UiBuilder::new().max_rect(av));
                        avatar_photo(&mut ac, &mut self.icons, t, &name, 32.0, false, None, (!lp.status.is_empty()).then_some(lp.status.as_str()), photo);
                        let tx = av.right() + 12.0;
                        let room = r.right() - 44.0 - tx;
                        let g = super::chrome::fit_text(ui.painter(), tx, r.center().y, &name, semibold(16.0), t.text1, room);
                        if !lp.email.is_empty() && lp.email != name && g.right() + 8.0 < tx + room - 24.0 {
                            super::chrome::fit_text(ui.painter(), g.right() + 8.0, r.center().y + 1.0, &lp.email, FontId::proportional(14.0), t.text2, tx + room - g.right() - 8.0);
                        }
                        let cb = Rect::from_center_size(pos2(r.right() - 8.0 - 12.0, r.center().y), Vec2::splat(24.0));
                        super::settings::pill::checkbox(ui, &mut self.icons, t, cb, on, resp.hovered(), false, true);
                        if resp.clicked() { toggle = Some(p.clone()); }
                    }
                });
            }
            y = list.bottom() + 8.0;

            // Two or more people: the space's name (their first names when left empty) and "Make public".
            if group {
                let nr = Rect::from_min_size(pos2(x0, y), Vec2::new(iw, NAME_H));
                pt.rect_filled(nr, 4.0, input_bg);
                let mut nu = ui.new_child(egui::UiBuilder::new().max_rect(nr.shrink2(Vec2::new(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let hint = default_name(&s.picked);
                let ne = nu.add(egui::TextEdit::singleline(&mut s.name).id(egui::Id::new("create-dm-name")).frame(false).margin(Vec2::ZERO)
                    .font(FontId::proportional(16.0)).text_color(t.c(C::DialogInputText)).desired_width(nr.width() - 20.0).hint_text(RichText::new(hint).color(t.text2)))
                    .on_hover_text(tr("Group name"));
                if ne.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) { create = true; }
                y = nr.bottom() + 8.0;
                // Making a new space public is not implemented for a signed-in account (as in the "Create a space" pane): the
                // box works with sample data only.
                let can_public = self.client.is_none();
                let row = Rect::from_min_size(pos2(x0, y), Vec2::new(iw, CHECK_H));
                let resp = ui.interact(row, egui::Id::new("create-dm-public"), if can_public { Sense::click() } else { Sense::hover() });
                if resp.clicked() { s.public = !s.public; }
                if !can_public { s.public = false; }
                super::settings::pill::checkbox(ui, &mut self.icons, t, Rect::from_min_size(row.min, Vec2::splat(CHECK_H)), s.public, resp.hovered(), false, can_public);
                let col = if can_public { t.text1 } else { alpha(t.text1, 0.5) };
                super::chrome::fit_text(&pt, row.left() + CHECK_H + 8.0, row.center().y, tr("Make public"), FontId::proportional(14.0), col, iw - CHECK_H - 8.0);
                if can_public && resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                resp.on_hover_text(tr("Anyone in your organization can find and join a public space."));
            }

            // Footer: a separator and the full-width "Create DM".
            let sep_y = outer.bottom() - PAD - BUTTON_H - PAD - 0.5;
            pt.line_segment([pos2(outer.left(), sep_y), pos2(outer.right(), sep_y)], Stroke::new(1.0_f32, t.c(C::MenuSeparator)));
            let br = Rect::from_min_size(pos2(x0, outer.bottom() - PAD - BUTTON_H), Vec2::new(iw, BUTTON_H));
            let ready = !s.picked.is_empty();
            let bresp = ui.interact(br, egui::Id::new("create-dm-button"), if ready { Sense::click() } else { Sense::hover() });
            let fill = if ready && bresp.hovered() { t.c(C::DialogPrimaryHover) } else { t.c(C::DialogPrimary) };
            pt.rect_filled(br, 4.0, if ready { fill } else { alpha(fill, 0.5) });
            let tc = t.c(C::DialogPrimaryText);
            pt.text(br.center(), egui::Align2::CENTER_CENTER, tr("Create DM"), semibold(14.0), if ready { tc } else { alpha(tc, 0.5) });
            if ready && bresp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
            if bresp.clicked() { create = true; }
        });

        // Keyboard: Up / Down through the list while typing; Enter picks the highlighted person while there is a query, else creates.
        if field_focused && !rows.is_empty() {
            let last = rows.len() - 1;
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) { s.sel = Some(s.sel.map_or(0, |i| (i + 1).min(last))); }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) { s.sel = Some(s.sel.map_or(0, |i| i.saturating_sub(1))); }
        }
        if field_enter {
            let pick = if s.query.trim().is_empty() && s.sel.is_none() { None } else { rows.get(s.sel.unwrap_or(0)).cloned() };
            match pick { Some(p) => toggle = Some(p), None => create = true }
            s.focus = true;
        }
        if let Some(p) = toggle {
            match s.picked.iter().position(|x| same(x, &p)) { Some(i) => { s.picked.remove(i); } None => s.picked.push(p) }
            s.query.clear(); s.sel = None; s.focus = true;
        }
        if create && !s.picked.is_empty() { self.create_dm(ctx, &s, now); return None; }
        if ctx.input(|i| i.key_pressed(Key::Escape)) { close = true; }
        if let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
            if !outer.expand(2.0).contains(pos) && !s.anchor.contains(pos) { close = true; }
        }
        (!close).then_some(s)
    }

    /// "Create DM": the direct chat with one person, a space with several.
    fn create_dm(&mut self, ctx: &egui::Context, s: &Pop, now: f64) {
        match plan(&s.picked, &s.name) {
            Plan::Nothing => {}
            Plan::Direct(_) => {
                if !self.open_or_create_direct(&s.picked[0], now) { self.toast(tr("This person can't be reached."), now); }
            }
            Plan::Group { title, who } => {
                self.tab = Tab::Messaging; self.team_sel = None;
                match &self.client {
                    // One request that resolves people known by address too (no first message).
                    Some(c) => {
                        c.req(Req::Group { title: Some(title), who, text: String::new() });
                        let known = self.spaces.iter().map(|x| x.id.clone()).collect();
                        super::new_message::expect_group(ctx, s.picked.clone(), known);
                    }
                    None => self.create_space_now(ctx, &title, &s.picked, None, s.public, now),
                }
            }
        }
    }

    /// The "Create a space" dialog in the footer look (Discord's "Create a server").
    fn create_space_modal(&mut self, ctx: &egui::Context, t: &Th, mut s: Srv, now: f64) {
        let team = s.team.clone().and_then(|id| self.teams.iter().find(|x| x.id == id).map(|x| x.name.clone()));
        let body = match &team {
            Some(name) => format!("{}: {name}", tr("Create a space for this team")),
            None => tr("Give your new space a name. You can always change it later.").to_string(),
        };
        let mut enter = false;
        let focus = std::mem::take(&mut s.focus);
        let mut field = |ui: &mut egui::Ui| {
            ui.label(RichText::new(tr("Space name").to_uppercase()).font(semibold(12.0)).color(t.c(C::DialogText)));
            ui.add_space(8.0);
            let r = ui.add(egui::TextEdit::singleline(&mut s.name).id(egui::Id::new("create-space-modal-name")).margin(menu::footer_dialog::input_margin())
                .desired_width(f32::INFINITY).font(FontId::proportional(16.0)));
            if focus { r.request_focus(); }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) { enter = true; }
        };
        let res = menu::webex_dialog(ctx, t, SRV, tr("Create a space"), &body, Some(&mut field), &[Button::secondary("back", tr("Back")), Button::primary("create", tr("Create"))]);
        let title = s.name.trim().to_string();
        let done = match res.as_deref() {
            Some("create") => !title.is_empty(),
            Some(_) => { ctx.data_mut(|d| d.remove::<Srv>(srv_key())); return; }
            None => enter && !title.is_empty(),
        };
        if !done { ctx.data_mut(|d| d.insert_temp(srv_key(), s)); return; }
        ctx.data_mut(|d| d.remove::<Srv>(srv_key()));
        if s.team.is_none() { self.tab = Tab::Messaging; self.team_sel = None; }
        self.create_space_now(ctx, &title, &[], s.team.as_deref(), false, now);
    }
}

#[cfg(test)]
mod tests;
