//! Dialogs in the footer look, for theme packages with `"dialog": "footer"` (ui/look.rs): the window dimmed
//! (`dialog.backdrop`; a click on it closes the dialog like its X), a borderless card (`dialog.background`, `dialog.radius`, a
//! soft shadow) `dialog.width` wide unless the caller set a width, a left-aligned `font.dialog_title` title with a plain close X
//! at the top right (`dialog.close.icon`, brighter on hover), `font.dialog_body` text in `dialog.body.text`, the caller's
//! content with filled text fields (`dialog.input.*`), and a footer strip (`dialog.footer.background`) with the buttons at the
//! right: secondary ones as text buttons (`dialog.button.secondary.text`) that underline on hover, the primary as a filled
//! `dialog.button.radius` rectangle (`dialog.button.primary.*`, destructive ones `dialog.button.danger.*`), all
//! `dialog.button.height` high. Every value is a theme value (ui/theme/values.rs), so a theme recolours or resizes it.
use super::*;

/// Whether dialogs draw in the footer look.
pub(crate) fn on() -> bool { crate::ui::look::get().dialog_footer }

thread_local! { static BODY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// Whether a footer-look dialog's content is being drawn (its combo boxes take the filled field look).
pub(crate) fn in_body() -> bool { BODY.with(|b| b.get()) }

/// The inner margin of a text field inside a dialog: egui's default, or the roomier filled field of the footer look.
pub(crate) fn input_margin() -> egui::Margin { if on() { egui::Margin::symmetric(10, 10) } else { egui::Margin::symmetric(4, 2) } }

/// The buttons from left to right: secondary actions first, then the primary (or destructive) ones.
pub(super) fn order(buttons: &[Button]) -> Vec<&Button> {
    buttons.iter().filter(|b| !b.primary).chain(buttons.iter().filter(|b| b.primary)).collect()
}

fn radius_u8(x: f32) -> u8 { x.round().clamp(0.0, 255.0) as u8 }
fn semibold(px: f32) -> FontId { FontId::new(px, egui::FontFamily::Name("semibold".into())) }

/// The look of the text fields (and other framed widgets) a dialog's content draws: filled, no border, no focus ring.
pub(crate) fn input_visuals(ui: &mut egui::Ui, t: &Th) {
    let r = egui::CornerRadius::same(radius_u8(L::DialogInputRadius.get()));
    let v = ui.visuals_mut();
    v.extreme_bg_color = t.c(C::DialogInput);
    v.selection.stroke = Stroke::NONE;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_stroke = Stroke::NONE;
        w.corner_radius = r;
        w.expansion = 0.0;
    }
    v.widgets.inactive.fg_stroke.color = t.c(C::DialogInputText);
}

