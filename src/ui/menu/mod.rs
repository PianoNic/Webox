//! The popup toolkit: one implementation for every menu, popover and dialog of Webox, in the Webex desktop look.
//!
//! Theme tokens: `menulistbackground-primary-background` = #000000, `...-border` = white @ 20 %, `popover-primary-background`
//! = #000000, `modal-primary-background` = #000000, `modal-primary-border` = white @ 20 %, `listitem-textprimary` = white @ 95 %,
//! `listitem-textsecondary` = white @ 70 %, disabled = white @ 40 % (dark theme).
//!
//! Geometry: list width 284, item height 40, item radius 8, left icon 24, icon-text spacing 8, item left margin 8,
//! balloon radius 12, caret 12, outer padding 8 (the caret side is 20 = caret 12 + 8), separators take 11 px.
//! Item fill = `listitem-background`: hovered / focused white 7 %, pressed 11 %.
#![allow(dead_code)] // a toolkit: other modules (messages, calls) pick what they need
use crate::*;

#[derive(Clone)]
pub(crate) struct Item { pub id: String, pub icon: Option<&'static str>, pub label: String, pub enabled: bool, pub danger: bool, pub checked: bool, pub shortcut: Option<String>,
    /// A chevron at the right: the item opens a submenu (the caller opens it; see `menu_item_rect`).
    pub submenu: bool,
    /// A round avatar (name for the initials, optional photo) instead of an icon; makes the row 48 pt high.
    pub avatar: Option<(String, Option<egui::TextureId>)>,
    /// A presence dot instead of an icon.
    pub dot: Option<Color32>,
    /// The dark rounded fill of a prompt row (e.g. "Set a status").
    pub boxed: bool,
    /// A second, dimmer line under the label (the avatar menu's "Availability" / "<presence>"); makes the row 48 high.
    pub sub: Option<String>,
    /// A radio row (one choice of several, e.g. a device): `Some(selected)`. The flat look draws a radio circle at the right,
    /// Webex's look a check on the selected one.
    pub radio: Option<bool> }

/// The avatar menu's header card: cover banner, big avatar on its lower edge, name and e-mail centred. Drawn edge to edge
/// at the top of the balloon.
#[derive(Clone)]
pub(crate) struct ProfileCard { pub name: String, pub email: String, pub photo: Option<egui::TextureId>, pub cover: Option<(egui::TextureId, [usize; 2])> }

#[derive(Clone)]
pub(crate) enum Entry { Item(Item), Sep, Title(String), Profile(ProfileCard),
    /// A labelled slider (0 to 1), e.g. a volume: dragging or clicking it reports `<id>=<value>` and keeps the menu open.
    Slider { id: String, label: String, value: f32 },
    /// A row of quick-reaction tiles (emoji): a click reports `quick:<emoji>`.
    Reactions(Vec<String>) }

/// Profile card geometry (pt): card height, banner height, avatar size and the name / e-mail / first item positions.
const CARD_H: f32 = 236.0;
const CARD_BANNER: f32 = 102.0;
const CARD_AVATAR: f32 = 87.0;
const CARD_GAP: f32 = 7.0;

