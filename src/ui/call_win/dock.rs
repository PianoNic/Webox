//! The calling dock: snapping to a screen edge and its content.
use super::*;

impl App {
    // Calling dock.
    pub(super) fn dock_window(&mut self, ctx: &egui::Context, t: &Th, now: f64, v: Option<&CallView>) -> CallActions {
        let mut actions = CallActions::default();
        let wa = work_area(ctx);
        if self.call.win.dock_b.is_none() {
            let b = match rect_setting(&self.settings, "dock_rect") {
                Some([x, y, w, h]) if x > wa.left() - w + 80.0 && x < wa.right() - 80.0 && y >= wa.top() - 4.0 && y < wa.bottom() - 80.0 =>
                    (pos2(x, y), Vec2::new(w.clamp(DOCK_MIN.x, DOCK_MAX.x), h.clamp(DOCK_MIN.y, DOCK_MAX.y))),
                _ => (pos2(wa.right() - DOCK_DEFAULT.x - 24.0, wa.top() + 48.0), DOCK_DEFAULT), // default spot: top right
            };
            self.call.win.dock_b = Some(b);
            self.call.win.dock_mode = DockMode::Normal;
        }
        let (pos, size) = self.call.win.dock_b.unwrap_or((pos2(100.0, 100.0), DOCK_DEFAULT));
        let thumb = matches!(self.call.win.dock_mode, DockMode::Docked(_));
        let pin = self.settings[crate::ui::settings::DOCK_KEEP_IN_FRONT].as_bool().unwrap_or(false);
        let (min, max) = if thumb { (Vec2::splat(DOCK_THUMB), Vec2::splat(DOCK_THUMB)) } else { (DOCK_MIN, DOCK_MAX) };
        let mut b = egui::ViewportBuilder::default().with_title(tr(DOCK_TITLE)).with_decorations(false).with_inner_size(size).with_min_inner_size(min).with_max_inner_size(max)
            .with_position(pos).with_taskbar(false).with_window_level(if pin { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal });
        if self.shot.is_some() { b = b.with_active(false); }
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("webox-calling-dock"), b, |vctx, class| {
            if class != egui::ViewportClass::Immediate { return; }
            actions = self.dock_content(vctx, t, now, v, wa);
            self.remember_rect(vctx, false);
            self.viewport_shot(vctx, "dock");
        });
        self.round_once(2, tr(DOCK_TITLE));
        actions
    }

    /// Screen-edge docking: within 20 px of a work-area edge, then a 60x60 thumbnail.
    pub(super) fn dock_snap(wa: Rect, o: Rect) -> Option<DockSide> {
        if o.left() - wa.left() <= DOCK_SNAP { Some(DockSide::Left) }
        else if wa.right() - o.right() <= DOCK_SNAP { Some(DockSide::Right) }
        else if o.top() - wa.top() <= DOCK_SNAP { Some(DockSide::Top) }
        else { None }
    }
    /// Top-left of a window of `size` stuck to `side`, keeping the position along the edge of `o`.
    pub(super) fn dock_place(wa: Rect, o: Rect, side: DockSide, size: Vec2) -> egui::Pos2 {
        let y = o.top().clamp(wa.top(), (wa.bottom() - size.y).max(wa.top()));
        let x = o.left().clamp(wa.left(), (wa.right() - size.x).max(wa.left()));
        match side { DockSide::Left => pos2(wa.left(), y), DockSide::Right => pos2(wa.right() - size.x, y), DockSide::Top => pos2(x, wa.top()) }
    }

    pub(super) fn dock_content(&mut self, vctx: &egui::Context, t: &Th, now: f64, v: Option<&CallView>, wa: Rect) -> CallActions {
        let mut a = CallActions::default();
        let (outer, inner, focused, hovered) = vctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().focused.unwrap_or(false), i.pointer.hover_pos().is_some()));
        self.call.win.focus_dock = focused;
        if let (Some(o), Some(inn)) = (outer, inner) { self.call.win.dock_actual = Some((o.min, inn.size())); }
        let mut mode = self.call.win.dock_mode;
        // Docking state machine.
        if let Some(o) = outer {
            // Settle detection after an OS move (StartDrag swallows the button release): position unchanged for 0.3 s.
            if self.call.win.dock_dragging {
                let last = self.call.win.dock_last_pos();
                if last.is_none_or(|p| (p - o.min).length() > 0.5) { self.call.win.dock_last_move = now; self.call.win.set_dock_last_pos(o.min); }
                else if now - self.call.win.dock_last_move > 0.3 {
                    self.call.win.dock_dragging = false;
                    let size = inner.map_or(DOCK_DEFAULT, |r| r.size());
                    match (mode, Self::dock_snap(wa, o)) {
                        (DockMode::Normal | DockMode::Hovered(_), Some(side)) => {
                            let p = Self::dock_place(wa, o, side, Vec2::splat(DOCK_THUMB));
                            self.call.win.dock_restore = Some(size);
                            self.call.win.dock_b = Some((p, Vec2::splat(DOCK_THUMB)));
                            mode = DockMode::Docked(side);
                        }
                        (DockMode::Hovered(_), None) => { self.call.win.dock_b = Some((o.min, size)); mode = DockMode::Normal; }
                        _ => {}
                    }
                }
            }
        }
        match mode {
            DockMode::Docked(side) if hovered => {
                let size = self.call.win.dock_restore.unwrap_or(DOCK_DEFAULT);
                let o = outer.unwrap_or(Rect::from_min_size(pos2(wa.left(), wa.top()), Vec2::splat(DOCK_THUMB)));
                let p = Self::dock_place(wa, o, side, size);
                self.call.win.dock_b = Some((p, size));
                self.call.win.dock_hover_out = None;
                mode = DockMode::Hovered(side);
            }
            DockMode::Hovered(side) if !hovered && !self.call.win.dock_dragging && !self.call.win.dock_confirm => {
                let since = *self.call.win.dock_hover_out.get_or_insert(now);
                if now - since > 0.4 {
                    let o = outer.unwrap_or(Rect::from_min_size(pos2(wa.left(), wa.top()), DOCK_DEFAULT));
                    self.call.win.dock_restore = Some(o.size());
                    let p = Self::dock_place(wa, o, side, Vec2::splat(DOCK_THUMB));
                    self.call.win.dock_b = Some((p, Vec2::splat(DOCK_THUMB)));
                    self.call.win.dock_hover_out = None;
                    mode = DockMode::Docked(side);
                }
            }
            DockMode::Hovered(_) if hovered => { self.call.win.dock_hover_out = None; }
            _ => {}
        }
        self.call.win.dock_mode = mode;

        let bg = t.at(tok!("modal-secondary-background")); // #1A1A1A dark / #F7F7F7 light
        let border = t.sep; // modal-primary-border
        let pin = self.settings[crate::ui::settings::DOCK_KEEP_IN_FRONT].as_bool().unwrap_or(false);
        if vctx.input(|i| i.viewport().close_requested()) { vctx.send_viewport_cmd(egui::ViewportCommand::CancelClose); self.dock_close_request(); }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(vctx, |ui| {
            let full = ui.max_rect();
            ui.painter().rect_filled(full, 0.0, bg);
            ui.painter().rect_stroke(full, 0.0, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
            if let DockMode::Docked(_) = mode {
                // 60x60 thumbnail: the caller's avatar (or the handset when idle).
                let ar = Rect::from_center_size(full.center(), Vec2::splat(44.0));
                if let Some(v) = v {
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(ar));
                    avatar_photo(&mut c, &mut self.icons, t, &v.name, 44.0, false, None, None, v.photo);
                    if v.state == CallState::Connected && !v.ended { self.peer_muted_badge(ui, t, ar); }
                } else { self.icons.paint(ui, "handset-regular", Rect::from_center_size(full.center(), Vec2::splat(28.0)), t.text1); }
                return;
            }
            // Header: pin | settings | minimise / dock, round S buttons.
            let hh = 44.0;
            let head = Rect::from_min_size(full.min, Vec2::new(full.width(), hh));
            let drag = ui.interact(head, ui.id().with("dock-head"), Sense::click_and_drag());
            if drag.drag_started() { crate::ui::chrome::note_os_grab(vctx); vctx.send_viewport_cmd(egui::ViewportCommand::StartDrag); self.call.win.dock_dragging = outer.is_some(); self.call.win.dock_last_move = now; self.call.win.set_dock_last_pos(outer.map_or(pos2(0.0, 0.0), |o| o.min)); }
            let y = head.center().y;
            let mut x = head.right() - 12.0 - 16.0;
            let side = match mode { DockMode::Hovered(s) => Some(s), _ => None };
            let (min_icon, min_tip) = match side { Some(DockSide::Left) => ("arrow-circle-left-bold", tr("Dock")), Some(DockSide::Right) => ("arrow-circle-right-bold", tr("Dock")), Some(DockSide::Top) => ("arrow-circle-up-bold", tr("Dock")), None => ("minus-bold", tr("Minimize")) };
            if ghost_at(ui, &mut self.icons, t, "dock-min", pos2(x, y), 32.0, min_icon, t.text1).on_hover_text(min_tip).clicked() {
                if let Some(s) = side {
                    let o = outer.unwrap_or(full);
                    self.call.win.dock_restore = Some(o.size());
                    self.call.win.dock_b = Some((Self::dock_place(wa, o, s, Vec2::splat(DOCK_THUMB)), Vec2::splat(DOCK_THUMB)));
                    self.call.win.dock_mode = DockMode::Docked(s);
                } else { vctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true)); }
            }
            x -= 36.0;
            let sett = ghost_at(ui, &mut self.icons, t, "dock-settings", pos2(x, y), 32.0, "settings-bold", t.text1).on_hover_text(tr("Settings"));
            if sett.clicked() { menu_toggle(vctx, "dock-settings"); }
            x -= 36.0;
            if !crate::ui::chrome::wayland() && ghost_at(ui, &mut self.icons, t, "dock-pin", pos2(x, y), 32.0, if pin { "pin-muted-bold" } else { "pin-bold" }, t.text1).on_hover_text(if pin { tr("Unpin") } else { tr("Pin") }).clicked() {
                self.settings[crate::ui::settings::DOCK_KEEP_IN_FRONT] = json!(!pin);
                if self.persist_ok() { system::save_settings(&self.cfg, &self.settings); }
            }
            let entries = vec![
                Item::new("calls", tr("Call settings")).entry(), Item::new("dock", tr("Calling dock settings")).entry(), Entry::Sep,
                Item::new("close", format!("{} (Ctrl + Shift + X)", tr("Close calling dock"))).entry(),
            ];
            if let Some(id) = webex_menu(vctx, &mut self.icons, t, "dock-settings", sett.rect, Side::Below, Align::Right, true, &entries) {
                match id.as_str() {
                    "close" => self.dock_close_request(),
                    other => {
                        // Straight to Calling / Calling dock in Settings (the page the entry names).
                        use crate::ui::settings::nav::Page;
                        let page = if other == "dock" { Page::CallDock } else { Page::Calling };
                        vctx.data_mut(|d| d.insert_temp(egui::Id::new("settings-goto"), page));
                        self.set_tab(Tab::Settings); vctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false)); vctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus); }
                }
            }
            ui.painter().line_segment([head.left_bottom(), head.right_bottom()], Stroke::new(1.0_f32, border));
            // Body.
            let body = Rect::from_min_max(head.left_bottom() + Vec2::new(0.0, 1.0), full.right_bottom()).shrink(16.0);
            // The dock's surface (the active layout's `surfaces.dock`, else the built-in one): the call card as the stage, and
            // the participants panel where the layout puts one.
            let dp = self.call_place(crate::ui::layout::Surface::Dock, body, v.is_some() && self.call.win.roster.open);
            if let Some(r) = dp.roster { self.roster_panel(ui, vctx, t, r, now); }
            let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(dp.stage).layout(egui::Layout::top_down(egui::Align::Center)));
            match v {
                Some(v) => {
                    bu.add_space(24.0);
                    a = self.call_card_ui(&mut bu, t, now, v);
                }
                _ => {
                    bu.add_space(40.0);
                    bu.label(RichText::new(tr("No active calls")).font(F::Title.semibold()).color(t.text1));
                    bu.add_space(16.0);
                    let hist = self.call.history.clone();
                    for (name, incoming, res) in hist.iter().take(8) {
                        bu.label(RichText::new(format!("{}  {}  {}", if *incoming { "←" } else { "→" }, name, tr(res))).size(13.0).color(t.text2));
                    }
                }
            }
            // "Close calling dock?" (dialog 402 wide, border modal-primary-border).
            if self.call.win.dock_confirm && crate::ui::menu::footer_dialog::on() { // a theme's footer-look dialog
                let mut chk = self.call.win.dock_chk;
                let hint = crate::shortcuts::native_hint(tr("You can use Ctrl + Shift + X to reopen it instantly."));
                let mut body = |ui: &mut egui::Ui| { ui.checkbox(&mut chk, tr("Don't ask me again")); };
                let res = crate::ui::menu::webex_dialog(vctx, t, "dock-confirm", tr("Close calling dock?"), &hint, Some(&mut body),
                    &[crate::ui::menu::Button::secondary("cancel", tr("Cancel")), crate::ui::menu::Button::primary("close", tr("Close"))]);
                self.call.win.dock_chk = chk;
                match res.as_deref() {
                    Some("close") => {
                        if self.call.win.dock_chk { self.settings["dock_dont_ask"] = json!(true); if self.persist_ok() { system::save_settings(&self.cfg, &self.settings); } }
                        self.dock_close_now();
                    }
                    Some(_) => self.call.win.dock_confirm = false,
                    None => {}
                }
            } else if self.call.win.dock_confirm {
                ui.painter().rect_filled(full, 0.0, Color32::from_black_alpha(120));
                let w = 402.0_f32.min(full.width() - 24.0);
                egui::Area::new(egui::Id::new("dock-confirm")).order(egui::Order::Foreground).fixed_pos(full.center() - Vec2::new(w / 2.0, 80.0)).show(vctx, |ui| {
                    egui::Frame::default().fill(t.at(tok!("modal-primary-background"))).stroke(Stroke::new(1.0_f32, border)).inner_margin(20).show(ui, |ui| {
                        ui.set_width(w - 42.0);
                        ui.label(RichText::new(tr("Close calling dock?")).font(F::Title.semibold()).color(t.text1));
                        ui.add_space(8.0);
                        ui.label(RichText::new(crate::shortcuts::native_hint(tr("You can use Ctrl + Shift + X to reopen it instantly."))).size(14.0).color(t.text2));
                        ui.add_space(12.0);
                        let mut chk = self.call.win.dock_chk;
                        ui.checkbox(&mut chk, tr("Don't ask me again"));
                        self.call.win.dock_chk = chk;
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            if ui.button(tr("Close")).clicked() {
                                if self.call.win.dock_chk { self.settings["dock_dont_ask"] = json!(true); if self.persist_ok() { system::save_settings(&self.cfg, &self.settings); } }
                                self.dock_close_now();
                            }
                            if ui.button(tr("Cancel")).clicked() { self.call.win.dock_confirm = false; }
                        });
                    });
                });
            }
        });
        if !matches!(mode, DockMode::Docked(_)) { crate::ui::chrome::edge_overlay(vctx); } // resizable except as the fixed-size thumbnail
        vctx.request_repaint_after(std::time::Duration::from_millis(200));
        a
    }

    /// Closing the dock: asks first unless "Don't ask me again" was ticked.
    pub(super) fn dock_close_request(&mut self) {
        if self.settings["dock_dont_ask"].as_bool().unwrap_or(false) { self.dock_close_now(); } else { self.call.win.dock_confirm = true; }
    }
    pub(super) fn dock_close_now(&mut self) {
        let w = &mut self.call.win;
        w.dock_confirm = false; w.dock_open = false; w.dock_suppress = true; w.dock_shown = false; w.dock_chk = false;
    }
}

