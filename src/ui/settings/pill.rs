//! The pill look of the settings controls (`settings_page` variant `controls: pill`): the kit's controls draw through these
//! while a layout asks for it, so the pages stay the same code with the same behaviour.
//!
//! Metrics: a switch 40 × 24 (radius 12) with an 18 px knob that carries a check (on) or a cross (off), label 16 left and the
//! switch on the right; radio options as cards (padding 10, radius 4, 8 apart, ring 18 / 2 px, dot 10); slider track 8
//! (radius 4) with a 10 × 24 grabber (radius 3); buttons 32 / 28 high, radius 4; section headers 12 px bold capitals with
//! 0.24 letter spacing, sections 20 + divider + 20 apart. Colours are the `settings.*` values (ui/theme/values.rs), which
//! default to the theme's roles.
use crate::*;
use std::cell::Cell;

thread_local! { static ON: Cell<bool> = const { Cell::new(false) }; }

/// Turns the pill look on for the controls drawn until it is turned off (the Settings tab around its pages).
pub(crate) fn set(on: bool) { ON.with(|c| c.set(on)) }
/// Whether the settings controls draw in the pill look.
#[inline]
pub(crate) fn on() -> bool { ON.with(|c| c.get()) }

fn bold(px: f32) -> FontId { FontId::new(px, egui::FontFamily::Name("bold".into())) }
fn mix(a: Color32, b: Color32, k: f32) -> Color32 { a.lerp_to_gamma(b, k.clamp(0.0, 1.0)) }

/// A category or section header: small bold capitals, letter-spaced.
pub(crate) fn caps(ui: &mut egui::Ui, t: &Th, text: &str) {
    let g = caps_galley(ui, t, text, ui.available_width());
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), g.size().y), Sense::hover());
    ui.painter().galley(r.min, g, t.text2);
}
pub(crate) fn caps_galley(ui: &egui::Ui, t: &Th, text: &str, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(&text.to_uppercase(), 0.0, egui::TextFormat { font_id: bold(12.0), color: t.c(C::SettingsHeader), extra_letter_spacing: 0.24, ..Default::default() });
    job.wrap.max_width = width.max(20.0);
    ui.fonts(|f| f.layout_job(job))
}

/// A one-pixel divider across the available width.
pub(crate) fn divider(ui: &mut egui::Ui, t: &Th) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, 0.0, t.c(C::SettingsDivider));
}

/// A section: divider (not before the first), header, description, content.
pub(crate) fn section(ui: &mut egui::Ui, t: &Th, title: &str, desc: &str, first: bool, add: impl FnOnce(&mut egui::Ui)) {
    if !first { ui.add_space(20.0); divider(ui, t); ui.add_space(20.0); }
    if !title.is_empty() { caps(ui, t, title); ui.add_space(8.0); }
    if !desc.is_empty() { super::kit::text_block(ui, desc, 14.0, t.text2, 0.0); ui.add_space(8.0); }
    add(ui);
}

/// The switch itself in `r` (40 × 24); `k` 0 = off .. 1 = on.
/// Without `ic` (a caller with no icon set at hand) the knob is plain.
pub(crate) fn switch(ui: &egui::Ui, ic: Option<&mut icons::Icons>, t: &Th, r: Rect, k: f32, enabled: bool) {
    let (on, off) = (t.c(C::SettingsToggleOn), t.c(C::SettingsToggleOff));
    let fade = if enabled { 1.0 } else { 0.5 };
    let track = mix(off, on, k);
    ui.painter().rect_filled(r, r.height() / 2.0, alpha(track, fade));
    let knob = pos2(egui::lerp(r.left() + 12.0..=r.right() - 12.0, k), r.center().y);
    ui.painter().circle_filled(knob, 9.0, alpha(t.c(C::SettingsToggleKnob), fade));
    let (icon, size) = if k >= 0.5 { ("check-bold", 12.0) } else { ("cancel-bold", 9.0) };
    if let Some(ic) = ic { ic.paint(ui, icon, Rect::from_center_size(knob, Vec2::splat(size)), alpha(track, fade)); }
}