impl Item {
    pub(crate) fn new(id: &str, label: impl Into<String>) -> Self { Item { id: id.into(), icon: None, label: label.into(), enabled: true, danger: false, checked: false, shortcut: None, submenu: false, avatar: None, dot: None, boxed: false, sub: None, radio: None } }
    pub(crate) fn radio(mut self, on: bool) -> Self { self.radio = Some(on); self }
    pub(crate) fn sub(mut self, s: impl Into<String>) -> Self { self.sub = Some(s.into()); self }
    pub(crate) fn icon(mut self, icon: &'static str) -> Self { self.icon = Some(icon); self }
    pub(crate) fn disabled(mut self) -> Self { self.enabled = false; self }
    pub(crate) fn enabled(mut self, on: bool) -> Self { self.enabled = on; self }
    pub(crate) fn danger(mut self) -> Self { self.danger = true; self }
    pub(crate) fn checked(mut self, on: bool) -> Self { self.checked = on; self }
    pub(crate) fn shortcut(mut self, s: &str) -> Self { self.shortcut = Some(crate::shortcuts::native_hint(s)); self }
    pub(crate) fn submenu(mut self) -> Self { self.submenu = true; self }
    pub(crate) fn avatar(mut self, name: &str, photo: Option<egui::TextureId>) -> Self { self.avatar = Some((name.into(), photo)); self }
    pub(crate) fn dot(mut self, c: Color32) -> Self { self.dot = Some(c); self }
    pub(crate) fn boxed(mut self) -> Self { self.boxed = true; self }
    pub(crate) fn entry(self) -> Entry { Entry::Item(self) }
}

/// Which side of the anchor the menu opens on (the caret points back at the anchor).
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side { Below, Above, Right }
/// Alignment of the menu against the anchor along the other axis.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Align { Left, Center, Right }

/// Whether a light theme is active (`t.light`).
pub(crate) fn light(t: &Th) -> bool { t.light }

struct Pal { bg: Color32, border: Color32, hover: Color32, pressed: Color32, text: Color32, text2: Color32, dim: Color32, sep: Color32, danger: Color32,
    /// The text of the hovered row, and the fill of a hovered destructive row.
    hover_text: Color32, danger_hover: Color32 }
/// menulistbackground-primary-* (#000000 / #FFFFFF, border 20 %), listitem-background hovered / pressed, label-primary / -secondary
/// text. `danger`: #F55868 dark, #D43519 light. In the flat look (`"popups": "flat"`) the `menu.*` values.
fn pal(t: &Th) -> Pal { pal_for(t, flat()) }
fn pal_for(t: &Th, flat: bool) -> Pal {
    if flat {
        let hover = t.c(C::MenuHover);
        let text = t.c(C::MenuText);
        return Pal { bg: t.c(C::MenuBackground), border: t.c(C::MenuBorder), hover, pressed: t.c(C::MenuPressed), text, text2: alpha(text, 0.75), dim: alpha(text, 0.45),
            sep: t.c(C::MenuSeparator), danger: t.c(C::Danger), hover_text: t.c(C::MenuHoverText), danger_hover: t.c(C::MenuDangerHover) };
    }
    let text = t.at(tok!("label-primary-text"));
    Pal { hover_text: text, danger_hover: t.at(tok!("listitem-background:hovered")), bg: t.at(tok!("menulistbackground-primary-background")), border: t.at(tok!("menulistbackground-primary-border")), hover: t.at(tok!("listitem-background:hovered")),
          pressed: t.at(tok!("listitem-background:pressed")), text, text2: t.at(tok!("label-secondary-text")),
          dim: t.at(tok!("label-primary-text:disabled")), sep: t.at(tok!("menulistbackground-primary-border")), danger: t.c(C::Danger) }
}

/// Whether menus, tooltips and popovers draw in the flat look of a theme package with `"popups": "flat"` (ui/look.rs): a
/// `menu.background` surface with `menu.radius` corners and `menu.padding`, no caret and no border, `menu.item.height` rows
/// whose hover is the accent (`menu.item.background:hovered`) with white text (destructive rows: red text, red fill), icons
/// at the right, thin separators.
pub(crate) fn flat() -> bool { crate::ui::look::get().popups_flat }

fn key(k: &str) -> egui::Id { egui::Id::new(("webex-menu-open", k)) }
/// The balloon body (radius 10; without caret and shadow) the menu k was last drawn at: the tray menu window's shape without a compositor.
pub(crate) fn menu_body(ctx: &egui::Context, k: &str) -> Option<Rect> { ctx.data(|d| d.get_temp(egui::Id::new(("webex-menu-body", k)))) }
pub(crate) fn menu_is_open(ctx: &egui::Context, k: &str) -> bool { ctx.data(|d| d.get_temp::<bool>(key(k))).unwrap_or(false) }
pub(crate) fn menu_open(ctx: &egui::Context, k: &str) { ctx.data_mut(|d| d.insert_temp(key(k), true)); }
pub(crate) fn menu_close(ctx: &egui::Context, k: &str) { ctx.data_mut(|d| d.insert_temp(key(k), false)); }
/// The rect an item of the open menu `k` was drawn at last frame (to anchor a submenu).
pub(crate) fn menu_item_rect(ctx: &egui::Context, k: &str, id: &str) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Vec<(String, Rect)>>(egui::Id::new(("webex-menu-rects", k)))).and_then(|v| v.into_iter().find(|(i, _)| i == id).map(|(_, r)| r))
}
/// Menus and dialogs that take Esc for themselves note it while they stay open after a pass (key -> pass number), so a page
/// that closes on Esc (Settings) can leave the key to them: Esc first closes the open popup.
fn esc_owners() -> egui::Id { egui::Id::new("webex-esc-owners") }
fn note_esc_owner(ctx: &egui::Context, k: &str, open: bool) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let m = d.get_temp_mut_or_default::<std::collections::HashMap<String, u64>>(esc_owners());
        if open { m.insert(k.to_string(), pass); } else { m.remove(k); }
        m.retain(|_, p| *p + 1 >= pass);
    });
}
/// Whether a menu or dialog was open at the end of the previous pass (or is in this one): it gets the next Esc.
pub(crate) fn esc_owned(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<std::collections::HashMap<String, u64>>(esc_owners())).is_some_and(|m| m.values().any(|p| *p + 1 >= pass))
}
pub(crate) fn menu_toggle(ctx: &egui::Context, k: &str) { let o = menu_is_open(ctx, k); ctx.data_mut(|d| d.insert_temp(key(k), !o)); }

// Minimum item width 264 + the panel padding 8 on each side = 280.
const WIDTH: f32 = 280.0;
// (item height: `entry_h`, from the density table)
const SEP_H: f32 = 11.0;
const TITLE_H: f32 = 32.0;
const PAD: f32 = 8.0;
const CARET: f32 = 12.0;
/// A slider row: its label, then the track.
const SLIDER_H: f32 = 52.0;
/// The quick-reaction row: 40 pt tiles and 4 below them.
const REACT_H: f32 = 44.0;

/// The new scroll offset after a wheel / touch pad delta (positive delta = content moves down = offset decreases), kept in 0..=max.
pub(crate) fn wheel_offset(off: f32, delta: f32, max: f32) -> f32 { (off - delta).clamp(0.0, max.max(0.0)) }

/// The offset that brings the row `[row_top, row_top + row_h]` (content coordinates) into a view of height `view_h` showing
/// `[off, off + view_h]`, moving as little as possible.
pub(crate) fn scroll_into_view(off: f32, row_top: f32, row_h: f32, view_h: f32, max: f32) -> f32 {
    let o = if row_top < off { row_top } else if row_top + row_h > off + view_h { row_top + row_h - view_h } else { off };
    o.clamp(0.0, max.max(0.0))
}

