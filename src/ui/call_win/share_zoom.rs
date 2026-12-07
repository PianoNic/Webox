//! Zoom into a received screen share (the call window's share stage and the share tile of a call inside its conversation).
//!
//! Like the official client's share view (`ShareZoomControlButtonGroup.qml`, `ContentShareScrollView.qml`): the scale is a
//! percentage of the picture fitted into the viewer (100 % = fitted, "Fit to viewer"), from 50 % to 500 %, with "Zoom out"
//! (-), the percentage (back to fitted) and "Zoom in" (+); while zoomed in the picture is dragged to move it and the arrow
//! keys move it too. Like common viewers also: Ctrl + mouse wheel and pinch zoom around the pointer, double-click switches
//! between fitted and actual size (one share pixel per screen pixel), Ctrl + = / Ctrl + - / Ctrl + 0 zoom in / out / fit.
//! The zoom stays while the share goes on and starts fitted again with the next share.
use super::*;
use egui::Pos2;

/// The scale's range (official: zoom out down to 50 %, zoom in up to 500 %).
pub(crate) const MIN: f32 = 0.5;
pub(crate) const MAX: f32 = 5.0;
/// The steps of the - / + buttons and keys.
const STEPS: [f32; 10] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0];
/// How far an arrow key moves the zoomed picture (points).
const ARROW_STEP: f32 = 60.0;
/// The control group (official: 115 x 28).
pub(crate) const CONTROLS: Vec2 = Vec2::new(115.0, 28.0);

/// The zoom of the received share: the scale (1 = fitted) and which point of the picture (0..1 each way) is in the middle
/// of the viewer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShareZoom { pub scale: f32, pub center: Vec2 }

impl Default for ShareZoom { fn default() -> Self { ShareZoom { scale: 1.0, center: Vec2::splat(0.5) } } }

impl ShareZoom {
    pub(crate) fn fitted(&self) -> bool { (self.scale - 1.0).abs() < 0.005 }
    /// The percentage the control group shows.
    pub(crate) fn percent(&self) -> u32 { (self.scale * 100.0).round() as u32 }

    /// Where the picture (`pic` pixels) goes in `stage`: fitted times the scale, centred where it is smaller than the stage,
    /// else moved by the pan. The caller clips to the stage.
    pub(crate) fn place(&self, pic: Vec2, stage: Rect) -> Rect {
        let disp = fit_size(pic, stage.size()) * self.scale;
        let c = clamp_center(self.center, disp, stage.size());
        Rect::from_center_size(stage.center() + (Vec2::splat(0.5) - c) * disp, disp)
    }

    /// The picture is larger than the stage in some direction (it can be moved).
    pub(crate) fn pannable(&self, pic: Vec2, stage: Rect) -> bool {
        let disp = fit_size(pic, stage.size()) * self.scale;
        disp.x > stage.width() + 0.5 || disp.y > stage.height() + 0.5
    }

    /// Zooms to `to` (clamped to the range) keeping the picture's point under `at` where it is.
    pub(crate) fn zoom_at(&mut self, to: f32, at: Pos2, pic: Vec2, stage: Rect) {
        let fit = fit_size(pic, stage.size());
        if fit.x <= 0.0 || fit.y <= 0.0 { return; }
        let to = to.clamp(MIN, MAX);
        let room = stage.size();
        let c = clamp_center(self.center, fit * self.scale, room);
        let off = at - stage.center();
        let under = c + off / (fit * self.scale);
        self.scale = to;
        self.center = clamp_center(under - off / (fit * to), fit * to, room);
    }

    /// Moves the picture by `d` points (a drag, an arrow key).
    pub(crate) fn pan(&mut self, d: Vec2, pic: Vec2, stage: Rect) {
        let disp = fit_size(pic, stage.size()) * self.scale;
        if disp.x <= 0.0 || disp.y <= 0.0 { return; }
        self.center = clamp_center(clamp_center(self.center, disp, stage.size()) - d / disp, disp, stage.size());
    }

    /// The next step of the - / + buttons from the current scale.
    pub(crate) fn step(scale: f32, up: bool) -> f32 {
        if up { STEPS.iter().copied().find(|s| *s > scale + 0.005).unwrap_or(MAX) } else { STEPS.iter().rev().copied().find(|s| *s < scale - 0.005).unwrap_or(MIN) }
    }