/// A switch row: label on the left (wrapping), the switch on the right. True when toggled.
pub(crate) fn check(ui: &mut egui::Ui, ic: &mut icons::Icons, t: &Th, label: &str, v: &mut bool, enabled: bool, child: bool) -> bool {
    let indent = if child { 24.0 } else { 0.0 };
    let width = ui.available_width();
    let col = if enabled { t.text1 } else { alpha(t.text1, 0.5) };
    let g = ui.painter().layout(label.to_string(), F::Title.font(), col, (width - indent - 40.0 - 16.0).max(40.0));
    let line = g.rows.first().map_or(20.0, |r| r.height());
    let h = g.size().y.max(24.0) + 8.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(width, h), if enabled { Sense::click() } else { Sense::hover() });
    let changed = enabled && resp.clicked();
    if changed { *v = !*v; }
    let k = ui.ctx().animate_bool_with_time(resp.id.with("switch"), *v, 0.12);
    switch(ui, Some(ic), t, Rect::from_min_size(pos2(r.right() - 40.0, r.top() + 4.0), Vec2::new(40.0, 24.0)), k, enabled);
    ui.painter().galley(pos2(r.left() + indent, r.top() + 4.0 + ((24.0 - line) / 2.0).max(0.0)), g, col);
    if resp.has_focus() { ui.painter().rect_stroke(Rect::from_min_size(pos2(r.right() - 40.0, r.top() + 4.0), Vec2::new(40.0, 24.0)).expand(2.0), 14.0, Stroke::new(2.0_f32, t.focus), egui::StrokeKind::Outside); }
    if enabled && resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    changed
}

/// A switch row whose label is followed by a more-info button.
pub(crate) fn check_more(ui: &mut egui::Ui, ic: &mut icons::Icons, t: &Th, label: &str, v: &mut bool, info: &str) -> bool {
    let width = ui.available_width();
    let g = ui.painter().layout_no_wrap(label.to_string(), F::Title.font(), t.text1);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let changed = resp.clicked();
    if changed { *v = !*v; }
    let k = ui.ctx().animate_bool_with_time(resp.id.with("switch"), *v, 0.12);
    switch(ui, Some(ic), t, Rect::from_min_size(pos2(r.right() - 40.0, r.top() + 4.0), Vec2::new(40.0, 24.0)), k, true);
    let lw = g.size().x.min(width - 40.0 - 16.0 - 24.0);
    crate::ui::chrome::fit_text(ui.painter(), r.left(), r.center().y, label, F::Title.font(), t.text1, lw + 1.0);
    let ir = Rect::from_center_size(pos2(r.left() + lw + 14.0, r.center().y), Vec2::splat(20.0));
    let ih = ui.interact(ir, resp.id.with("info"), Sense::hover());
    ic.paint(ui, "info_16", Rect::from_center_size(ir.center(), Vec2::splat(14.0)), if ih.hovered() { t.text1 } else { t.text2 });
    let info = info.to_string();
    ih.on_hover_ui(move |ui| { ui.set_max_width(320.0); ui.label(RichText::new(info).size(super::kit::SECOND)); });
    changed
}

/// A radio option as a card. True when it was picked.
pub(crate) fn radio(ui: &mut egui::Ui, t: &Th, label: &str, selected: bool, desc: &str) -> bool {
    let width = ui.available_width();
    let pad = 10.0;
    let g = ui.painter().layout(label.to_string(), F::Title.font(), t.text1, (width - 2.0 * pad - 32.0).max(40.0));
    let dg = (!desc.is_empty()).then(|| ui.painter().layout(desc.to_string(), FontId::proportional(14.0), t.text2, (width - 2.0 * pad - 32.0).max(40.0)));
    let body = g.size().y + dg.as_ref().map_or(0.0, |d| d.size().y + 2.0);
    let h = body.max(20.0) + 2.0 * pad;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(width, h), Sense::click());
    let fill = if selected { t.c(C::SettingsRadioSelected) } else if resp.hovered() { t.c(C::SettingsRadioHover) } else { t.c(C::SettingsRadio) };
    let p = ui.painter();
    p.rect_filled(r, 4.0, fill);
    let c = pos2(r.left() + pad + 10.0, r.top() + pad + 10.0);
    if selected {
        p.circle_stroke(c, 9.0, Stroke::new(2.0_f32, t.c(C::SettingsRadioRing)));
        p.circle_filled(c, 5.0, t.c(C::SettingsRadioRing));
    } else {
        p.circle_stroke(c, 9.0, Stroke::new(2.0_f32, t.text2));
    }
    let tx = r.left() + pad + 32.0;
    let ty = r.top() + pad + ((20.0 - g.rows.first().map_or(20.0, |x| x.height())) / 2.0).max(0.0);
    let gh = g.size().y;
    p.galley(pos2(tx, ty), g, t.text1);
    if let Some(d) = dg { p.galley(pos2(tx, ty + gh + 2.0), d, t.text2); }
    if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    ui.add_space(8.0);
    resp.clicked() && !selected
}