/// Item heights: 40, and 48 for two-line and avatar rows (Standard); the density table may lower both (ui/theme/density.rs).
fn entry_h(e: &Entry, flat: bool) -> f32 {
    if flat { // rows menu.item.height, two-line rows 12 more, separators 1 pt with 4 above and below
        let ih = L::MenuItemHeight.get();
        return match e { Entry::Item(it) => if it.avatar.is_some() || it.sub.is_some() { ih + 12.0 } else { ih }, Entry::Sep => 9.0, Entry::Title(_) => 28.0, Entry::Profile(_) => CARD_H - PAD + CARD_GAP, Entry::Slider { .. } => SLIDER_H, Entry::Reactions(_) => REACT_H };
    }
    let dm = crate::ui::theme::density::m(); match e { Entry::Item(it) => if it.avatar.is_some() || it.sub.is_some() { dm.menu_item2_h } else { dm.menu_item_h }, Entry::Sep => SEP_H, Entry::Title(_) => TITLE_H, Entry::Slider { .. } => SLIDER_H, Entry::Reactions(_) => REACT_H,
    Entry::Profile(_) => CARD_H - PAD + CARD_GAP } }

/// A menu anchored at `anchor`. Returns the id of the picked item (the menu closes itself on a pick, Esc, or a click elsewhere).
pub(crate) fn webex_menu(ctx: &egui::Context, icons: &mut icons::Icons, t: &Th, k: &str, anchor: Rect, side: Side, align: Align, caret: bool, items: &[Entry]) -> Option<String> {
    menu_impl(ctx, icons, t, k, anchor, side, align, caret, items, None)
}

