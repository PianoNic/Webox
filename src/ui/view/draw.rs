//! Lays a compiled view out and paints it, every frame, from the compiled tree: no JSON, no lookups by name. Text sizes come
//! from egui's galley cache. Interaction follows egui's rules: a child drawn after its parent is on top of it, so a button in
//! a row takes the click and the row does not. A list lays out only its visible rows.
use super::bind::{self, Env, V};
use super::{Align, Axis, Fire, Kind, Node};
use crate::extras::data::model::Kind as Entity;
use crate::extras::data::store::Id;
use crate::ui::theme::Th;
use eframe::egui::{self, pos2, Color32, Rect, Sense, Stroke, Vec2};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// What a view needs from its host while it is drawn. A plugin's view uses only `icon` and `fire`; a theme's view reads its
/// data through `env` and the item methods.
pub(crate) trait Host {
    /// Paints a Momentum icon.
    fn icon(&mut self, ui: &egui::Ui, name: &'static str, r: Rect, c: Color32);
    /// A node was clicked: `rect` is its box (menus open there).
    fn fire(&mut self, f: &Fire, rect: Rect);
    /// What expressions read; None for a view without bindings.
    fn env(&self) -> Option<&dyn Env> { None }
    /// A person's or space's picture in `r`.
    fn avatar(&mut self, _ui: &mut egui::Ui, _r: Rect, _of: &V, _presence: bool) {}
    /// The items of source `src`: how many, and one.
    fn len(&self, _src: u16) -> usize { 0 }
    fn item(&self, _src: u16, _i: usize) -> Option<(Entity, Id)> { None }
    /// A list item becomes the innermost variable while its row is drawn.
    fn push(&mut self, _k: Entity, _id: Id) {}
    fn pop(&mut self) {}
    /// A param's value as text, and a new value from an input.
    fn param_text(&self, _i: u16) -> String { String::new() }
    fn set_param(&mut self, _i: u16, _v: serde_json::Value) {}
}

/// Draws `root` into `rect`. `salt` keeps the egui ids of different views (or of one view in two places) apart.
pub(crate) fn show(ui: &mut egui::Ui, t: &Th, rect: Rect, root: &Node, salt: egui::Id, host: &mut dyn Host) {
    let mut cx = Cx { t, salt, host, key: 0 };
    cx.paint(ui, root, rect, None);
}

/// The size `root` wants with at most `max` available (a view whose height follows its content, such as a list's top).
pub(crate) fn size(ui: &egui::Ui, t: &Th, root: &Node, max: Vec2, host: &mut dyn Host) -> Vec2 {
    let mut cx = Cx { t, salt: egui::Id::NULL, host, key: 0 };
    if cx.shown(root) { cx.measure(ui, root, max) } else { Vec2::ZERO }
}

struct Cx<'a> { t: &'a Th, salt: egui::Id, host: &'a mut dyn Host, key: u64 }

fn along(a: Axis, v: Vec2) -> f32 { if a == Axis::Row { v.x } else { v.y } }
fn across(a: Axis, v: Vec2) -> f32 { if a == Axis::Row { v.y } else { v.x } }
fn vec(a: Axis, main: f32, cross: f32) -> Vec2 { if a == Axis::Row { Vec2::new(main, cross) } else { Vec2::new(cross, main) } }
/// Where a box of `len` goes in `[from, from + room]`.
fn place(al: Align, from: f32, room: f32, len: f32) -> f32 { match al { Align::Start => from, Align::Center | Align::Stretch => from + (room - len) / 2.0, Align::End => from + room - len } }

/// A spacer without a size grows.
fn grows(n: &Node, a: Axis) -> bool { n.grow || (matches!(n.kind, Kind::Spacer) && if a == Axis::Row { n.w.is_none() } else { n.h.is_none() }) }
fn padded(n: &Node) -> Vec2 { Vec2::new(n.pad[0] + n.pad[2], n.pad[1] + n.pad[3]) }

impl Cx<'_> {
    fn env(&self) -> Option<&dyn Env> { self.host.env() }
    fn shown(&self, n: &Node) -> bool { n.when.as_ref().is_none_or(|w| self.env().is_some_and(|e| bind::eval(w, e).truthy())) }
    fn col(&self, p: &bind::Pick<super::Col>) -> Color32 {
        let dynamic = |v: V| match v { V::Color(c) => Some(c), _ => None };
        match p { bind::Pick::One(c) => c.get(self.t), p => match self.env() { Some(e) => { let t = self.t; p.get(Some(e), |v| dynamic(v).map(super::Col::Fixed), super::Col::Fixed(Color32::TRANSPARENT)).get(t) } None => Color32::TRANSPARENT } }
    }
    fn id(&self, n: &Node) -> egui::Id { self.salt.with((n.id, self.key)) }

