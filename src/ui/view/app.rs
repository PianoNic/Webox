//! The window's side of views: it draws the views a layout places, each in an egui panel on the side its region touches (so
//! the components' panels keep the rest and every popup still finds its place), runs what their buttons fire through the
//! action bus, and tells plugins which of their views are on screen (`ui.view.shown`).
use super::{draw, Fire};
use crate::app::bus::Origin;
use crate::*;
use std::collections::HashSet;

struct H<'a> { icons: &'a mut icons::Icons, fired: Vec<(Fire, Rect)> }
impl draw::Host for H<'_> {
    fn icon(&mut self, ui: &egui::Ui, name: &'static str, r: Rect, c: Color32) { self.icons.paint(ui, name, r, c) }
    fn fire(&mut self, f: &Fire, rect: Rect) { self.fired.push((f.clone(), rect)) }
}

impl App {
    /// Draws the view `name` ("<plugin key>/<view id>") in `rect`; false when there is no such view (yet).
    pub(crate) fn draw_view(&mut self, ui: &mut egui::Ui, t: &Th, name: &str, rect: Rect) -> bool {
        let Some((key, id)) = name.split_once('/') else { return false };
        let Some(node) = self.plugins.view(key, id) else { return false };
        let mut h = H { icons: &mut self.icons, fired: vec![] };
        draw::show(ui, t, rect, &node, egui::Id::new(("view", name)), &mut h);
        for (f, _) in h.fired {
            match f {
                Fire::Host(a) => { let _ = self.dispatch(a, Origin::Plugin, ui.ctx()); }
                Fire::Event(e) => self.plugins.view_action(key, id, &e),
            }
        }
        true
    }

    /// The views the layout places: each at the edge of the remaining area its region touches becomes a side panel; with
    /// `center_free` (no component fills the middle), the one filling what is left becomes the central panel.
    pub(crate) fn view_panels(&mut self, ctx: &egui::Context, t: &Th, center_free: bool) {
        let placed: Vec<(String, Rect)> = self.layout.views().map(|(n, r)| (n.to_string(), r)).collect();
        let mut shown = HashSet::new();
        for (name, r) in placed {
            let a = ctx.available_rect();
            let id = egui::Id::new(("view-panel", name.as_str()));
            let near = |x: f32, y: f32| (x - y).abs() < 0.5;
            let frame = egui::Frame::NONE;
            let mut body = |ui: &mut egui::Ui| {
                let rect = ui.available_rect_before_wrap();
                let _ = ui.allocate_rect(rect, Sense::hover());
                if self.draw_view(ui, t, &name, rect) { if let Some((k, v)) = name.split_once('/') { shown.insert((k.to_string(), v.to_string())); } }
            };
            if near(r.right(), a.right()) && r.left() > a.left() + 0.5 { egui::SidePanel::right(id).exact_width(r.width()).resizable(false).show_separator_line(false).frame(frame).show(ctx, |ui| body(ui)); }
            else if near(r.left(), a.left()) && r.right() < a.right() - 0.5 { egui::SidePanel::left(id).exact_width(r.width()).resizable(false).show_separator_line(false).frame(frame).show(ctx, |ui| body(ui)); }
            else if near(r.top(), a.top()) && r.bottom() < a.bottom() - 0.5 { egui::TopBottomPanel::top(id).exact_height(r.height()).resizable(false).show_separator_line(false).frame(frame).show(ctx, |ui| body(ui)); }
            else if near(r.bottom(), a.bottom()) && r.top() > a.top() + 0.5 { egui::TopBottomPanel::bottom(id).exact_height(r.height()).resizable(false).show_separator_line(false).frame(frame).show(ctx, |ui| body(ui)); }
            else if center_free { egui::CentralPanel::default().frame(frame).show(ctx, |ui| body(ui)); }
        }
        self.plugins.views_shown(shown);
    }
}