/// `width`: an exact menu width (a dropdown list is as wide as its field); None = 284 or wider when needed.
pub(crate) fn menu_impl(ctx: &egui::Context, icons: &mut icons::Icons, t: &Th, k: &str, anchor: Rect, side: Side, align: Align, caret: bool, items: &[Entry], width: Option<f32>) -> Option<String> {
    if !menu_is_open(ctx, k) { return None; }
    // The tray menu's window is sized for the Webex rows (platform/notify/hub.rs): it keeps them in every theme.
    let fl = flat() && k != "tray";
    let p = pal_for(t, fl);
    // The flat look shows only what can be done: unavailable rows are left out (and the separators they leave doubled).
    let shown;
    let items: &[Entry] = if fl && !k.starts_with("dropdown-") { shown = available(items); &shown } else { items };
    // The flat look: its own padding, no caret, no border.
    let pad = if fl { L::MenuPad.get() } else { PAD };
    let caret = caret && !fl;
    // A `dropdown-*` key is a combo box list, not a menu: 4 pt below the field, its width, padding 8, radius 12, rows 32 pt with
    // secondary text at margin 10 and radius 6, at most 180 high (= 5 rows) with a scroll bar; it opens scrolled to the current
    // entry, highlighted (white 7 % on #000000; track 16 pt wide 8 pt from the edge, thumb 8 pt wide).
    let combo = k.starts_with("dropdown-");
    // A select's list in the flat look: its own surface and border, taller rows.
    let p = if fl && combo { Pal { bg: t.c(C::SelectList), border: t.c(C::SelectListBorder), ..p } } else { p };
    let combo_row = if fl { L::SelectRowHeight.get() } else { 32.0 };
    let eh = |e: &Entry| if combo { combo_row } else { entry_h(e, fl) };
    let sel_id = egui::Id::new(("webex-menu-sel", k));
    let mut sel: Option<usize> = ctx.data(|d| d.get_temp(sel_id));
    let body_h = pad * 2.0 + items.iter().map(eh).sum::<f32>();
    // The tray menu is its own window (platform/notify/hub.rs), exactly the balloon: no screen margin, no caret strip, no shadow.
    let tray = k == "tray";
    let cd = if caret { CARET } else if tray { 0.0 } else { 4.0 };
    // Width: 284, widened when a label (plus icon, shortcut, check) needs more.
    let need = items.iter().map(|e| match e {
        Entry::Item(it) => {
            let lw = ctx.fonts(|f| f.layout_no_wrap(it.label.clone(), F::Title.font(), p.text).size().x);
            let sw = it.shortcut.as_ref().map_or(0.0, |s| ctx.fonts(|f| f.layout_no_wrap(s.clone(), F::Secondary.font(), p.text2).size().x) + 24.0);
            pad * 2.0 + 12.0 + if it.icon.is_some() || it.dot.is_some() || it.avatar.is_some() { 36.0 } else { 0.0 } + lw + sw.max(if it.checked || it.submenu { 36.0 } else { 8.0 }) + 8.0
        }
        _ => 0.0,
    }).fold(0.0_f32, f32::max);
    let (w, full_h) = (width.unwrap_or(if fl { L::MenuWidth.get().max(need).min(L::MenuWidthMax.get()) } else { WIDTH.max(need) }), body_h + if side == Side::Right { 0.0 } else { cd });
    let screen = ctx.screen_rect();
    // A menu taller than the window scrolls (wheel / touch pad over it; the arrow keys bring the highlighted row into view).
    let h = full_h.min((screen.height() - if tray { 0.0 } else { 16.0 }).max(80.0));
    let h = if combo { h.min(if fl { L::SelectListMax.get() } else { 180.0 } + cd) } else { h };
    let overflow = full_h > h + 0.5;
    let (mut x, mut y) = match side {
        Side::Below => (match align { Align::Left => anchor.left(), Align::Center => anchor.center().x - w / 2.0, Align::Right => anchor.right() - w }, anchor.bottom() + if combo || tray { 0.0 } else { 2.0 }),
        Side::Above => (match align { Align::Left => anchor.left(), Align::Center => anchor.center().x - w / 2.0, Align::Right => anchor.right() - w }, anchor.top() - 2.0 - h),
        Side::Right => (anchor.right() + cd, anchor.top() - pad),
    };
    let m = if tray { 0.0 } else { 8.0 };
    x = x.clamp(m, (screen.right() - w - m).max(m));
    y = y.clamp(m, (screen.bottom() - h - m).max(m));
    let outer = Rect::from_min_size(pos2(x, y), Vec2::new(w, h));
    // The balloon body (without the caret strip).
    let body = match side { Side::Below => Rect::from_min_max(pos2(x, y + cd), outer.max), Side::Above => Rect::from_min_max(outer.min, pos2(x + w, y + h - cd)), Side::Right => outer };
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("webex-menu-body", k)), body)); // menu_body

    let view_h = body.height() - 2.0 * pad;
    let max_off = (body_h - 2.0 * pad - view_h).max(0.0);
    let mut moved = false;
    // On opening, the current entry becomes the list's top row as far as the list can scroll.
    let mut open_at: Option<usize> = None;
    if combo && sel.is_none() { if let Some(c) = items.iter().position(|e| matches!(e, Entry::Item(it) if it.checked)) { sel = Some(c); open_at = Some(c); } }
    let mut picked: Option<String> = None;
    let mut slid = false; // a slider moved: reported, the menu stays
    let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
    // Keyboard: Up / Down move the highlight over the enabled items, Enter picks it.
    let sel_ok = |i: usize| matches!(&items[i], Entry::Item(it) if it.enabled);
    let n = items.len();
    if n > 0 {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            let mut i = sel.map_or(0, |s| s + 1);
            while i < n && !sel_ok(i) { i += 1; }
            if i < n { sel = Some(i); moved = true; }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            let mut i = sel.map_or(n as isize - 1, |s| s as isize - 1);
            while i >= 0 && !sel_ok(i as usize) { i -= 1; }
            if i >= 0 { sel = Some(i as usize); moved = true; }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) { if let Some(Entry::Item(it)) = sel.and_then(|s| items.get(s)) { picked = Some(it.id.clone()); } }
    }

    let mut rects: Vec<(String, Rect)> = Vec::new();
    egui::Area::new(egui::Id::new(("webex-menu", k))).fixed_pos(outer.min).order(if k.starts_with("dropdown-") { egui::Order::Debug } else { egui::Order::Foreground }).interactable(true).show(ctx, |ui| {
        ui.set_clip_rect(outer.expand(24.0));
        ui.allocate_exact_size(outer.size(), Sense::hover());
        let pt = ui.painter().clone();
        // Soft shadow, body, 1 px border and the caret; panel radius 10 (combo list 12).
        let br = if fl && combo { L::SelectRadius.get() } else if fl { L::MenuRadius.get() } else if combo { 12.0 } else { 10.0 };
        if !tray {
            let sh = if fl { egui::Shadow { offset: [0, 8], blur: 16, spread: 0, color: Color32::from_black_alpha(if light(t) { 40 } else { 61 }) } }
                     else { egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(if light(t) { 40 } else { 140 }) } };
            pt.add(sh.as_shape(body, br));
        }
        pt.rect_filled(body, br, p.bg);
        pt.rect_stroke(body, br, Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
        if caret && side != Side::Right {
            let cx = anchor.center().x.clamp(body.left() + 22.0, body.right() - 22.0);
            let (base_y, tip_y) = if side == Side::Below { (body.top(), body.top() - cd) } else { (body.bottom(), body.bottom() + cd) };
            let (a, b, tip) = (pos2(cx - 11.0, base_y), pos2(cx + 11.0, base_y), pos2(cx, tip_y));
            pt.add(egui::Shape::convex_polygon(vec![pos2(a.x, base_y + if side == Side::Below { 1.0 } else { -1.0 }), pos2(b.x, base_y + if side == Side::Below { 1.0 } else { -1.0 }), tip], p.bg, Stroke::NONE));
            pt.line_segment([a, tip], Stroke::new(1.0_f32, p.border));
            pt.line_segment([b, tip], Stroke::new(1.0_f32, p.border));
        }
        let off_id = egui::Id::new(("webex-menu-off", k));
        let mut off: f32 = if overflow { ctx.data(|d| d.get_temp(off_id)).unwrap_or(0.0) } else { 0.0 };
        if let (Some(c), true) = (open_at, overflow) { off = (c as f32 * combo_row).min(max_off); }
        if overflow && ui.rect_contains_pointer(outer) { let d = ctx.input_mut(|i| std::mem::take(&mut i.smooth_scroll_delta.y)); off = wheel_offset(off, d, max_off); }
        ui.set_clip_rect(if combo { body.shrink2(Vec2::new(0.0, pad)) } else { body }); // the combo's list clips inside the padding
        let pt = ui.painter().clone();
        let mut want_off = off;
        let mut yy = body.top() + pad - off;
        for (i, e) in items.iter().enumerate() {
            let h = eh(e);
            // Combo with a scrollbar: the rows leave room for it (bar 16 + padding 8).
            let bar_room = if !(combo && overflow) { 0.0 } else if fl { 8.0 } else { 24.0 };
            let row = Rect::from_min_size(pos2(body.left() + pad, yy), Vec2::new(body.width() - pad * 2.0 - bar_room, h));
            let rr = if fl { L::MenuItemRadius.get() } else if combo { 6.0 } else { 8.0 };
            if overflow && moved && sel == Some(i) { want_off = scroll_into_view(off, yy + off - (body.top() + pad), h, view_h, max_off); }
            match e {
                Entry::Sep => { pt.hline((row.left() + 4.0)..=(row.right() - 4.0), row.center().y, Stroke::new(1.0_f32, p.sep)); }
                Entry::Title(s) => { pt.text(pos2(row.left() + 12.0, row.center().y), egui::Align2::LEFT_CENTER, s, F::Secondary.font(), p.text2); }
                Entry::Reactions(list) => {
                    if let Some(e) = reaction_tiles(ui, icons, &p, egui::Id::new(("webex-menu-react", k)), row, list) { picked = Some(format!("quick:{e}")); }
                }
                Entry::Slider { id, label, value } => {
                    if let Some(v) = slider_row(ui, t, &p, egui::Id::new(("webex-menu-slider", k, i)), row, label, *value, fl) {
                        picked = Some(format!("{id}={v:.3}"));
                        slid = true;
                    }
                }
                Entry::Profile(c) => { // the avatar menu's header card, edge to edge from the balloon top
                    let card = Rect::from_min_size(pos2(body.left(), yy - pad), Vec2::new(body.width(), CARD_H));
                    let banner = Rect::from_min_size(card.min, Vec2::new(card.width(), CARD_BANNER));
                    let cr = egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 };
                    match c.cover {
                        Some((tid, [w, h])) => {
                            let (ia, ra) = (w as f32 / h.max(1) as f32, banner.width() / banner.height());
                            let uv = if ia > ra { let u = ra / ia; Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0)) }
                                     else { let v = ia / ra; Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0)) };
                            egui::Image::from_texture(egui::load::SizedTexture::new(tid, banner.size())).uv(uv).corner_radius(cr).paint_at(ui, banner);
                        }
                        None => { pt.rect_filled(banner, cr, t.avatar); } // no cover: flat
                    }
                    let ac = pos2(card.center().x, banner.bottom());
                    let mut au = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(ac, Vec2::splat(CARD_AVATAR))));
                    super::widgets::avatar_photo(&mut au, icons, t, &c.name, CARD_AVATAR, false, None, None, c.photo);
                    let nr = pt.text(pos2(card.center().x, card.top() + 170.0), egui::Align2::CENTER_CENTER, &c.name, super::widgets::semibold(16.0), p.text);
                    if crate::ui::theme::decor::on(collabhost_plugin_api::deco::NAME_FLAG) { // a small flag after your name, drawn as stripes
                        let fr = Rect::from_min_size(pos2(nr.right() + 8.0, nr.center().y - 6.5), Vec2::new(19.0, 13.0));
                        crate::ui::theme::decor::flag(&pt, fr, &crate::ui::theme::decor::stripes());
                        pt.rect_stroke(fr, 1.5, Stroke::new(1.0_f32, p.text2), egui::StrokeKind::Outside);
                    }
                    pt.text(pos2(card.center().x, card.top() + 193.0), egui::Align2::CENTER_CENTER, &c.email, F::Body.font(), p.text2);
                }
                Entry::Item(it) if fl => {
                    let resp = ui.interact(row, egui::Id::new(("webex-menu-item", k, i)), if it.enabled { Sense::click() } else { Sense::hover() });
                    if resp.hovered() && it.enabled { sel = Some(i); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                    let down = resp.is_pointer_button_down_on() && it.enabled;
                    let lit = it.enabled && (down || sel == Some(i));
                    let fill = if !lit { None } else if combo { Some(t.c(C::SelectRowHover)) } else if it.danger { Some(p.danger_hover) } else if down { Some(p.pressed) } else { Some(p.hover) };
                    if let Some(f) = fill { pt.rect_filled(row, rr, f); } else if it.boxed { pt.rect_filled(row, rr, alpha(p.text, 0.08)); }
                    // The hovered row: a subtle fill, its text in `menu.item.text:hovered`; a destructive row stays red.
                    let lit_text = lit && !combo && !it.danger;
                    let col = if !it.enabled { p.dim } else if it.danger { p.danger } else if lit_text { p.hover_text } else if combo && (lit || it.checked) { t.c(C::SelectText) } else { p.text };
                    let col2 = p.text2;
                    flat_item(ui, icons, t, it, row, combo, col, col2);
                    rects.push((it.id.clone(), row));
                    if resp.clicked() { picked = Some(it.id.clone()); }
                }
                Entry::Item(it) => {
                    let resp = ui.interact(row, egui::Id::new(("webex-menu-item", k, i)), if it.enabled { Sense::click() } else { Sense::hover() });
                    if resp.hovered() && it.enabled { sel = Some(i); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                    let down = resp.is_pointer_button_down_on() && it.enabled;
                    if down { pt.rect_filled(row, rr, p.pressed); } else if sel == Some(i) && it.enabled { pt.rect_filled(row, rr, p.hover); }
                    if it.boxed && !(down || sel == Some(i)) { pt.rect_filled(row, 8.0, if light(t) { alpha(Color32::BLACK, 0.06) } else { hex(0x292929) }); }
                    let col = if !it.enabled { p.dim } else if it.danger { p.danger } else { p.text };
                    // Menu item: margins 12 / 12, spacing 12, icon 16 in a 24 slot, title 16 px / 400, sub-text 14 px / 400.
                    let mut tx = row.left() + if combo { 10.0 } else { 12.0 };
                    if let Some((nm, ph)) = &it.avatar {
                        let r = Rect::from_center_size(pos2(row.left() + 12.0 + 16.0, row.center().y), Vec2::splat(32.0));
                        let mut ac = ui.new_child(egui::UiBuilder::new().max_rect(r));
                        super::widgets::avatar_photo(&mut ac, icons, t, nm, 32.0, false, None, None, *ph);
                        tx = row.left() + 12.0 + 32.0 + 12.0;
                    }
                    if let Some(c) = it.dot { pt.circle_filled(pos2(row.left() + 12.0 + 12.0, row.center().y), 6.0, c); tx = row.left() + 12.0 + 24.0 + 12.0; }
                    if let Some(ic) = it.icon { icons.paint(ui, ic, Rect::from_center_size(pos2(row.left() + 12.0 + 12.0, row.center().y), Vec2::splat(16.0)), col); tx = row.left() + 12.0 + 24.0 + 12.0; }
                    let checked = it.checked || it.radio == Some(true); // Webex's look marks the chosen radio row with the check
                    let right_pad = if checked || it.submenu { 36.0 } else if let Some(s) = &it.shortcut { ctx.fonts(|f| f.layout_no_wrap(s.clone(), F::Secondary.font(), p.text2).size().x) + 24.0 } else { 8.0 };
                    match &it.sub { // two-line row: label #F3F3F3, sub-line text2
                        Some(s) => {
                            super::chrome::fit_text(&pt, tx, row.center().y - 9.0, &it.label, F::Title.font(), col, row.right() - right_pad - tx);
                            super::chrome::fit_text(&pt, tx, row.center().y + 11.0, s, F::Body.font(), p.text2, row.right() - right_pad - tx);
                        }
                        None => { super::chrome::fit_text(&pt, tx, row.center().y, &it.label, FontId::proportional(if combo { 14.0 } else { 16.0 }), col, row.right() - right_pad - tx); }
                    }
                    if let Some(sc) = &it.shortcut { pt.text(pos2(row.right() - 10.0, row.center().y), egui::Align2::RIGHT_CENTER, sc, F::Secondary.font(), p.text2); }
                    if it.submenu { icons.paint(ui, "arrow-right-regular", Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), Vec2::splat(14.0)), col); }
                    rects.push((it.id.clone(), row));
                    if checked { icons.paint(ui, "check-bold", Rect::from_center_size(pos2(row.right() - 18.0, row.center().y), Vec2::splat(16.0)), col); }
                    if resp.clicked() { picked = Some(it.id.clone()); }
                }
            }
            yy += h;
        }
        if overflow { ctx.data_mut(|d| d.insert_temp(off_id, want_off)); if (want_off - off).abs() > 0.5 { ctx.request_repaint(); } }
        if combo && overflow && fl { // the thin bar: a 4 pt thumb in `scroll.thumb`, no track
            let track = Rect::from_min_max(pos2(body.right() - 2.0 - 4.0, body.top() + 4.0), pos2(body.right() - 2.0, body.bottom() - 4.0));
            let content = (body_h - 2.0 * pad).max(1.0);
            let th = (track.height() * view_h / content).max(16.0);
            let ty = track.top() + (track.height() - th) * if max_off > 0.0 { off / max_off } else { 0.0 };
            pt.rect_filled(Rect::from_min_size(pos2(track.left(), ty), Vec2::new(4.0, th)), 2.0, t.c(C::ScrollThumb));
        } else if combo && overflow { // track white 11 %, thumb white 46 %, 16 / 8 pt wide
            let track = Rect::from_min_max(pos2(body.right() - pad - 16.0, body.top() + pad), pos2(body.right() - pad, body.bottom() - pad));
            let base = if light(t) { Color32::BLACK } else { Color32::WHITE };
            pt.rect_filled(track, 0.0, alpha(base, 0.11));
            let content = (body_h - 2.0 * pad).max(1.0);
            let th = (track.height() * view_h / content).max(16.0);
            let ty = track.top() + (track.height() - th) * if max_off > 0.0 { off / max_off } else { 0.0 };
            pt.rect_filled(Rect::from_min_size(pos2(track.center().x - 4.0, ty), Vec2::new(8.0, th)), 4.0, alpha(base, 0.46));
        }
    });
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(("webex-menu-rects", k)), rects));
    // A click anywhere else closes the menu (the anchor itself toggles it, so it is excluded).
    if let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
        if !outer.expand(2.0).contains(pos) && !anchor.contains(pos) { close = true; }
    }
    if picked.is_some() && !slid { close = true; }
    ctx.data_mut(|d| match sel { Some(s) => d.insert_temp(sel_id, s), None => d.remove::<usize>(sel_id) });
    if close { menu_close(ctx, k); ctx.data_mut(|d| d.remove::<usize>(sel_id)); }
    note_esc_owner(ctx, k, !close);
    picked
}