    fn galley(ui: &egui::Ui, text: &str, font: egui::FontId, color: Color32, wrap: bool, width: f32) -> Arc<egui::Galley> {
        let mut job = if wrap { egui::text::LayoutJob::simple(text.to_string(), font, color, width) } else { egui::text::LayoutJob::simple_singleline(text.to_string(), font, color) };
        // Like chrome::fit_text: one line is cut with "…" at the box (never narrower than 10).
        if !wrap { job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(10.0)); }
        ui.painter().layout_job(job)
    }

    /// The size `n` wants with at most `max` (points) available.
    fn measure(&mut self, ui: &egui::Ui, n: &Node, max: Vec2) -> Vec2 {
        if let (Some(w), Some(h)) = (n.w, n.h) { return Vec2::new(w, h); }
        let inner = (Vec2::new(n.w.unwrap_or(max.x), n.h.unwrap_or(max.y)) - padded(n)).max(Vec2::ZERO);
        let s = match &n.kind {
            Kind::Text { text, font, wrap, .. } => {
                let s = match self.env() { Some(e) => text.get(e).into_owned(), None => text.get(&NoEnv).into_owned() };
                Self::galley(ui, &s, font.id(), Color32::WHITE, *wrap, inner.x).size()
            }
            Kind::Icon { size, .. } => Vec2::splat(*size),
            Kind::Avatar { size, .. } => Vec2::splat(*size),
            Kind::Separator { .. } | Kind::Spacer | Kind::List { .. } | Kind::Input { .. } => Vec2::ZERO,
            Kind::Flow { axis, gap, kids, .. } => {
                let (mut main, mut cross, mut count) = (0.0_f32, 0.0_f32, 0);
                for k in kids.iter() {
                    if !self.shown(k) { continue }
                    let s = self.measure(ui, k, inner);
                    main += along(*axis, s);
                    cross = cross.max(across(*axis, s));
                    count += 1;
                }
                vec(*axis, main + gap * (count as f32 - 1.0).max(0.0), cross)
            }
            Kind::Stack { kids } => { let mut m = Vec2::ZERO; for k in kids { if self.shown(k) { m = m.max(self.measure(ui, k, inner)) } } m }
            Kind::Switch { .. } => match self.case(n) { Some(c) => self.measure(ui, c, inner), None => Vec2::ZERO },
            Kind::Repeat { src, items, gap, .. } => {
                let (mut h, mut w, mut count) = (0.0_f32, 0.0_f32, 0);
                for i in 0..self.host.len(*src).min(super::REPEAT_MAX) {
                    let Some((k, id)) = self.host.item(*src, i) else { break };
                    let Some(t) = items.node(k) else { continue };
                    let old = self.enter(k, &id);
                    if self.shown(t) { let s = self.measure(ui, t, inner); h += s.y; w = w.max(s.x); count += 1; }
                    self.leave(old);
                }
                Vec2::new(w, h + gap * (count as f32 - 1.0).max(0.0))
            }
        };
        Vec2::new(n.w.unwrap_or(s.x + padded(n).x), n.h.unwrap_or(s.y + padded(n).y))
    }

    fn case<'n>(&self, n: &'n Node) -> Option<&'n Node> {
        let Kind::Switch { on, cases, default } = &n.kind else { return None };
        let e = self.env()?;
        let v = bind::eval(on, e);
        let key = v.text();
        cases.iter().find(|c| c.0 == key).map(|c| &c.1).or(default.as_deref())
    }

    /// Paints `n` in `r`; `hot` = whether the interactive node it is part of is under the pointer (None: there is none).
    /// Returns whether a click fired here.
    fn paint(&mut self, ui: &mut egui::Ui, n: &Node, r: Rect, hot: Option<bool>) -> bool {
        if !self.shown(n) { return false }
        let r = r.translate(n.offset);
        let enabled = n.enabled.as_ref().is_none_or(|e| self.env().is_some_and(|env| bind::eval(e, env).truthy()));
        let senses = n.interactive() || (hot.is_none() && n.look.as_ref().is_some_and(|l| l.hover.is_some()));
        let resp = senses.then(|| ui.interact(r, self.id(n), if n.fire.is_some() && enabled { Sense::click() } else { Sense::hover() }));
        let hot = match &resp { Some(x) => Some(x.contains_pointer() && enabled), None => hot };
        let over = hot == Some(true);
        if let Some(l) = &n.look {
            let fill = l.fill.as_ref().map_or(Color32::TRANSPARENT, |c| self.col(c));
            let hover = l.hover.as_ref().map(|c| self.col(c));
            let (fill, extra) = match (hover, l.fade > 0.0) {
                (Some(h), true) => {
                    let k = ui.ctx().animate_bool_with_time(self.id(n).with("fade"), over, l.fade);
                    (fill, (k > 0.0).then(|| h.gamma_multiply(k)))
                }
                (Some(h), false) if over => (h, None),
                _ => (fill, None),
            };
            let p = ui.painter();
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
                let c = if over { hover_color.as_ref().unwrap_or(color) } else { color };
                let c = self.col(c);
                let s = match self.env() { Some(e) => text.get(e).into_owned(), None => text.get(&NoEnv).into_owned() };
                let g = Self::galley(ui, &s, font.id(), c, *wrap, inner.width());
                let x = match halign { Align::Center => inner.center().x - g.size().x / 2.0, Align::End => inner.right() - g.size().x, _ => inner.left() };
                ui.painter().galley(pos2(x, inner.center().y - g.size().y / 2.0), g, c);
            }
            Kind::Icon { name, size, color, hover_color } => {
                let c = if over { hover_color.as_ref().unwrap_or(color) } else { color };
                let c = self.col(c);
                let name = name.get(self.env(), |_| None, "");
                if !name.is_empty() { self.host.icon(ui, name, Rect::from_center_size(inner.center(), Vec2::splat(*size)), c); }
            }
            Kind::Separator { vertical, color } => {
                let s = Stroke::new(1.0_f32, color.get(self.t));
                if *vertical { ui.painter().vline(inner.left(), inner.y_range(), s); } else { ui.painter().hline(inner.x_range(), inner.top(), s); }
            }
            Kind::Spacer => {}
            Kind::Avatar { of, size, presence } => {
                let v = self.env().map_or(V::Null, |e| bind::eval(of, e).owned());
                self.host.avatar(ui, Rect::from_center_size(inner.center(), Vec2::splat(*size)), &v, *presence);
            }
            Kind::Input { param, hint, font } => {
                let mut s = self.host.param_text(*param);
                let hint = match self.env() { Some(e) => hint.get(e).into_owned(), None => String::new() };
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                let edit = egui::TextEdit::singleline(&mut s).id(self.id(n)).frame(false).hint_text(hint).desired_width(inner.width()).font(font.id());
                if c.add(edit).changed() { self.host.set_param(*param, serde_json::Value::String(s)); }
            }
            Kind::Switch { .. } => if let Some(c) = self.case(n) { fired |= self.paint(ui, c, inner, hot) },
            Kind::Stack { kids } => for k in kids {
                if !self.shown(k) { continue }
                let s = self.measure(ui, k, inner.size());
                let size = |al: Align, fixed: Option<f32>, room: f32, measured: f32| fixed.unwrap_or(if al == Align::Stretch { room } else { measured });
                let (w, h) = (size(k.anchor.0, k.w, inner.width(), s.x), size(k.anchor.1, k.h, inner.height(), s.y));
                let at = pos2(place(k.anchor.0, inner.left(), inner.width(), w), place(k.anchor.1, inner.top(), inner.height(), h));
                fired |= self.paint(ui, k, Rect::from_min_size(at, Vec2::new(w, h)), hot);
            },
            Kind::Flow { axis, gap, align, kids } => {
                let a = *axis;
                let (mut used, mut growers, mut count) = (0.0, 0, 0);
                for k in kids.iter() {
                    if !self.shown(k) { continue }
                    count += 1;
                    if grows(k, a) { growers += 1 } else { used += along(a, self.measure(ui, k, inner.size())) }
                }
                let room = (along(a, inner.size()) - gap * (count as f32 - 1.0).max(0.0)).max(0.0);
                let share = if growers > 0 { (room - used).max(0.0) / growers as f32 } else { 0.0 };
                let mut at = if a == Axis::Row { inner.left() } else { inner.top() };
                let cross_room = across(a, inner.size());
                let cross_from = if a == Axis::Row { inner.top() } else { inner.left() };
                for k in kids.iter() {
                    if !self.shown(k) { continue }
                    let s = self.measure(ui, k, inner.size());
                    let main = if grows(k, a) { share } else { along(a, s) };
                    let fixed_cross = if a == Axis::Row { k.h } else { k.w };
                    let cross = fixed_cross.unwrap_or(if *align == Align::Stretch { cross_room } else { across(a, s) });
                    let c0 = if *align == Align::Stretch && fixed_cross.is_none() { cross_from } else { place(*align, cross_from, cross_room, cross) };
                    let kr = if a == Axis::Row { Rect::from_min_size(pos2(at, c0), Vec2::new(main, cross)) } else { Rect::from_min_size(pos2(c0, at), Vec2::new(cross, main)) };
                    fired |= self.paint(ui, k, kr, hot);
                    at += main + gap;
                }
            }
            Kind::Repeat { src, items, gap, empty } => {
                let n_items = self.host.len(*src).min(super::REPEAT_MAX);
                if n_items == 0 { if let Some(e) = empty { fired |= self.paint(ui, e, inner, hot) } }
                let mut y = inner.top();
                for i in 0..n_items {
                    let Some((k, id)) = self.host.item(*src, i) else { break };
                    let Some(t) = items.node(k) else { continue };
                    let old = self.enter(k, &id);
                    let shown = self.shown(t);
                    let h = if shown { self.measure(ui, t, inner.size()).y } else { 0.0 };
                    let fits = y + h <= inner.bottom() + 0.01;
                    if fits && shown { fired |= self.paint(ui, t, Rect::from_min_size(pos2(inner.left(), y), Vec2::new(inner.width(), h)), hot); }
                    self.leave(old);
                    if !fits { break }
                    if shown { y += h + gap; }
                }
            }
            Kind::List { src, items, row_h, empty, thin } => {
                let total = self.host.len(*src);
                if total == 0 { if let Some(e) = empty { fired |= self.paint(ui, e, inner, hot) } }
                let mut lc = ui.new_child(egui::UiBuilder::new().max_rect(inner));
                if *thin { crate::ui::look::thin_scroll(&mut lc); }
                let row_h = *row_h;
                egui::ScrollArea::vertical().id_salt(self.id(n)).auto_shrink([false, false]).show_rows(&mut lc, row_h, total, |ui, range| {
                    for i in range {
                        let (rr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row_h), Sense::hover());
                        let Some((k, id)) = self.host.item(*src, i) else { continue };
                        let Some(t) = items.node(k) else { continue };
                        let old = self.enter(k, &id);
                        fired |= self.paint(ui, t, rr, None);
                        self.leave(old);
                    }
                });
            }
        }
        if let Some(resp) = resp {
            if n.fire.is_some() && enabled && resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            let tip = n.tooltip.as_ref().map(|t| match self.env() { Some(e) => t.get(e).into_owned(), None => t.get(&NoEnv).into_owned() });
            let resp = match tip { Some(t) if !t.is_empty() => resp.on_hover_text(t), _ => resp };
            if let (Some(f), true, false, true) = (&n.fire, resp.clicked(), fired, enabled) { self.host.fire(f, r); fired = true; }
        }
        fired
    }

    /// Makes item `id` the list's variable (and part of the egui ids below it); returns what to restore.
    fn enter(&mut self, k: Entity, id: &Id) -> u64 {
        let old = self.key;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (old, &**id).hash(&mut h);
        self.key = h.finish();
        self.host.push(k, id.clone());
        old
    }
    fn leave(&mut self, old: u64) { self.host.pop(); self.key = old; }
}

/// The environment of a view without bindings: texts are plain.
struct NoEnv;
impl Env for NoEnv {
    fn var(&self, _: u8) -> V<'_> { V::Null }
    fn field(&self, _: u8, _: Entity, _: &crate::extras::data::query::Path) -> V<'_> { V::Null }
    fn me(&self, _: Option<&crate::extras::data::query::Path>) -> V<'_> { V::Null }
    fn host(&self, _: u8, _: u8) -> V<'_> { V::Null }
    fn param(&self, _: u16) -> V<'_> { V::Null }
    fn state(&self, _: crate::app::bus::StateKey) -> V<'_> { V::Null }
    fn count(&self, _: u16) -> usize { 0 }
    fn status_line(&self, _: &str) -> String { String::new() }
}
