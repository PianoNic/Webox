//! The floating hover toolbar of the chat-app look (`conversation` variant `toolbar: float`, WebCord and Discord), Discord's:
//! a small bar 16 pt from the message's right edge that overlaps its top edge by half its height, on the toolbar surface with a
//! 1 pt border, radius 8 and a soft shadow. From the left: the three most recently used reactions (24 pt emoji in 32 pt
//! buttons; a click reacts), a thin separator, then Add reaction, Edit (my own messages), Quote, Forward and More, 32 pt
//! buttons with 20 pt icons (the theme's own icons by name, else Momentum's); a button under the pointer gets a lighter fill
//! with radius 4, each has a tooltip. Quote (Discord's Reply arrow) puts the message into the composer's quote banner like
//! the menu's "Quote message"; Reply in thread stays in More. Settings > Customize the interface hides buttons as in Webex's
//! bar (its Reply to thread entry hides Quote here); More always stays.
use super::*;
use crate::ui::widgets::tr;

/// Button side, icon and emoji size, padding inside the border, the separator's width, distance from the message's right edge.
const BTN: f32 = 32.0;
const ICON: f32 = 20.0;
const EMOJI: f32 = 24.0;
const PAD: f32 = 2.0;
const SEP_W: f32 = 9.0;
const RIGHT: f32 = 16.0;

/// The bar's width for `quick` quick reactions and `buttons` icon buttons: the buttons, the separator when there are quick
/// reactions, and the padding on both sides.
pub(super) fn bar_width(quick: usize, buttons: usize) -> f32 {
    (quick + buttons) as f32 * BTN + if quick > 0 { SEP_W } else { 0.0 } + 2.0 * PAD
}

/// The bar's top left for a message box `boxr`: `RIGHT` from its right edge, centred on its top edge (half above it), never
/// above `list_top` (the top of the message area).
pub(super) fn bar_pos(boxr: Rect, w: f32, list_top: f32) -> egui::Pos2 {
    let h = BTN + 2.0 * PAD;
    pos2(boxr.right() - RIGHT - w, (boxr.top() - h / 2.0).max(list_top + 1.0))
}

impl App {
    /// Whether the layout asks for the floating hover toolbar (`conversation` variant `toolbar: float`).
    pub(crate) fn float_toolbar(&self) -> bool { self.layout.variant(crate::ui::layout::Component::Conversation, "toolbar") == "float" }