/// One row of a flat-look menu in `row`, as Discord's menus place things: an icon (muted, 18 pt), avatar or presence dot at
/// the left, the label in medium weight (and its muted second line), and at the right the shortcut, the check or radio, or
/// the submenu chevron. A select's list (`combo`) marks its current row with a filled round accent check.
#[allow(clippy::too_many_arguments)]
fn flat_item(ui: &mut egui::Ui, icons: &mut icons::Icons, t: &Th, it: &Item, row: Rect, combo: bool, col: Color32, col2: Color32) {
    let pt = ui.painter().clone();
    let mut tx = row.left() + if combo { 12.0 } else { 8.0 };
    if let Some((nm, ph)) = &it.avatar {
        let r = Rect::from_center_size(pos2(row.left() + 8.0 + 12.0, row.center().y), Vec2::splat(24.0));
        let mut ac = ui.new_child(egui::UiBuilder::new().max_rect(r));
        super::widgets::avatar_photo(&mut ac, icons, t, nm, 24.0, false, None, None, *ph);
        tx = r.right() + 8.0;
    }
    if let Some(c) = it.dot { pt.circle_filled(pos2(row.left() + 8.0 + 5.0, row.center().y), 5.0, c); tx = row.left() + 8.0 + 10.0 + 8.0; }
    if let (Some(ic), false, None, None) = (it.icon, combo, &it.avatar, it.dot) {
        icons.paint(ui, ic, Rect::from_center_size(pos2(row.left() + 8.0 + 9.0, row.center().y), Vec2::splat(18.0)), if it.danger { col } else { col2 });
        tx = row.left() + 8.0 + 18.0 + 8.0;
    }
    // The right end: shortcut text, then the check or radio, or the chevron.
    let mut rx = row.right() - if combo { 12.0 } else { 8.0 };
    if let Some(sc) = &it.shortcut {
        let r = pt.text(pos2(rx, row.center().y), egui::Align2::RIGHT_CENTER, sc, F::Secondary.font(), col2);
        rx = r.left() - 8.0;
    }
    let slot = |rx: f32| Rect::from_center_size(pos2(rx - 9.0, row.center().y), Vec2::splat(18.0));
    if let Some(on) = it.radio { radio_mark(ui, t, slot(rx).center(), on, col); rx -= 20.0 + 8.0; }
    else if it.checked && combo { round_check(ui, icons, t, slot(rx).center(), 10.0); rx -= 20.0 + 8.0; }
    else if it.checked { icons.paint(ui, "check-bold", slot(rx).shrink(1.0), col); rx -= 18.0 + 8.0; }
    else if it.submenu { icons.paint(ui, "arrow-right-regular", slot(rx).shrink(3.0), col); rx -= 18.0 + 8.0; }
    let fw = (rx + 8.0 - tx - 4.0).max(0.0);
    let font = if combo { F::Title.font() } else { F::Body.semibold() };
    match &it.sub {
        Some(s) => {
            super::chrome::fit_text(&pt, tx, row.center().y - 8.0, &it.label, font, col, fw);
            super::chrome::fit_text(&pt, tx, row.center().y + 9.0, s, F::Caption.font(), col2, fw);
        }
        None => { super::chrome::fit_text(&pt, tx, row.center().y, &it.label, font, col, fw); }
    }
}

