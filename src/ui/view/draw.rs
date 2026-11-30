//! Lays a compiled view out and paints it, every frame, from the compiled tree: no JSON, no lookups by name. Text sizes come
//! from egui's galley cache. Interaction follows egui's rules: a child drawn after its parent is on top of it, so a button in
//! a row takes the click and the row does not.
use super::{Align, Axis, Fire, Kind, Node};
use crate::ui::theme::Th;
use eframe::egui::{self, pos2, Color32, Rect, Sense, Stroke, Vec2};
use std::sync::Arc;

/// What a view needs from its host while it is drawn.
pub(crate) trait Host {
    /// Paints a Momentum icon.
    fn icon(&mut self, ui: &egui::Ui, name: &'static str, r: Rect, c: Color32);
    /// A node was clicked: `rect` is its box (menus open there).
    fn fire(&mut self, f: &Fire, rect: Rect);
}

/// Draws `root` into `rect`. `salt` keeps the egui ids of different views (or of one view in two places) apart.
pub(crate) fn show(ui: &mut egui::Ui, t: &Th, rect: Rect, root: &Node, salt: egui::Id, host: &mut dyn Host) {
    let mut cx = Cx { ui, t, salt, host };
    cx.paint(root, rect, false);
}

struct Cx<'a> { ui: &'a mut egui::Ui, t: &'a Th, salt: egui::Id, host: &'a mut dyn Host }

fn along(a: Axis, v: Vec2) -> f32 { if a == Axis::Row { v.x } else { v.y } }
fn across(a: Axis, v: Vec2) -> f32 { if a == Axis::Row { v.y } else { v.x } }
fn vec(a: Axis, main: f32, cross: f32) -> Vec2 { if a == Axis::Row { Vec2::new(main, cross) } else { Vec2::new(cross, main) } }
/// Where a box of `len` goes in `[from, from + room]`.
fn place(al: Align, from: f32, room: f32, len: f32) -> f32 { match al { Align::Start | Align::Stretch => from, Align::Center => from + (room - len) / 2.0, Align::End => from + room - len } }

/// A spacer without a size grows.
fn grows(n: &Node, a: Axis) -> bool { n.grow || (matches!(n.kind, Kind::Spacer) && if a == Axis::Row { n.w.is_none() } else { n.h.is_none() }) }
fn padded(n: &Node) -> Vec2 { Vec2::new(n.pad[0] + n.pad[2], n.pad[1] + n.pad[3]) }