    /// The floating hover toolbar (see the module) of message `m` in space `id`, its box `boxr`. Returns the "···" button's
    /// rect for its menu.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn message_toolbar_float(&mut self, ui: &mut egui::Ui, t: &Th, id: &str, m: &Message, boxr: Rect, bar_key: Id, list_top: f32, k_more: &str) -> Rect {
        let g = &crate::ui::customize::MSG_BAR;
        let on = |id: &str| self.ui_shown(g, id);
        let (react, edit, quote, fwd) = (on("react"), m.mine && on("edit"), on("reply"), on("forward"));
        let quick = if on("quick") { self.recent_reactions(3) } else { Vec::new() };
        let buttons = usize::from(react) + usize::from(edit) + usize::from(quote) + usize::from(fwd) + 1;
        let w = bar_width(quick.len(), buttons);
        let h = BTN + 2.0 * PAD;
        let pos = bar_pos(boxr, w, list_top);
        let ctx = ui.ctx().clone();
        ctx.data_mut(|d| d.insert_temp(bar_key, Rect::from_min_size(pos, Vec2::new(w, h)).expand(2.0)));
        let bar_layer = toolbar_layer(id, &m.id, cur_seq(ui.ctx()));
        crate::ui::scroll_route::scroll_passthrough(&ctx, bar_layer); // the wheel over the bar scrolls the list
        crate::ui::type_focus::passive(&ctx, bar_layer); // not a popup: typing still goes to the composer
        let (bg, border, hover) = (t.c(C::ToolbarBg), t.c(C::ToolbarBorder), t.c(C::ToolbarButtonHover));
        let mut more_rect = Rect::NOTHING;
        egui::Area::new(bar_layer.id).fixed_pos(pos).order(bar_layer.order).show(&ctx, |ui| {
            let (bar, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
            let p = ui.painter().clone();
            p.add(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(if t.light { 30 } else { 70 }) }.as_shape(bar, 8.0));
            p.rect_filled(bar, 8.0, bg);
            let mut x = bar.left() + PAD;
            let seq = cur_seq(ui.ctx());
            let button = |s: &mut Self, ui: &mut egui::Ui, x: &mut f32, icon: Option<&'static str>, emo: Option<&str>, tip: &str| -> egui::Response {
                let r = Rect::from_min_size(pos2(*x, bar.top() + PAD), Vec2::splat(BTN));
                *x += BTN;
                let resp = ui.interact(r, Id::new(("tbf", id, &m.id, r.left().to_bits(), seq)), Sense::click());
                let on = resp.hovered() || resp.is_pointer_button_down_on();
                if on { ui.painter().rect_filled(r, 4.0, hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                if let Some(e) = emo {
                    let er = Rect::from_center_size(r.center(), Vec2::splat(EMOJI));
                    if !s.icons.emoji(ui, e, er) { ui.painter().text(er.center(), Align2::CENTER_CENTER, e, FontId::proportional(EMOJI - 4.0), t.text1); }
                }
                if let Some(n) = icon { s.icons.paint(ui, n, Rect::from_center_size(r.center(), Vec2::splat(ICON)), if on { t.text1 } else { t.text2 }); }
                resp.on_hover_text(tip)
            };
            for e in &quick {
                if button(self, ui, &mut x, None, Some(e), &crate::trq!("React with {{0}}", e)).clicked() {
                    self.emoji_record(e);
                    self.toggle_reaction(&m.id, &reaction_name(e));
                }
            }
            if !quick.is_empty() {
                p.vline(x + SEP_W / 2.0, (bar.top() + PAD + 8.0)..=(bar.bottom() - PAD - 8.0), Stroke::new(1.0_f32, border));
                x += SEP_W;
            }
            if react {
                let add = button(self, ui, &mut x, Some("reactions-regular"), None, tr("Add reaction"));
                let shot_open = self.shot.is_some() && self.frames == 6 && std::env::var("WEBOX_SHOT_REACT_PICKER").is_ok(); // screenshot check only
                if add.clicked() || shot_open { self.open_reaction_picker(&ctx, &m.id, add.rect); }
            }
            if edit && button(self, ui, &mut x, Some("edit-regular"), None, &format!("{} ({})", tr("Edit"), tr("Shift+Up arrow"))).clicked() { self.start_edit(m); }
            if quote && button(self, ui, &mut x, Some("reply-regular"), None, tr("Quote")).clicked() { self.quote_message(&ctx, id, m); }
            if fwd && button(self, ui, &mut x, Some("forward-message-regular"), None, tr("Forward")).clicked() { self.forward_text = Some(m.text.clone()); }
            let more = button(self, ui, &mut x, Some("more-regular"), None, tr("More"));
            if more.clicked() {
                menu::menu_toggle(&ctx, k_more);
                menu::menu_close(&ctx, &super::ctx_menu::remind_key(k_more));
                menu::menu_close(&ctx, &super::ctx_menu::react_key(k_more));
                if menu::menu_is_open(&ctx, k_more) { self.message_menu_opened(&ctx, id, m, k_more); }
            }
            more_rect = more.rect;
            p.rect_stroke(bar, 8.0, Stroke::new(1.0_f32, border), StrokeKind::Inside);
        });
        more_rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_geometry() {
        // Three quick reactions, the separator, Add reaction, Quote, Forward, More: 7 buttons of 32, 9 for the separator, 2 + 2.
        assert_eq!(bar_width(3, 4), 7.0 * 32.0 + 9.0 + 4.0);
        // My own message adds Edit; without quick reactions there is no separator.
        assert_eq!(bar_width(3, 5) - bar_width(3, 4), 32.0);
        assert_eq!(bar_width(0, 1), 32.0 + 4.0);
        // 16 from the right edge, half of its 36 above the message's top edge, never above the message area.
        let boxr = Rect::from_min_max(pos2(0.0, 200.0), pos2(800.0, 260.0));
        assert_eq!(bar_pos(boxr, 100.0, 0.0), pos2(800.0 - 16.0 - 100.0, 200.0 - 18.0));
        assert_eq!(bar_pos(boxr, 100.0, 195.0).y, 196.0);
    }
}