/// The quick-reaction tiles across `row`: 40 pt rounded squares on a light fill (lighter under the pointer) with the emoji
/// at 24 pt, spread over the row's width. Returns the clicked emoji.
fn reaction_tiles(ui: &mut egui::Ui, icons: &mut icons::Icons, p: &Pal, id: egui::Id, row: Rect, list: &[String]) -> Option<String> {
    const TILE: f32 = 40.0;
    let n = list.len().max(1) as f32;
    let gap = ((row.width() - n * TILE) / (n - 1.0).max(1.0)).max(2.0);
    let mut hit = None;
    for (i, e) in list.iter().enumerate() {
        let r = Rect::from_min_size(pos2(row.left() + i as f32 * (TILE + gap), row.top()), Vec2::splat(TILE));
        let resp = ui.interact(r, id.with(i), Sense::click());
        ui.painter().rect_filled(r, 4.0, alpha(p.text, if resp.hovered() { 0.14 } else { 0.06 }));
        icons.emoji(ui, e, Rect::from_center_size(r.center(), Vec2::splat(24.0)));
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if resp.clicked() { hit = Some(e.clone()); }
    }
    hit
}

/// A radio mark at `c`: a ring in the row's text colour, or when selected a filled accent circle with a white dot.
fn radio_mark(ui: &mut egui::Ui, t: &Th, c: egui::Pos2, on: bool, col: Color32) {
    let p = ui.painter();
    if on { p.circle_filled(c, 9.0, t.accent); p.circle_stroke(c, 9.0, Stroke::new(1.0_f32, Color32::WHITE)); p.circle_filled(c, 4.0, Color32::WHITE); }
    else { p.circle_stroke(c, 8.0, Stroke::new(2.0_f32, col)); }
}