/// A slider: an 8 px track, filled up to a 10 × 24 grabber. True on change.
pub(crate) fn slider(ui: &mut egui::Ui, t: &Th, v: &mut f32, from: f32, to: f32, steps: usize, width: f32) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(width.min(ui.available_width()), 24.0), Sense::click_and_drag());
    let (x0, x1) = (r.left() + 5.0, r.right() - 5.0);
    let before = *v;
    if let Some(pos) = resp.interact_pointer_pos() { if resp.dragged() || resp.clicked() {
        let mut f = ((pos.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
        if steps > 1 { f = (f * (steps - 1) as f32).round() / (steps - 1) as f32; }
        *v = from + f * (to - from);
    } }
    let f = ((*v - from) / (to - from)).clamp(0.0, 1.0);
    let hx = x0 + f * (x1 - x0);
    let p = ui.painter();
    p.rect_filled(Rect::from_min_max(pos2(x0, r.center().y - 4.0), pos2(x1, r.center().y + 4.0)), 4.0, t.c(C::SettingsSliderTrack));
    p.rect_filled(Rect::from_min_max(pos2(x0, r.center().y - 4.0), pos2(hx, r.center().y + 4.0)), 4.0, t.c(C::SettingsSliderFill));
    let gr = Rect::from_center_size(pos2(hx, r.center().y), Vec2::new(10.0, 24.0));
    p.rect_filled(gr, 3.0, t.c(C::SettingsSliderGrabber));
    p.rect_stroke(gr, 3.0, Stroke::new(1.0_f32, Color32::from_black_alpha(if resp.dragged() { 90 } else { 50 })), egui::StrokeKind::Inside);
    (*v - before).abs() > f32::EPSILON
}

/// A filled button: secondary (grey) or primary (accent). `small` = 28 high, else 32.
pub(crate) fn button(ui: &mut egui::Ui, t: &Th, label: &str, small: bool, enabled: bool, primary: bool) -> egui::Response {
    let h = if small { 32.0 } else { 28.0 };
    let font = semibold(14.0);
    let w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), t.text1).size().x) + 32.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), if enabled { Sense::click() } else { Sense::hover() });
    let fill = if primary {
        let a = t.c(C::SettingsPrimary);
        if !enabled { alpha(a, 0.5) } else if resp.is_pointer_button_down_on() { mix(a, Color32::BLACK, 0.25) } else if resp.hovered() { mix(a, Color32::BLACK, 0.12) } else { a }
    } else if !enabled { alpha(t.c(C::SettingsButton), 0.5) } else if resp.hovered() || resp.is_pointer_button_down_on() { t.c(C::SettingsButtonHover) } else { t.c(C::SettingsButton) };
    ui.painter().rect_filled(r, 4.0, fill);
    let tc = if primary { Color32::WHITE } else { t.text1 };
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, font, if enabled { tc } else { alpha(tc, 0.5) });
    if enabled && resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    resp
}

/// A text field (32 high, radius 4, the input colour, an accent outline while focused).
pub(crate) fn text_field(ui: &mut egui::Ui, t: &Th, text: &mut String, hint: &str, width: f32) -> egui::Response {
    let (r, _) = ui.allocate_exact_size(Vec2::new(width.min(ui.available_width()), 32.0), Sense::hover());
    ui.painter().rect_filled(r, 4.0, t.c(C::SettingsInput));
    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(Vec2::new(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let resp = c.add(egui::TextEdit::singleline(text).frame(false).margin(Vec2::ZERO).hint_text(RichText::new(hint).color(t.text2).size(14.0)).font(FontId::proportional(14.0)).desired_width(r.width() - 20.0));
    if resp.has_focus() { ui.painter().rect_stroke(r, 4.0, Stroke::new(1.0_f32, t.accent), egui::StrokeKind::Inside); }
    resp
}
