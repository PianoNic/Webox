//! The progress cards of plugins (`ui.progress`, extras/plugins/tasks.rs): text, bar and Cancel, along the window's bottom; and
//! their save dialogs (`ui.save_file`).
use crate::*;
use crate::extras::plugins::Plugins;

const CARD_W: f32 = 320.0;

impl App {
    /// The system's save dialog for a plugin, in the person's download folder; the answer wakes the plugin's thread.
    pub(crate) fn plugin_save_dialog(&mut self, id: u64, name: String) {
        let tasks = self.plugins.tasks_shared();
        if self.shot.is_some() { Plugins::save_answer(&tasks, id, None); return; }
        crate::app::files::save_dialog(&name, &crate::app::files::download_dir(&self.settings), move |p| Plugins::save_answer(&tasks, id, p));
    }

    pub(crate) fn plugin_tasks(&mut self, ctx: &egui::Context, t: &Th) {
        for (i, task) in self.plugins.tasks().iter().enumerate() {
            egui::Area::new(egui::Id::new(("plugin-task", &task.plugin, &task.id))).order(egui::Order::Tooltip).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0 - 72.0 * i as f32]).show(ctx, |ui| {
                super::menu::toast_frame(t).show(ui, |ui| {
                    ui.set_width(CARD_W);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(CARD_W, 34.0), Sense::hover());
                    let x = Rect::from_center_size(pos2(r.right() - 10.0, r.top() + 9.0), Vec2::splat(22.0));
                    let pct = (task.total > 0).then(|| crate::ui::attach::percent(task.got, task.total));
                    let right = pct.map_or(String::new(), |p| format!("{p}%"));
                    let g = ui.painter().layout_no_wrap(right, F::Caption.font(), t.toast_text);
                    let gx = x.left() - 6.0 - g.size().x;
                    ui.painter().galley(pos2(gx, r.top() + 2.0), g, t.toast_text);
                    super::chrome::fit_text(ui.painter(), r.left(), r.top() + 9.0, &task.text, F::Secondary.font(), t.toast_text, gx - 8.0 - r.left());
                    let track = Rect::from_min_max(pos2(r.left(), r.bottom() - 5.0), pos2(r.right(), r.bottom() - 1.0));
                    ui.painter().rect_filled(track, 2.0, t.at(tok!("slider-track-empty-background")));
                    if let Some(p) = pct { ui.painter().rect_filled(Rect::from_min_size(track.min, Vec2::new(track.width() * p as f32 / 100.0, 4.0)), 2.0, t.at(tok!("slider-track-indicator-background"))); }
                    let rs = ui.interact(x, egui::Id::new(("plugin-task-x", &task.plugin, &task.id)), Sense::click());
                    if rs.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); ui.painter().circle_filled(x.center(), 11.0, t.hover); }
                    self.icons.paint(ui, "cancel_16", Rect::from_center_size(x.center(), Vec2::splat(12.0)), t.toast_text);
                    if rs.on_hover_text(crate::ui::widgets::tr("Cancel")).clicked() { self.plugins.task_cancel(task); }
                });
            });
        }
    }
}