    /// The scale that shows one share pixel per screen pixel (`ppp`: physical pixels per point).
    pub(crate) fn actual(pic: Vec2, stage: Rect, ppp: f32) -> f32 {
        let fit = fit_size(pic, stage.size());
        if fit.x <= 0.0 || ppp <= 0.0 { return 1.0; }
        pic.x / ppp / fit.x
    }

    /// Double-click: fitted goes to actual size around `at` (or 200 % when that is about the fitted size), anything else back
    /// to fitted.
    pub(crate) fn toggle(&mut self, at: Pos2, pic: Vec2, stage: Rect, ppp: f32) {
        if !self.fitted() { *self = ShareZoom::default(); return; }
        let a = ShareZoom::actual(pic, stage, ppp);
        self.zoom_at(if (a - 1.0).abs() < 0.05 { 2.0 } else { a }, at, pic, stage);
    }
}

/// `c` limited so the picture (`disp`) covers the room where it is larger, centred where it is smaller.
fn clamp_center(c: Vec2, disp: Vec2, room: Vec2) -> Vec2 {
    let axis = |c: f32, d: f32, r: f32| if d <= r || d <= 0.0 { 0.5 } else { let h = r / (2.0 * d); crate::ui::clamp::clamp_safe(c, h, 1.0 - h) };
    Vec2::new(axis(c.x, disp.x, room.x), axis(c.y, disp.y, room.y))
}

/// What the keyboard asked for: zoom in / out / fit, a move.
#[derive(Clone, Copy, Debug, PartialEq)]
enum KeyAct { In, Out, Fit, Pan(Vec2) }

/// The zoom keys of this pass, taken out of the input so nothing else acts on them: Ctrl + = / + / - / 0, and the arrow keys
/// while zoomed in. `arrows`: the arrow keys count (the pointer is on the share).
fn take_keys(ctx: &egui::Context, arrows: bool) -> Vec<KeyAct> {
    use egui::{Key, Modifiers};
    let mut out = vec![];
    ctx.input_mut(|i| {
        for (k, a) in [(Key::Equals, KeyAct::In), (Key::Plus, KeyAct::In), (Key::Minus, KeyAct::Out), (Key::Num0, KeyAct::Fit)] {
            while i.consume_key(Modifiers::COMMAND, k) { out.push(a); }
        }
        if arrows {
            for (k, d) in [(Key::ArrowLeft, Vec2::new(ARROW_STEP, 0.0)), (Key::ArrowRight, Vec2::new(-ARROW_STEP, 0.0)), (Key::ArrowUp, Vec2::new(0.0, ARROW_STEP)), (Key::ArrowDown, Vec2::new(0.0, -ARROW_STEP))] {
                while i.consume_key(Modifiers::NONE, k) { out.push(KeyAct::Pan(d)); }
            }
        }
    });
    out
}

/// The zoom of the share view, where it was drawn last (for the keys, which the main window reads before it draws) and
/// whether that was in the main window (the call inside its conversation) or the call window.
#[derive(Default)]
pub(crate) struct ZoomUi { pub(crate) zoom: ShareZoom, last: Option<(Rect, Vec2)>, hovered: bool, in_main: bool }

impl App {
    /// The other side's share changed (another person, or it ended): the next share starts fitted.
    pub(crate) fn share_zoom_reset(&mut self) { self.call.share_zoom = Default::default(); }

    /// The keys of the share view in this window (`main`: the main window, where Ctrl + / - also set the text size, so they
    /// only zoom while the pointer is on the share; read before the shortcuts. The call window: Ctrl + / - / 0 always).
    /// Uses where the share was last drawn.
    pub(crate) fn share_zoom_keys(&mut self, ctx: &egui::Context, main: bool) {
        let z = &mut self.call.share_zoom;
        let Some((stage, pic)) = z.last else { return };
        if self.call.remote_share.is_none() { z.last = None; return; }
        if z.in_main != main || (main && (!z.hovered || ctx.wants_keyboard_input())) { return; }
        let pan = z.hovered && !ctx.wants_keyboard_input() && z.zoom.pannable(pic, stage);
        for a in take_keys(ctx, pan) {
            let c = stage.center();
            match a {
                KeyAct::In => z.zoom.zoom_at(ShareZoom::step(z.zoom.scale, true), c, pic, stage),
                KeyAct::Out => z.zoom.zoom_at(ShareZoom::step(z.zoom.scale, false), c, pic, stage),
                KeyAct::Fit => z.zoom = ShareZoom::default(),
                KeyAct::Pan(d) => z.zoom.pan(d, pic, stage),
            }
        }
    }