impl Cx<'_> {
    fn galley(&self, text: &str, font: egui::FontId, color: Color32, wrap: bool, width: f32) -> Arc<egui::Galley> {
        let mut job = if wrap { egui::text::LayoutJob::simple(text.to_string(), font, color, width) } else { egui::text::LayoutJob::simple_singleline(text.to_string(), font, color) };
        // Like chrome::fit_text: one line is cut with "…" at the box (never narrower than 10).
        if !wrap { job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0)); }
        self.ui.painter().layout_job(job)
    }

    /// The size `n` wants with at most `max` (points) available.
    fn measure(&self, n: &Node, max: Vec2) -> Vec2 {
        if let (Some(w), Some(h)) = (n.w, n.h) { return Vec2::new(w, h); }
        let inner = (Vec2::new(n.w.unwrap_or(max.x), n.h.unwrap_or(max.y)) - padded(n)).max(Vec2::ZERO);
        let s = match &n.kind {
            Kind::Text { text, font, wrap, .. } => self.galley(text, font.id(), Color32::WHITE, *wrap, inner.x).size(),
            Kind::Icon { size, .. } => Vec2::splat(*size),
            Kind::Separator { .. } | Kind::Spacer => Vec2::ZERO,
            Kind::Flow { axis, gap, kids, .. } => {
                let (mut main, mut cross) = (0.0_f32, 0.0_f32);
                for k in kids {
                    let s = self.measure(k, inner);
                    main += along(*axis, s);
                    cross = cross.max(across(*axis, s));
                }
                vec(*axis, main + gap * kids.len().saturating_sub(1) as f32, cross)
            }
            Kind::Stack { kids } => kids.iter().fold(Vec2::ZERO, |m, k| m.max(self.measure(k, inner))),
        };
        Vec2::new(n.w.unwrap_or(s.x + padded(n).x), n.h.unwrap_or(s.y + padded(n).y))
    }

    /// Paints `n` in `r`; `hot` = an interactive ancestor is under the pointer. Returns whether a click fired here.
    fn paint(&mut self, n: &Node, r: Rect, hot: bool) -> bool {
        let r = r.translate(n.offset);
        let resp = n.interactive().then(|| self.ui.interact(r, self.salt.with(n.id), if n.fire.is_some() { Sense::click() } else { Sense::hover() }));
        let over = resp.as_ref().is_some_and(|x| x.contains_pointer());
        let hot = hot || over;
        if let Some(l) = &n.look {
            let fill = l.fill.map_or(Color32::TRANSPARENT, |c| c.get(self.t));
            let hover = l.hover.map(|c| c.get(self.t));
            let (fill, extra) = match (hover, l.fade > 0.0) {
                (Some(h), true) => {
                    let k = self.ui.ctx().animate_bool_with_time(self.salt.with((n.id, "fade")), over, l.fade);
                    (fill, (k > 0.0).then(|| h.gamma_multiply(k)))
                }
                (Some(h), false) if over => (h, None),
                _ => (fill, None),
            };
            let p = self.ui.painter();
            if l.circle {
                let rad = r.width().min(r.height()) / 2.0;
                if fill != Color32::TRANSPARENT { p.circle_filled(r.center(), rad, fill); }
                if let Some(x) = extra { p.circle_filled(r.center(), rad, x); }
                if let Some((w, c)) = l.stroke { p.circle_stroke(r.center(), rad - w / 2.0, Stroke::new(w, c.get(self.t))); }
            } else {
                match l.stroke {
                    Some((w, c)) => { p.rect(r, l.radius, fill, Stroke::new(w, c.get(self.t)), egui::StrokeKind::Inside); }
                    None if fill != Color32::TRANSPARENT => { p.rect_filled(r, l.radius, fill); }
                    None => {}
                }
                if let Some(x) = extra { p.rect_filled(r, l.radius, x); }
            }
        }
        let inner = Rect::from_min_max(r.min + Vec2::new(n.pad[0], n.pad[1]), r.max - Vec2::new(n.pad[2], n.pad[3]));
        let mut fired = false;
        match &n.kind {
            Kind::Text { text, font, color, hover_color, wrap, halign } => {
                let c = if hot { hover_color.unwrap_or(*color) } else { *color }.get(self.t);
                let g = self.galley(text, font.id(), c, *wrap, inner.width());
                let x = place(*halign, inner.left(), inner.width(), g.size().x);
                self.ui.painter().galley(pos2(x, inner.center().y - g.size().y / 2.0), g, c);
            }
            Kind::Icon { name, size, color, hover_color } => {
                let c = if hot { hover_color.unwrap_or(*color) } else { *color }.get(self.t);
                self.host.icon(self.ui, name, Rect::from_center_size(inner.center(), Vec2::splat(*size)), c);
            }
            Kind::Separator { vertical, color } => {
                let s = Stroke::new(1.0_f32, color.get(self.t));
                if *vertical { self.ui.painter().vline(inner.left(), inner.y_range(), s); } else { self.ui.painter().hline(inner.x_range(), inner.top(), s); }
            }
            Kind::Spacer => {}
            Kind::Stack { kids } => for k in kids {
                let s = self.measure(k, inner.size());
                let w = if k.anchor.0 == Align::Stretch { k.w.unwrap_or(inner.width()) } else { s.x };
                let h = if k.anchor.1 == Align::Stretch { k.h.unwrap_or(inner.height()) } else { s.y };
                let at = pos2(place(k.anchor.0, inner.left(), inner.width(), w), place(k.anchor.1, inner.top(), inner.height(), h));
                fired |= self.paint(k, Rect::from_min_size(at, Vec2::new(w, h)), hot);
            },
            Kind::Flow { axis, gap, align, kids } => {
                let a = *axis;
                let room = (along(a, inner.size()) - gap * kids.len().saturating_sub(1) as f32).max(0.0);
                let (mut used, mut growers) = (0.0, 0);
                for k in kids { if grows(k, a) { growers += 1 } else { used += along(a, self.measure(k, inner.size())) } }
                let share = if growers > 0 { (room - used).max(0.0) / growers as f32 } else { 0.0 };
                let mut at = if a == Axis::Row { inner.left() } else { inner.top() };
                let cross_room = across(a, inner.size());
                let cross_from = if a == Axis::Row { inner.top() } else { inner.left() };
                for k in kids {
                    let s = self.measure(k, inner.size());
                    let main = if grows(k, a) { share } else { along(a, s) };
                    let fixed_cross = if a == Axis::Row { k.h } else { k.w };
                    let cross = fixed_cross.unwrap_or(if *align == Align::Stretch { cross_room } else { across(a, s) });
                    let c0 = place(*align, cross_from, cross_room, cross);
                    let kr = if a == Axis::Row { Rect::from_min_size(pos2(at, c0), Vec2::new(main, cross)) } else { Rect::from_min_size(pos2(c0, at), Vec2::new(cross, main)) };
                    fired |= self.paint(k, kr, hot);
                    at += main + gap;
                }
            }
        }
        if let Some(resp) = resp {
            if n.fire.is_some() && resp.hovered() { self.ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            let resp = match &n.tooltip { Some(tip) => resp.on_hover_text(tip.as_str()), None => resp };
            if let (Some(f), true, false) = (&n.fire, resp.clicked(), fired) { self.host.fire(f, r); fired = true; }
        }
        fired
    }
}
