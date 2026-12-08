//! The navigation rail: its entries (narrow round highlight / wide labelled pill) and the toggle button on the rail / list edge.
#![allow(clippy::too_many_arguments)]
use super::*;

/// The rail tab of a Settings > Customize the interface rail id (`RAIL` in main.rs: tab, icons, label).
pub(crate) fn rail_tab(id: &str) -> Option<(Tab, &'static str, &'static str, &'static str)> {
    let tab = match id { "messaging" => Tab::Messaging, "meetings" => Tab::Meetings, "calling" => Tab::Calling, "whiteboards" => Tab::Whiteboards, "contacts" => Tab::Contacts, "teams" => Tab::Teams, _ => return None };
    RAIL.iter().find(|r| r.0 == tab).copied()
}

impl App {
    /// One rail entry: wide = rounded pill (172 x 42) with label; narrow = round highlight.
    /// `badge`: None = none, `Some("")` = the dot (unread messages), `Some("3")` = a count (missed calls).
    fn rail_item(&mut self, ui: &mut egui::Ui, t: &Th, icon: &'static str, label: &str, on: bool, badge: Option<&str>, h: f32) -> egui::Response {
        self.rail_entry(ui, t, icon, label, on, badge, None, h, None)
    }
    /// A rail entry whose icon (and label) has its own colour, e.g. the update button.
    pub(crate) fn rail_item_tinted(&mut self, ui: &mut egui::Ui, t: &Th, icon: &'static str, label: &str, tint: Option<Color32>, h: f32) -> egui::Response {
        self.rail_entry(ui, t, icon, label, false, None, tint, h, None)
    }
    /// `pic`: a plugin's icon instead of the built-in one (its chats, ui/external.rs): a mask (`true`, an SVG) tinted like the
    /// built-in icons, else a picture in its own colours.
    fn rail_entry(&mut self, ui: &mut egui::Ui, t: &Th, icon: &'static str, label: &str, on: bool, badge: Option<&str>, tint: Option<Color32>, h: f32, pic: Option<(egui::TextureId, bool)>) -> egui::Response {
        let w = if self.rail_labels() { ui.available_width() } else { 40.0_f32.min(ui.available_width()) }; // collapsed: the 40 pt circle itself
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
        // navigationtab-background: hovered white/black 7 %, checked 20 % (pressed = checked).
        let bg = if on || resp.is_pointer_button_down_on() { Some(t.rail_sel) } else if resp.hovered() { Some(t.at(tok!("navigationtab-background:hovered"))) } else { None };
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if let Some(c) = bg { if self.rail_labels() { ui.painter().rect_filled(r, h / 2.0, c); } else { ui.painter().circle_filled(r.center(), 20.0, c); } }
        let ic = if self.rail_labels() { pos2(r.left() + 20.0, r.center().y) } else { r.center() };
        // navigationtab-text: normal 70 %, checked 95 %.
        let icon_col = tint.unwrap_or_else(|| if on { t.at(tok!("navigationtab-text:checked")) } else { t.at(tok!("navigationtab-text")) });
        let icon_r = Rect::from_center_size(ic, Vec2::splat(24.0)); // 24 pt icon box
        match pic {
            Some((p, true)) => { ui.painter().image(p, icon_r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), icon_col); }
            Some((p, false)) => egui::Image::from_texture(egui::load::SizedTexture::new(p, icon_r.size())).corner_radius(6.0).paint_at(ui, icon_r),
            None if !icon.is_empty() => self.icons.paint(ui, icon, icon_r, icon_col),
            None => {}
        }
        // The rail badge is appNav-badge (red-60), not the blue mainList-indicator.
        let badge_col = || if crate::ui::theme::decor::on(collabhost_plugin_api::deco::BADGE_CYCLE) { crate::ui::theme::decor::cycle(0).unwrap_or(t.at(tok!("appNav-badge"))) } else { t.at(tok!("appNav-badge")) }; // = t.badge unless an accent theme sets it
        match badge {
            Some("") => { ui.painter().circle_filled(ic + Vec2::new(10.0, -10.0), 5.0, badge_col()); }
            Some(n) => {
                // A count: a 16 pt red pill with white semibold digits, its left half over the icon's top-right corner.
                let g = ui.painter().layout_no_wrap(n.to_string(), semibold(10.5), Color32::WHITE);
                let w = (g.size().x + 8.0).max(16.0);
                let r = Rect::from_min_size(ic + Vec2::new(4.0, -18.0), Vec2::new(w, 16.0));
                ui.painter().rect_filled(r, 8.0, badge_col());
                ui.painter().galley(r.center() - g.size() / 2.0, g, Color32::WHITE);
            }
            None => {}
        }
        if self.rail_labels() {
            ui.painter().text(pos2(r.left() + 44.0, r.center().y), egui::Align2::LEFT_CENTER, label, if on { semibold(14.3) } else { FontId::proportional(13.7) }, icon_col);
        }
        if self.rail_labels() { resp } else { resp.on_hover_text(label) }
    }

    /// The rail, `width` wide (the layout's rail region: it slides between RAIL_NARROW and RAIL_WIDE, see `rail_width`), on
    /// the window's left or, when the layout docks it there, right side.
    pub(crate) fn rail(&mut self, ctx: &egui::Context, t: &Th, width: f32, right: bool) {
        self.about_dialog(ctx, t);
        // The server bar (variant `source: teams_and_spaces`, ui/chrome/server_bar.rs).
        if self.layout.variant(crate::ui::layout::Component::Rail, "source") == "teams_and_spaces" { return self.server_bar(ctx, t, width, right); }
        // Collapsed: left 5 puts the 40 pt circle at 5-45, right 15 leaves exactly its 40 pt (60.8 - 5 - 15).
        let (m, mr, h, gap) = if self.rail_labels() { (12, 12, 40.0, 5.0) } else { (5, 15, 40.0, 5.0) }; // same 45 pt pitch collapsed and expanded
        (if right { egui::SidePanel::right("rail") } else { egui::SidePanel::left("rail") }).exact_width(width).resizable(false).show_separator_line(false)
            .frame(egui::Frame::default().inner_margin(egui::Margin { left: m, right: mr, top: 8, bottom: 8 })).show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let unread = self.spaces.iter().any(|s| s.unread) || self.mixed_chat_unread();
            let chat_space = self.chat_space();
            let missed = self.missed_badge();
            // Settings > Customize the interface: the entries in the user's order, hidden ones left out (they move into the "…" menu).
            use crate::ui::customize::{self as cz, RAIL as G};
            let mut more_rect = None;
            for e in cz::visible(self.ui_patch, &G) {
                match e.id {
                    // Thin divider (by default between the call / meeting entries and the rest).
                    "separator" => {
                        let (sr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 6.0), Sense::hover());
                        ui.painter().hline((sr.left() + 6.0)..=(sr.right() - 4.0), sr.center().y - 1.0, Stroke::new(1.0_f32, t.ink_a(0.06)));
                    }
                    "more" => { more_rect = Some(self.rail_more(ui, ctx, t, h)); ui.add_space(gap); }
                    id => if let Some((tab, off, on_icon, label)) = rail_tab(id) {
                        let on = self.tab == tab && !(tab == Tab::Messaging && chat_space.is_some());
                        // Messaging: a dot for unread spaces. Calling: the number of calls missed since the tab was last open (calls_page).
                        let (badge, tip) = match tab {
                            Tab::Messaging => (unread.then(String::new), tr(label).to_string()),
                            Tab::Calling if missed > 0 => (Some(crate::ui::calls_page::badge_text(missed)), format!("{}, {}", tr(label), crate::ui::calls_page::missed_tip(missed))),
                            _ => (None, tr(label).to_string()),
                        };
                        let shown = if self.rail_labels() { tr(label) } else { tip.as_str() }; // wide: the label stays the label, the badge says the rest
                        if self.rail_item(ui, t, if on { on_icon } else { off }, shown, on, badge.as_deref(), h).clicked() { self.set_tab(tab) }
                        ui.add_space(gap);
                        // Under Messaging: the plugins whose chats have a space of their own, each with its icon (ui/external.rs).
                        if tab == Tab::Messaging { self.rail_chat_spaces(ui, t, chat_space.as_deref(), h, gap); }
                    },
                }
            }
            if let Some(r) = more_rect { self.rail_more_menu(ctx, t, r); }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let bh = 40.0;
                if self.ui_shown(&G, "help") && self.rail_item(ui, t, "help-circle-filled", tr("Help"), false, None, bh).clicked() { system::open(super::super::profile_menu::HELP_CENTER_URL) }
                let on = self.tab == Tab::Settings;
                if self.ui_shown(&G, "settings") && self.rail_item(ui, t, "settings-filled", tr("Settings"), on, None, bh).clicked() { self.set_tab(Tab::Settings) }
                self.rail_update_button(ui, t, bh); // above the gear while a newer version is known (ui/update_dialog.rs)
            });
        });
    }

    /// One entry per plugin whose chats have a space of their own: its icon (its initials without one), name and unread dot.
    fn rail_chat_spaces(&mut self, ui: &mut egui::Ui, t: &Th, open: Option<&str>, h: f32, gap: f32) {
        for src in self.chat_spaces() {
            let pic = self.chat_icon(ui.ctx(), &src).map(|p| (p.0, p.2));
            let on = open == Some(src.key.as_str());
            let resp = self.rail_entry(ui, t, "", &src.name, on, (src.unread > 0).then_some(""), None, h, pic);
            if pic.is_none() {
                let ic = if self.rail_labels() { pos2(resp.rect.left() + 20.0, resp.rect.center().y) } else { resp.rect.center() };
                let col = if on { t.at(tok!("navigationtab-text:checked")) } else { t.at(tok!("navigationtab-text")) };
                let initials: String = src.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect();
                ui.painter().text(ic, egui::Align2::CENTER_CENTER, initials, semibold(12.0), col);
            }
            if resp.clicked() { self.open_chat_space(&src.key); }
            ui.add_space(gap);
        }
    }

    /// The "…" rail entry; returns its rect (the menu's anchor).
    fn rail_more(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, t: &Th, h: f32) -> Rect {
        let more = self.rail_item(ui, t, "more-regular", tr("More"), false, None, h);
        if more.clicked() { super::super::menu::menu_toggle(ctx, "more"); }
        more.rect
    }

    /// The "…" menu: rail entries the user hid (Settings > Customize the interface), then its own entries that aren't hidden.
    /// Built only while it is open.
    fn rail_more_menu(&mut self, ctx: &egui::Context, t: &Th, anchor: Rect) {
        use super::super::menu::{Entry, Item};
        use crate::ui::customize::{self as cz, MORE};
        if !super::super::menu::menu_is_open(ctx, "more") { return; }
        let mut items: Vec<Entry> = cz::rail_overflow(self.ui_patch).map(|e| Item::new(e.id, tr(e.label)).icon(e.icon).entry()).collect();
        if !items.is_empty() { items.push(Entry::Sep); }
        let shown = |id: &str| self.ui_patch.shown(&MORE, id);
        if shown("voicemail") { items.push(Item::new("voicemail", tr("Voicemail")).icon("voicemail-regular").entry()); }
        if shown("plugins") { items.push(Item::new("plugins", tr("Plugins & Themes")).icon("apps-regular").entry()); }
        // The "Info" entry; the settings page can show `credits_ui` itself and drop this item.
        if shown("about") { items.push(Item::new("about", tr("About Webox")).icon("info-circle-regular").entry()); }
        if shown("labels") {
            if items.last().is_some_and(|e| !matches!(e, Entry::Sep)) { items.push(Entry::Sep); }
            items.push(Item::new("rail", if self.rail_labels() { tr("Hide labels") } else { tr("Show labels") }).icon("application-panel-regular").shortcut("Alt+Shift+Q").entry());
        }
        if matches!(items.last(), Some(Entry::Sep)) { items.pop(); }
        if items.is_empty() { items.push(Item::new("none", tr("All items are hidden")).disabled().entry()); }
        if let Some(a) = super::super::menu::webex_menu(ctx, &mut self.icons, t, "more", anchor, super::super::menu::Side::Right, super::super::menu::Align::Left, false, &items) {
            match a.as_str() {
                "voicemail" => self.set_tab(Tab::Voicemail),
                // The plugin list lives in Settings > Plugins.
                "plugins" => { self.set_tab(Tab::Settings); ctx.data_mut(|d| d.insert_temp(egui::Id::new("settings-goto"), super::super::settings::nav::Page::Plugins)); }
                "about" => super::super::menu::menu_open(ctx, "about"),
                "rail" => self.act(Act::ToggleRail, ctx),
                "help" => system::open(super::super::profile_menu::HELP_CENTER_URL),
                "settings" => self.set_tab(Tab::Settings),
                id => if let Some(e) = rail_tab(id) { self.set_tab(e.0) },
            }
        }
    }

    /// The nav toggle on the rail / list boundary: while the pointer is near the edge a 1 px #444444 line (white 20 %,
    /// navigation-bar-divider-1) runs down it and a 20 pt round button (fill = the window gradient bottom #0F0F0F, ring white
    /// 70 %, thin chevron) sits centred in the area under the header. ">" opens the labelled rail, "<" closes it (same as
    /// Alt+Shift+Q, ToggleNavigationMenu).
    /// Whether the rail shows its labels: the person's choice (Alt+Shift+Q), unless the layout fixes it (`rail` variant
    /// `labels: never | always`).
    pub(crate) fn rail_labels(&self) -> bool {
        match self.layout.variant(crate::ui::layout::Component::Rail, "labels") { "never" => false, "always" => true, _ => self.rail_wide }
    }

    /// The rail's width this frame: expand / collapse slides it between RAIL_NARROW and RAIL_WIDE.
    pub(crate) fn rail_width(&self, ctx: &egui::Context) -> f32 {
        let k = ctx.animate_bool_with_time(egui::Id::new("rail-open"), self.rail_labels(), M::RailExpand.secs());
        RAIL_NARROW + (RAIL_WIDE - RAIL_NARROW) * k
    }

    pub(crate) fn rail_edge_button(&mut self, ctx: &egui::Context, t: &Th) {
        let k = ctx.animate_bool_with_time(egui::Id::new("rail-open"), self.rail_labels(), M::RailExpand.secs());
        let e = edge_inset(ctx);
        let bx = (e + RAIL_NARROW + (RAIL_WIDE - RAIL_NARROW) * k).round();
        let screen = ctx.screen_rect();
        let top = e + header_h();
        let cy = top + (screen.height() - e - top) / 2.0;
        let btn = Rect::from_center_size(pos2(bx - 0.5, cy), Vec2::splat(20.0));
        let near = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| (p.x - bx).abs() < 10.0 && p.y > top && ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background || l.id == egui::Id::new("rail-edge"))); // not under an overlay
        if !near { return; }
        egui::Area::new(egui::Id::new("rail-edge")).fixed_pos(pos2(bx - 11.0, top)).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.set_clip_rect(Rect::from_min_size(pos2(bx - 11.0, top), Vec2::new(22.0, screen.height() - e - top)));
            ui.painter().vline(bx - 0.5, top..=(screen.bottom() - e), Stroke::new(1.0_f32, t.sep));
            let resp = ui.interact(btn, egui::Id::new("rail-edge-btn"), Sense::click());
            ui.painter().circle_filled(btn.center(), 10.0, t.win_b);
            ui.painter().circle_stroke(btn.center(), 9.4, Stroke::new(1.2_f32, if resp.hovered() { t.at(tok!("navigationtab-text:checked")) } else { t.at(tok!("navigationtab-text")) }));
            self.icons.paint(ui, if self.rail_labels() { "arrow-left-optical_10" } else { "arrow-right-optical_10" }, Rect::from_center_size(btn.center(), Vec2::splat(11.0)), t.text1);
            // Tooltip: the pack's "Expand or collapse navigation menu" with the shortcut.
            if resp.on_hover_text(format!("{} (Alt+Shift+Q)", tr("Expand or collapse navigation menu"))).clicked() { self.act(Act::ToggleRail, ctx) }
        });
    }
}