    /// Draws the share picture into `stage` with its zoom and handles the pointer: Ctrl + wheel / pinch zoom around the
    /// pointer, drag moves the zoomed picture, double-click switches fitted / actual size. `radius`: the stage's corners while
    /// the picture is fitted.
    pub(crate) fn share_picture(&mut self, ui: &mut egui::Ui, stage: Rect, tex: egui::TextureId, pic: Vec2, radius: f32, main: bool) {
        let resp = ui.interact(stage, ui.id().with("share-zoom"), Sense::click_and_drag());
        let ppp = ui.ctx().pixels_per_point();
        let z = &mut self.call.share_zoom;
        z.last = Some((stage, pic));
        z.in_main = main;
        z.hovered = ui.rect_contains_pointer(stage) || resp.dragged(); // also over the zoom group drawn on it
        if resp.hovered() {
            let (zd, at) = ui.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
            if (zd - 1.0).abs() > 1e-4 { z.zoom.zoom_at(z.zoom.scale * zd, at.unwrap_or(stage.center()), pic, stage); }
        }
        if resp.double_clicked() { z.zoom.toggle(resp.interact_pointer_pos().unwrap_or(stage.center()), pic, stage, ppp); }
        let pannable = z.zoom.pannable(pic, stage);
        if pannable && resp.dragged() { z.zoom.pan(resp.drag_delta(), pic, stage); }
        if pannable && (resp.hovered() || resp.dragged()) { ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab }); }
        let at = z.zoom.place(pic, stage);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if z.zoom.scale <= 1.0 { egui::Image::new(egui::load::SizedTexture::new(tex, at.size())).uv(uv).corner_radius(radius).paint_at(ui, at); }
        else { ui.painter().with_clip_rect(stage.intersect(ui.clip_rect())).image(tex, at, uv, Color32::WHITE); }
    }

    /// The zoom control group (official `ShareZoomControlButtonGroup`): "Zoom out", the percentage ("Fit to viewer", or
    /// "Actual size" while fitted), "Zoom in", in `r` (`CONTROLS` large). `on_dark`: drawn over the picture (white on a dark pill).
    pub(crate) fn share_zoom_controls(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, on_dark: bool) {
        let Some((stage, pic)) = self.call.share_zoom.last else { return };
        let fg = if on_dark { Color32::WHITE } else { t.text1 };
        if on_dark { ui.painter().rect_filled(r, r.height() / 2.0, Color32::from_black_alpha(150)); }
        let d = r.height();
        let z = self.call.share_zoom.zoom;
        let minus = crate::ui::call_toast::ghost_at(ui, &mut self.icons, t, "share-zoom-out", pos2(r.left() + d / 2.0, r.center().y), d, "minus-bold", fg).on_hover_text(tr("Zoom out"));
        let plus = crate::ui::call_toast::ghost_at(ui, &mut self.icons, t, "share-zoom-in", pos2(r.right() - d / 2.0, r.center().y), d, "plus-bold", fg).on_hover_text(tr("Zoom in"));
        let mid = Rect::from_min_max(pos2(r.left() + d, r.top()), pos2(r.right() - d, r.bottom()));
        let pct = ui.interact(mid, ui.id().with("share-zoom-fit"), Sense::click());
        if pct.hovered() || pct.has_focus() { ui.painter().rect_filled(mid, d / 2.0, if on_dark { Color32::from_white_alpha(40) } else { t.hover }); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        ui.painter().text(mid.center(), egui::Align2::CENTER_CENTER, format!("{}%", z.percent()), F::Secondary.font(), fg);
        let pct = pct.on_hover_text(if z.fitted() { tr("Actual size") } else { tr("Fit to viewer") });
        let zz = &mut self.call.share_zoom.zoom;
        if minus.clicked() && zz.scale > MIN + 0.005 { zz.zoom_at(ShareZoom::step(zz.scale, false), stage.center(), pic, stage); }
        if plus.clicked() && zz.scale < MAX - 0.005 { zz.zoom_at(ShareZoom::step(zz.scale, true), stage.center(), pic, stage); }
        if pct.clicked() { zz.toggle(stage.center(), pic, stage, ui.ctx().pixels_per_point()); }
    }

    /// The pointer is on the share or it is zoomed (the inline tile shows its zoom group then).
    pub(crate) fn share_zoom_active(&self) -> bool { self.call.share_zoom.hovered || !self.call.share_zoom.zoom.fitted() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIC: Vec2 = Vec2::new(1920.0, 1080.0);
    fn stage() -> Rect { Rect::from_min_size(pos2(100.0, 50.0), Vec2::new(960.0, 540.0)) }

    /// A stage of no size, a negative one (a collapsed call stage) or NaN keeps the centre without panicking.
    #[test]
    fn empty_or_nan_stage_does_not_panic() {
        for room in [Vec2::ZERO, Vec2::new(-100.5, -40.0), Vec2::splat(f32::NAN), Vec2::new(10.0, f32::NAN)] {
            let c = clamp_center(Vec2::new(0.3, 0.9), PIC, room);
            assert!(!c.x.is_nan() && !c.y.is_nan(), "{room:?}: {c:?}");
        }
    }

    #[test]
    fn fitted_by_default_and_centred() {
        let z = ShareZoom::default();
        assert!(z.fitted());
        assert_eq!(z.percent(), 100);
        assert_eq!(z.place(PIC, stage()), stage());
        assert!(!z.pannable(PIC, stage()));
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer() {
        let mut z = ShareZoom::default();
        let at = pos2(300.0, 200.0);
        let under = |z: &ShareZoom| { let r = z.place(PIC, stage()); (at - r.min) / r.size() };
        let before = under(&z);
        z.zoom_at(2.0, at, PIC, stage());
        assert_eq!(z.percent(), 200);
        let after = under(&z);
        assert!((before - after).length() < 1e-4, "{before:?} {after:?}");
        assert!(z.place(PIC, stage()).contains_rect(stage()), "zoomed in, the picture covers the stage");
    }

    #[test]
    fn the_range_is_50_to_500_percent() {
        let mut z = ShareZoom::default();
        z.zoom_at(20.0, stage().center(), PIC, stage());
        assert_eq!(z.percent(), 500);
        z.zoom_at(0.1, stage().center(), PIC, stage());
        assert_eq!(z.percent(), 50);
        assert_eq!(z.place(PIC, stage()).center(), stage().center(), "smaller than the stage: centred");
        assert!(!z.pannable(PIC, stage()));
    }

    #[test]
    fn steps_of_the_buttons() {
        assert_eq!(ShareZoom::step(1.0, true), 1.25);
        assert_eq!(ShareZoom::step(1.0, false), 0.75);
        assert_eq!(ShareZoom::step(1.1, true), 1.25, "from between two steps: the next one");
        assert_eq!(ShareZoom::step(1.1, false), 1.0);
        assert_eq!(ShareZoom::step(5.0, true), MAX);
        assert_eq!(ShareZoom::step(0.5, false), MIN);
    }

    #[test]
    fn panning_stops_at_the_edges() {
        let mut z = ShareZoom::default();
        z.zoom_at(2.0, stage().center(), PIC, stage());
        assert!(z.pannable(PIC, stage()));
        z.pan(Vec2::new(10_000.0, 10_000.0), PIC, stage()); // dragged far right / down: the top left corner shows
        let r = z.place(PIC, stage());
        assert!((r.min - stage().min).length() < 0.01, "{r:?}");
        z.pan(Vec2::new(-10_000.0, -10_000.0), PIC, stage());
        let r = z.place(PIC, stage());
        assert!((r.max - stage().max).length() < 0.01, "{r:?}");
    }

    #[test]
    fn double_click_switches_fitted_and_actual_size() {
        let mut z = ShareZoom::default();
        z.toggle(stage().center(), PIC, stage(), 1.0);
        assert_eq!(z.percent(), 200, "1920 px in a 960 pt stage at 1 px per pt");
        assert_eq!(z.place(PIC, stage()).size(), PIC, "one share pixel per screen pixel");
        z.toggle(stage().center(), PIC, stage(), 1.0);
        assert_eq!(z, ShareZoom::default(), "back to fitted");
        // at 2 px per pt the fitted picture is already actual size: 200 % instead
        z.toggle(stage().center(), PIC, stage(), 2.0);
        assert_eq!(z.percent(), 200);
    }

    #[test]
    fn keys_zoom_and_fit() {
        let ctx = egui::Context::default();
        let key = |k| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND };
        let input = egui::RawInput { events: vec![key(egui::Key::Equals), key(egui::Key::Plus), key(egui::Key::Minus), key(egui::Key::Num0)], ..Default::default() };
        ctx.begin_pass(input);
        assert_eq!(take_keys(&ctx, false), [KeyAct::In, KeyAct::In, KeyAct::Out, KeyAct::Fit]);
        assert!(take_keys(&ctx, false).is_empty(), "taken: the text size shortcut doesn't see them");
        let _ = ctx.end_pass();
    }
}