/// A slider row: the label at the top, a track under it filled up to `value` in the accent with a knob; returns the new value
/// while it is dragged or clicked.
#[allow(clippy::too_many_arguments)]
fn slider_row(ui: &mut egui::Ui, t: &Th, p: &Pal, id: egui::Id, row: Rect, label: &str, value: f32, fl: bool) -> Option<f32> {
    let pt = ui.painter().clone();
    pt.text(pos2(row.left() + if fl { 8.0 } else { 12.0 }, row.top() + 12.0), egui::Align2::LEFT_CENTER, label, F::Caption.font(), p.text2);
    let track = Rect::from_min_max(pos2(row.left() + if fl { 8.0 } else { 12.0 }, row.top() + 30.0), pos2(row.right() - if fl { 8.0 } else { 12.0 }, row.top() + 38.0));
    let resp = ui.interact(track.expand2(Vec2::new(4.0, 8.0)), id, Sense::click_and_drag());
    let v = match resp.interact_pointer_pos() { Some(pos) if resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on() => ((pos.x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0), _ => value };
    let accent = t.accent;
    let _ = fl;
    pt.rect_filled(track, 4.0, alpha(p.text, 0.25));
    pt.rect_filled(Rect::from_min_max(track.min, pos2(track.left() + track.width() * v, track.bottom())), 4.0, accent);
    let knob = Rect::from_center_size(pos2(track.left() + track.width() * v, track.center().y), Vec2::new(10.0, 20.0));
    pt.rect_filled(knob, 3.0, Color32::WHITE);
    if resp.hovered() || resp.dragged() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    ((v - value).abs() > 1e-4).then_some(v)
}

/// The rows a flat-look menu shows: disabled rows are left out (a disabled row that is the current choice stays, e.g. an
/// unplugged device that is still chosen), then separators at the ends or next to each other and titles with nothing under
/// them.
pub(crate) fn available(items: &[Entry]) -> Vec<Entry> {
    let kept: Vec<&Entry> = items.iter().filter(|e| !matches!(e, Entry::Item(it) if !it.enabled && !it.checked && it.radio != Some(true))).collect();
    let mut out: Vec<Entry> = Vec::new();
    for (i, e) in kept.iter().enumerate() {
        let next_is_row = || kept[i + 1..].iter().take_while(|n| !matches!(n, Entry::Sep | Entry::Title(_))).next().is_some();
        match e {
            Entry::Sep if out.is_empty() || matches!(out.last(), Some(Entry::Sep)) || !kept[i + 1..].iter().any(|n| !matches!(n, Entry::Sep)) => {}
            Entry::Title(_) if !next_is_row() => {}
            _ => out.push((*e).clone()),
        }
    }
    while matches!(out.last(), Some(Entry::Sep)) { out.pop(); }
    out
}

/// Discord's selected mark: a filled accent circle of radius `r` with a white tick.
pub(crate) fn round_check(ui: &mut egui::Ui, icons: &mut icons::Icons, t: &Th, c: egui::Pos2, r: f32) {
    ui.painter().circle_filled(c, r, t.accent);
    icons.paint(ui, "check-bold", Rect::from_center_size(c, Vec2::splat(r * 1.2)), Color32::WHITE);
}

#[derive(Clone)]
pub(crate) struct Button { pub id: String, pub label: String, pub primary: bool, pub danger: bool }
impl Button {
    pub(crate) fn primary(id: &str, label: &str) -> Self { Button { id: id.into(), label: label.into(), primary: true, danger: false } }
    pub(crate) fn danger(id: &str, label: &str) -> Self { Button { id: id.into(), label: label.into(), primary: true, danger: true } }
    pub(crate) fn secondary(id: &str, label: &str) -> Self { Button { id: id.into(), label: label.into(), primary: false, danger: false } }
}

/// A modal dialog: dimmed backdrop, centred card (min width 402, #000000, 1 px white @ 20 % border, radius 12),
/// title, text, optional extra content, pill buttons right-aligned. Returns the clicked button id; "cancel" for the X, Esc.
pub(crate) fn webex_dialog(ctx: &egui::Context, t: &Th, k: &str, title: &str, body: &str, content: Option<&mut dyn FnMut(&mut egui::Ui)>, buttons: &[Button]) -> Option<String> {
    webex_dialog_bg(ctx, t, k, title, body, content, buttons, None)
}
/// A dialog was drawn: while it gives no answer it stays open and owns Esc ([`esc_owned`]).
pub(super) fn dialog_drawn(ctx: &egui::Context, k: &str, result: &Option<String>) { note_esc_owner(ctx, &format!("dialog:{k}"), result.is_none()); }

/// `background-primary` of a plain dialog: #121212 dark, white light.
pub(crate) fn background_primary(t: &Th) -> Color32 { t.at(tok!("background-primary")) }

/// Gives dialog `k` a fixed card width (e.g. 568 for the status dialog); call before `webex_dialog*`.
pub(crate) fn set_dialog_width(ctx: &egui::Context, k: &str, w: f32) { ctx.data_mut(|d| d.insert_temp(dialog_width_id(k), w)); }
fn dialog_width_id(k: &str) -> egui::Id { egui::Id::new(("webex-dialog-w", k)) }

#[cfg(test)]
mod scroll_tests;

#[cfg(test)]
mod combo_tests;

mod dialog;
pub(crate) mod footer_dialog;
pub(crate) mod flat;
#[allow(unused_imports)]
pub(crate) use dialog::*;

#[cfg(test)]
mod esc_owner_tests {
    use super::*;

    /// One pass with `f` in it; then whether Esc belongs to a popup.
    fn pass(ctx: &egui::Context, f: impl FnMut(&egui::Context)) -> bool {
        let _ = ctx.run(egui::RawInput::default(), f);
        esc_owned(ctx)
    }

    #[test]
    fn an_open_menu_or_dialog_takes_esc_until_it_closes() {
        let ctx = egui::Context::default();
        assert!(!pass(&ctx, |_| {}));
        assert!(pass(&ctx, |c| note_esc_owner(c, "dropdown-x", true)), "open menu");
        assert!(!pass(&ctx, |c| note_esc_owner(c, "dropdown-x", false)), "closed by a click: the next Esc is the page's");
        assert!(pass(&ctx, |c| dialog_drawn(c, "sc-sign-out", &None)), "open dialog");
        assert!(esc_owned(&ctx), "open at the end of the previous pass: the Esc of this one is the dialog's");
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        assert!(!pass(&ctx, |_| {}), "a dialog no longer drawn lets Esc go");
    }
}