/// [`webex_dialog`] in the footer look. Returns the clicked button's id; "cancel" for the X, Esc and a click outside.
pub(super) fn show(ctx: &egui::Context, t: &Th, k: &str, title: &str, body: &str, content: Option<&mut dyn FnMut(&mut egui::Ui)>, buttons: &[Button]) -> Option<String> {
    let screen = ctx.screen_rect();
    let mut result: Option<String> = None;
    let (pad, radius) = (L::DialogPad.get(), L::DialogRadius.get());
    let bfont = semibold(F::DialogButton.px());
    egui::Area::new(egui::Id::new(("webex-dialog-dim", k))).fixed_pos(screen.min).order(egui::Order::Foreground).show(ctx, |ui| {
        ui.painter().rect_filled(screen, 0.0, t.c(C::DialogBackdrop));
        if ui.allocate_rect(screen, Sense::click_and_drag()).clicked() { result = Some("cancel".into()); }
    });
    let order = order(buttons);
    let bw = |b: &Button| (ctx.fonts(|f| f.layout_no_wrap(b.label.clone(), bfont.clone(), Color32::WHITE).size().x) + 32.0).max(L::DialogButtonMin.get());
    let need = order.iter().map(|b| bw(b) + 8.0).sum::<f32>() + 2.0 * pad;
    let w = ctx.data(|d| d.get_temp::<f32>(dialog_width_id(k))).unwrap_or(L::DialogWidth.get().max(need)).min(screen.width() - 32.0).max(200.0);
    let rr = radius_u8(radius);
    let m = |l: f32, r: f32, tp: f32, b: f32| egui::Margin { left: l as i8, right: r as i8, top: tp as i8, bottom: b as i8 };
    egui::Area::new(egui::Id::new(("webex-dialog", k))).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Tooltip).show(ctx, |ui| {
        let frame = egui::Frame::default().fill(t.c(C::DialogBackground)).corner_radius(radius)
            .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 90 }) });
        let card = frame.show(ui, |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = 0.0;
            // Header: the title, clear of the close X.
            egui::Frame::NONE.inner_margin(m(pad, pad + 32.0, pad, 0.0)).show(ui, |ui| {
                ui.set_width(w - 2.0 * pad - 32.0);
                ui.add(egui::Label::new(RichText::new(title).font(semibold(F::DialogTitle.px())).color(t.c(C::DialogTitle))).wrap());
            });
            // Body: the text, then the caller's content.
            egui::Frame::NONE.inner_margin(m(pad, pad, 8.0, pad + 4.0)).show(ui, |ui| {
                ui.set_width(w - 2.0 * pad);
                ui.spacing_mut().item_spacing.y = 4.0;
                if !body.is_empty() { ui.add(egui::Label::new(RichText::new(body).size(F::DialogBody.px()).color(t.c(C::DialogText))).wrap()); }
                if let Some(f) = content {
                    if !body.is_empty() { ui.add_space(12.0); }
                    BODY.with(|b| b.set(true));
                    ui.scope(|ui| { input_visuals(ui, t); f(ui); });
                    BODY.with(|b| b.set(false));
                }
            });
            // The footer strip with the buttons at the right.
            if order.is_empty() { return; }
            egui::Frame::NONE.fill(t.c(C::DialogFooter)).corner_radius(egui::CornerRadius { nw: 0, ne: 0, sw: rr, se: rr }).inner_margin(m(pad, pad, pad, pad)).show(ui, |ui| {
                ui.set_width(w - 2.0 * pad);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for b in order.iter().rev() {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(bw(b), L::DialogButtonHeight.get()), Sense::click());
                        let hov = resp.hovered();
                        if hov { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                        let fg = if b.primary {
                            let fill = match (b.danger, hov) {
                                (true, false) => t.c(C::DialogDanger), (true, true) => t.c(C::DialogDangerHover),
                                (false, false) => t.c(C::DialogPrimary), (false, true) => t.c(C::DialogPrimaryHover),
                            };
                            ui.painter().rect_filled(r, L::DialogButtonRadius.get(), fill);
                            if b.danger { Color32::WHITE } else { t.c(C::DialogPrimaryText) }
                        } else { t.c(C::DialogLinkText) };
                        let g = ui.painter().layout_no_wrap(b.label.clone(), bfont.clone(), fg);
                        let at = r.center() - g.size() / 2.0;
                        if hov && !b.primary { // the text button underlines on hover
                            let y = at.y + g.size().y - 1.0;
                            ui.painter().line_segment([pos2(at.x, y), pos2(at.x + g.size().x, y)], Stroke::new(1.0_f32, fg));
                        }
                        ui.painter().galley(at, g, fg);
                        if resp.clicked() { result = Some(b.id.clone()); }
                    }
                });
            });
        });
        // The close X: a plain muted glyph at the top right that brightens on hover.
        let c = pos2(card.response.rect.right() - pad - 12.0, card.response.rect.top() + pad + 12.0);
        let x = ui.interact(Rect::from_center_size(c, Vec2::splat(24.0)), egui::Id::new(("webex-dialog-x", k)), Sense::click());
        if x.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
        let col = if x.hovered() { t.c(C::DialogCloseHover) } else { t.c(C::DialogClose) };
        let d = 6.0;
        ui.painter().line_segment([c - Vec2::splat(d), c + Vec2::splat(d)], Stroke::new(2.0_f32, col));
        ui.painter().line_segment([c + Vec2::new(-d, d), c + Vec2::new(d, -d)], Stroke::new(2.0_f32, col));
        if x.clicked() { result = Some("cancel".into()); }
    });
    if result.is_none() && ctx.input(|i| i.key_pressed(Key::Escape)) { result = Some("cancel".into()); }
    super::dialog_drawn(ctx, k, &result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_primary_action_ends_up_at_the_right() {
        let b = [Button::primary("save", "Save"), Button::secondary("cancel", "Cancel"), Button::danger("del", "Delete")];
        let ids: Vec<&str> = order(&b).iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["cancel", "save", "del"]);
    }

    #[test]
    fn the_footer_look_follows_the_theme_switch() {
        crate::ui::look::set(crate::ui::look::Look { dialog_footer: true, ..Default::default() });
        assert!(on());
        assert_eq!(input_margin(), egui::Margin::symmetric(10, 10));
        crate::ui::look::set(crate::ui::look::Look::default());
        assert!(!on());
        assert_eq!(input_margin(), egui::Margin::symmetric(4, 2));
    }
}