/// Whether a live, answered call puts the dock on screen by itself: "Enable calling dock" (on by default) and the main
/// window minimised, or - with General > Multitasking ticked - none of the Webox windows in front.
pub(super) fn dock_auto(settings: &serde_json::Value, root_min: bool, any_focus: bool) -> bool {
    let enabled = settings[crate::ui::settings::DOCK_ENABLED].as_bool().unwrap_or(true);
    let covered = settings[crate::ui::settings::DOCK_AUTO_COVERED].as_bool().unwrap_or(false);
    enabled && (root_min || (covered && !any_focus))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_pages_keys_drive_the_automatic_dock() {
        // Default: only while the main window is minimised.
        assert!(dock_auto(&json!({}), true, false));
        assert!(!dock_auto(&json!({}), false, false));
        // General > Multitasking (the key that page writes) adds "covered by other apps".
        assert!(dock_auto(&json!({"dock_auto_covered": true}), false, false));
        assert!(!dock_auto(&json!({"dock_auto_covered": true}), false, true));
        // "Enable calling dock" off: never by itself.
        assert!(!dock_auto(&json!({"calling_dock": false, "dock_auto_covered": true}), true, false));
    }

    #[test]
    fn ctrl_shift_x_opens_a_hidden_dock_and_closes_a_shown_one_for_the_call() {
        let mut w = WinState::default();
        w.toggle_dock();
        assert!(w.dock_open && !w.dock_suppress);
        w.dock_shown = true;
        w.toggle_dock();
        assert!(!w.dock_open && w.dock_suppress, "an automatic dock must not come straight back");
    }
}
