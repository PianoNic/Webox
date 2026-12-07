#![allow(clippy::too_many_arguments)]
use crate::*;

/// Widest the list card may be: `space_list.width.max` (400), and the chat keeps `conversation.width.min` (560) plus the gap
/// between the cards, so its tabs and icons never collide in a small window; never below `space_list.width.min`.
fn list_width_max(screen_w: f32, rail_w: f32, gap: f32) -> f32 { L::ListWidthMax.get().min(screen_w - rail_w - gap - L::ConvWidthMin.get()).max(L::ListWidthMin.get()) }

/// The flat space list's frame (`space_list` variant `style: flat`): its fill with the rounded top-left corner, and a 1 pt
/// `space_list.border` line along its left and top edges that follows the corner (Discord's `.sidebarList` with
/// `.sidebarListRounded`); no line on its right: the conversation's fill sets it off.
fn night_list_frame(p: &egui::Painter, r: Rect, t: &Th) {
    let k = L::ListCorner.get();
    p.rect_filled(r, egui::CornerRadius { nw: k as u8, ..Default::default() }, t.card);
    let (x, y) = (r.left() + 0.5, r.top() + 0.5);
    let c = pos2(x + k - 0.5, y + k - 0.5);
    let mut pts = vec![pos2(x, r.bottom())];
    pts.extend((0..=12).map(|i| { let a = std::f32::consts::PI * (1.0 + 0.5 * i as f32 / 12.0); c + (k - 0.5) * Vec2::new(a.cos(), a.sin()) }));
    pts.push(pos2(r.right(), y));
    p.add(egui::Shape::line(pts, Stroke::new(1.0_f32, t.c(C::SpaceListBorder))));
}

impl App {
    /// Width of the list card (default 367 pt), stored as "list_w" in the settings JSON. Limits: see [`list_width_max`].
    pub(crate) fn list_card_width(&self, ctx: &egui::Context) -> f32 {
        let rail_w = self.layout.rect(crate::ui::layout::Component::Rail).map_or(if self.rail_labels() { RAIL_WIDE } else { super::chrome::RAIL_NARROW }, |r| r.width());
        let (key, default, min, max) = self.list_width_rule(ctx.screen_rect().width(), rail_w);
        let shot = self.shot.is_some().then(|| std::env::var("WEBOX_SHOT_LISTW").ok().and_then(|v| v.parse::<f32>().ok())).flatten();
        let w = shot.or_else(|| ctx.data(|d| d.get_temp::<f32>(egui::Id::new(key)))).or_else(|| self.settings[key].as_f64().map(|v| v as f32)).unwrap_or(default);
        w.clamp(min, max)
    }

    /// The list card's width: its settings key, default, narrowest and widest (theme values). The flat list keeps its own
    /// `size`), the chat keeping 480 pt.
    fn list_width_rule(&self, screen_w: f32, rail_w: f32) -> (&'static str, f32, f32, f32) {
        let flat = crate::ui::look::get().flat_list;
        (if flat { "night_list_w" } else { "list_w" }, L::ListWidth.get(), L::ListWidthMin.get(), list_width_max(screen_w, rail_w, if flat { 0.0 } else { 4.0 }))
    }

    /// The drag handle in the 4 px gap between the list card and the chat card: resize cursor, a thin line on hover, double-click resets.
    pub(crate) fn list_splitter(&mut self, ctx: &egui::Context, t: &Th, card_w: f32) {
        let rail_w = self.layout.rect(crate::ui::layout::Component::Rail).map_or_else(|| self.rail_width(ctx), |r| r.width());
        let e = super::chrome::edge_inset(ctx); // the not-maximised margin around all content
        // Night Chat: no gap, the handle is the list's right edge (4 pt wide).
        let night = crate::ui::look::get().flat_list;
        let x = e + rail_w + card_w + if night { 0.0 } else { 2.0 };
        let screen = ctx.screen_rect();
        let (key, default, min, max) = self.list_width_rule(screen.width() - 2.0 * e, rail_w);
        let list_top = self.layout.rect(crate::ui::layout::Component::SpaceList).map_or(e + super::chrome::header_h(), |r| r.top());
        let area = if night { Rect::from_min_max(pos2(x - 4.0, list_top), pos2(x, screen.bottom() - e)) }
            else { Rect::from_min_max(pos2(x - 5.0, e + super::chrome::header_h()), pos2(x + 5.0, screen.bottom() - e)) };
        egui::Area::new(egui::Id::new("list-splitter")).fixed_pos(area.min).order(egui::Order::Foreground).show(ctx, |ui| {
            let resp = ui.allocate_rect(area, Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                if night { ui.painter().rect_filled(area, 0.0, if resp.dragged() { t.focus } else { t.selected }); }
                else { ui.painter().vline(x, (e + super::chrome::header_h() + 10.0)..=(screen.bottom() - e), Stroke::new(2.0_f32, if resp.dragged() { t.focus } else { t.sep })); }
            }
            if resp.dragged() {
                if let Some(p) = ctx.input(|i| i.pointer.interact_pos()) {
                    let w = p.x - e - rail_w - if night { 0.0 } else { 2.0 };
                    ctx.data_mut(|d| d.insert_temp(egui::Id::new(key), w.clamp(min, max)));
                }
            }
            if resp.double_clicked() { ctx.data_mut(|d| d.insert_temp(egui::Id::new(key), default)); self.save_list_w(key, default); }
            if resp.drag_stopped() { let w = ctx.data(|d| d.get_temp::<f32>(egui::Id::new(key))).unwrap_or(default); self.save_list_w(key, w); }
        });
    }

    fn save_list_w(&mut self, key: &str, w: f32) {
        if self.shot.is_some() { return; }
        self.settings[key] = json!(w);
        system::save_settings(&self.cfg, &self.settings);
    }

    pub(crate) fn messaging(&mut self, ctx: &egui::Context, t: &Th, now: f64) {
        self.list_panel(ctx, t);
        self.conversation_panel(ctx, t, now);
    }

    /// The space list card on the left, when the layout shows it (its width and side from the layout), with the self panel
    /// at its foot when the layout asks for it (`space_list` variant `footer: self_panel`, Night Chat).
    pub(crate) fn list_panel(&mut self, ctx: &egui::Context, t: &Th) {
        // The list card's width and whether it shows come from the layout (its region is the card).
        let list = self.layout.rect(crate::ui::layout::Component::SpaceList);
        let card_w = list.map_or(0.0, |r| r.width());
        let footer = self.layout.slot_view(crate::ui::layout::Component::SpaceList, "footer").map(str::to_string);
        let top = self.layout.slot_view(crate::ui::layout::Component::SpaceList, "top").map(str::to_string);
        let footer_top = self.layout.slot_view(crate::ui::layout::Component::SpaceList, "footer_top").map(str::to_string);
        let bare = self.layout.variant(crate::ui::layout::Component::SpaceList, "header") == "none";
        let night = crate::ui::look::get().flat_list;
        if list.is_some() {
            // Card with a 4 px gap to the conversation card (Night Chat: none).
            let gap = if night { 0 } else { 4 };
            egui::SidePanel::left("spaces").exact_width(card_w + gap as f32).resizable(false).show_separator_line(false)
                .frame(egui::Frame::default().inner_margin(egui::Margin { left: 0, right: gap, top: 0, bottom: 0 })).show(ctx, |ui| {
                // List card: theme-gradient-secondary, rounded top corners, flush bottom.
                let card = ui.available_rect_before_wrap();
                let _ = ui.allocate_rect(card, Sense::hover());
                let crect = card;
                if night { night_list_frame(ui.painter(), crect, t); }
                else { vgrad(ui.painter(), crect, L::CardRadius.get(), t.card, t.card_b); crate::ui::theme::decor::card(ui.painter(), crect, L::CardRadius.get(), true); }
                let inset = L::FooterInset.get();
                let mut bottom = if footer.is_some() { crect.bottom() - L::FooterHeight.get() - inset } else { crect.bottom() };
                // Above the footer: the layout's `footer_top` view as high as it wants (WebCord's voice panel while a call runs;
                // nothing, and no room taken, while its view hides itself).
                let above = footer_top.and_then(|v| {
                    let room = Vec2::new(crect.width() - 1.0 - 2.0 * inset, (bottom - crect.top()) / 2.0);
                    let h = self.view_size(ui, t, &v, room, None).map_or(0.0, |s| s.y.min(room.y));
                    (h > 0.0).then(|| { bottom -= h + inset; (v, Rect::from_min_size(pos2(crect.left() + 1.0 + inset, bottom), Vec2::new(room.x, h))) })
                });
                // Night Chat: the rows run 8 from the list's left (after its 1 pt border) and leave 8 for the thin scroll bar.
                let (l, r) = if night { (1.0 + 8.0, 0.0) } else { (8.0, 6.0) };
                // Without its title row the list starts at the card's top, under the layout's `top` view (as high as it wants).
                let mut y = crect.top() + if bare { 0.0 } else { crate::ui::theme::density::m().list_top };
                if let Some(v) = top {
                    use crate::ui::view::bind::V;
                    use std::borrow::Cow;
                    let chats = self.chat_space().and_then(|k| self.plugins.chat_sources().into_iter().find(|s| s.key == k)).map(|s| s.name);
                    let team = chats.or_else(|| self.team_sel.as_deref().and_then(|id| self.teams.iter().find(|x| x.id == id)).map(|x| x.name.clone())).unwrap_or_default();
                    let page = match self.state(crate::app::bus::StateKey::NavPage) { crate::app::bus::StateVal::Str(s) => s.to_string(), _ => String::new() };
                    let given = crate::ui::view::Given { key: "list-top", avatar: None, vals: vec![V::Str(Cow::Owned(team)), V::Str(Cow::Owned(page))] };
                    let room = Rect::from_min_max(pos2(crect.left() + 1.0, y), pos2(crect.right(), bottom));
                    let h = self.view_size(ui, t, &v, room.size(), Some(&given)).map_or(0.0, |s| s.y.min(room.height()));
                    self.draw_view(ui, t, &v, Rect::from_min_size(room.min, Vec2::new(room.width(), h)), Some(&given));
                    y += h;
                }
                let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(crect.left() + l, y), pos2(crect.right() - r, bottom))));
                c.set_min_size(c.available_size());
                self.space_list(&mut c, t);
                // The footer view (Night Chat's self panel) under the rows.
                if let Some((v, r)) = &above { self.draw_view(ui, t, v, *r, None); }
                let bottom = above.as_ref().map_or(bottom, |(_, r)| r.bottom() + inset);
                if let Some(v) = footer {
                    let mut r = Rect::from_min_max(pos2(crect.left() + 1.0 + inset, bottom), pos2(crect.right() - inset, crect.bottom() - inset));
                    if self.self_panel_spans() { // across the rail and the list, as a card of its own on a layer above both
                        let rail_left = self.layout.rect(crate::ui::layout::Component::Rail).filter(|rr| rr.right() <= crect.left() + 1.0).map_or(crect.left(), |rr| rr.left());
                        r.min.x = rail_left + inset;
                        let ctx = ui.ctx().clone();
                        egui::Area::new(egui::Id::new("self-panel")).fixed_pos(r.min).order(egui::Order::Middle).show(&ctx, |ui| {
                            ui.set_clip_rect(r.expand(8.0));
                            let _ = ui.allocate_exact_size(r.size(), Sense::hover());
                            self.self_panel_card(ui, t, r);
                            self.draw_view(ui, t, &v, r, None);
                        });
                    } else { self.draw_view(ui, t, &v, r, None); }
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(crate::ui::audio_menu::PANEL_RECT), r));
                }
            });
        }

        if list.is_some() { self.list_splitter(ctx, t, card_w); }
    }

    /// Whether the list's footer (the self panel) spans the rail and the list (`space_list` variant `self_panel: span`): only
    /// while the list and its footer show.
    pub(crate) fn self_panel_spans(&self) -> bool {
        use crate::ui::layout::Component;
        self.layout.rect(Component::SpaceList).is_some() && self.layout.slot_view(Component::SpaceList, "footer").is_some()
            && self.layout.variant(Component::SpaceList, "self_panel") == "span"
    }

    /// What the rail leaves free at its bottom for a spanning self panel: the panel and the gaps around it.
    pub(crate) fn self_panel_room(&self) -> f32 {
        if self.self_panel_spans() { L::FooterHeight.get() + 2.0 * L::FooterInset.get() } else { 0.0 }
    }

    /// The spanning self panel's card in `r`: your cover picture cropped to fill it, else a colour from your picture, under a
    /// dark veil that keeps the name and buttons readable; else `night.panel.background`. A `night.panel.border` line round it.
    fn self_panel_card(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect) {
        use crate::ui::theme::values::C;
        let ctx = ui.ctx().clone();
        const RADIUS: f32 = 8.0;
        let p = ui.painter().clone();
        p.add(egui::Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(if t.light { 20 } else { 60 }) }.as_shape(r, RADIUS));
        p.rect_filled(r, RADIUS, t.c(C::NightPanel));
        // A dark veil in dark themes, a light one in light ones (a Discord light colour scheme), so the text keeps its contrast.
        let veil = |a: u8| if t.light { Color32::from_white_alpha(a.saturating_add(40)) } else { Color32::from_black_alpha(a) };
        match self.my_cover(&ctx) {
            Some((tex, size)) => {
                egui::Image::from_texture(egui::load::SizedTexture::new(tex, r.size())).uv(super::profile_panel::fill_uv(size, r)).corner_radius(RADIUS).paint_at(ui, r);
                p.rect_filled(r, RADIUS, veil(150)); // the name and status stay readable over the cover
            }
            None => {
                let (id, email) = (self.me.id.clone(), self.me.email.clone());
                let _ = self.photo_for(&ctx, &id, &email); // decodes the picture, which notes its average colour
                let avg = self.photos.avg_color(&id).or_else(|| self.photos.avg_color(&email));
                if let Some(c) = avg.map(super::profile_panel::banner_tint) {
                    p.rect_filled(r, RADIUS, c);
                    p.rect_filled(r, RADIUS, veil(110));
                }
            }
        }
        p.rect_stroke(r, RADIUS, Stroke::new(1.0_f32, t.c(C::NightPanelBorder)), egui::StrokeKind::Inside);
    }

    /// The conversation (or the create-space / new-message / invite pane) in the rest of the window.
    fn conversation_panel(&mut self, ctx: &egui::Context, t: &Th, now: f64) {
        // No right margin: the chat card reaches the window's right edge; the 4 pt gap is only between the list card and the chat card.
        egui::CentralPanel::default().frame(egui::Frame::default().inner_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: 0 })).show(ctx, |ui| {
                ui.set_min_size(ui.available_size());
                self.finish_create_space(ui.ctx());
                self.finish_direct(ui.ctx());
                // A theme's flat look never shows the create-space pane (ui/create_dm.rs has its popout and dialog): nothing
                // selected is an empty conversation card.
                let flat = super::create_dm::on();
                if flat { self.new_space = None; }
                if self.new_space.is_none() && self.tab == Tab::Messaging && !super::new_message::is_open(ui.ctx()) && !super::invite::is_open(ui.ctx()) {
                    if let Some(id) = self.external_open() { return self.external_conversation(ui, t, &id); }
                    // A plugin's own space without an open chat: the empty conversation card.
                    if self.selected.is_none() && self.chat_space().is_some() {
                        let full = ui.max_rect();
                        return vgrad(ui.painter(), Rect::from_min_max(full.min, pos2(full.max.x + 10.0, full.max.y)), L::CardRadius.get(), t.conv, t.conv_b);
                    }
                }
                // Nothing selected and no other pane open: the create-space pane is the empty view (as at startup).
                if self.selected.is_none() && self.new_space.is_none() && self.tab == Tab::Messaging && !super::new_message::is_open(ui.ctx()) && !super::invite::is_open(ui.ctx()) {
                    if flat {
                        let full = ui.max_rect();
                        return vgrad(ui.painter(), Rect::from_min_max(full.min, pos2(full.max.x + 10.0, full.max.y)), 10.0, t.conv, t.conv_b);
                    }
                    self.new_space = Some(String::new());
                }
                if self.new_space.is_some() { self.create_space_screen(ui, t, now) }
                else if self.selected.is_none() && super::new_message::is_open(ui.ctx()) { self.new_message_screen(ui, t, now) }
                else if self.selected.is_none() && super::invite::is_open(ui.ctx()) { self.invite_screen(ui, t, now) }
                else { self.conversation(ui, t, now) }
        });
        self.space_menus(ctx, t, now);
    }

    pub(crate) fn space_list(&mut self, ui: &mut egui::Ui, t: &Th) {
        if self.search_results(ui, t) { return; }
        let dm = crate::ui::theme::density::m();
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
        use crate::ui::layout::Component as Cp;
        // `header: none`: no title row, filter, tabs or recommended messages (the layout's `top` view replaces them), so
        // nothing may stay filtered out of sight. `sections: flat`: one list, favourites in it.
        let bare = self.layout.variant(Cp::SpaceList, "header") == "none";
        let flat = self.layout.variant(Cp::SpaceList, "sections") == "flat";
        if bare {
            self.filter = Filter::None;
            self.list_tab = ListTab::All;
        }
        let mut filter_rect = Rect::NOTHING;
        // A plugin's own space (ui/external.rs): only its chats, under its name.
        let chats = self.chat_space().and_then(|k| self.plugins.chat_sources().into_iter().find(|s| s.key == k));
        if !bare {
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let title = match (&self.team_sel, self.tab) {
                _ if chats.is_some() => chats.as_ref().map(|s| s.name.clone()).unwrap_or_default(),
                (Some(id), _) => self.teams.iter().find(|x| &x.id == id).map(|x| x.name.clone()).unwrap_or_default(),
                (None, Tab::Teams) => "Teams".into(),
                _ => tr("Messaging").into(),
            };
            ui.label(RichText::new(title).font(semibold(19.0)).color(t.text1));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                ui.painter().circle_filled(r.center(), 14.0, if resp.hovered() { t.white_btn.gamma_multiply(0.85) } else { t.white_btn });
                self.icons.paint(ui, "plus-regular", Rect::from_center_size(r.center(), Vec2::splat(16.0)), t.white_btn_text);
                if resp.on_hover_text(crate::shortcuts::native_hint(&format!("{} (Ctrl+Shift+N)", tr("Create a space")))).clicked() { self.new_space = Some(String::new()) }
                // Filter glyph 10.4 x 8.8 pt centred 65.2 pt and the + centred 24 pt from the card's right edge (41.2 apart; here
                // 28 / 2 + 5.2 + 8 spacing + 28 / 2), glyph drawn at 16.
                ui.add_space(5.2);
                let tint = if self.filter == Filter::None { t.text2 } else { t.link };
                let fr = self.icons.button(ui, "filter-regular", 28.0, 16.0, tint, t.hover).on_hover_text(tr("Filter"));
                if fr.clicked() { super::menu::menu_toggle(ui.ctx(), "filters"); }
                filter_rect = fr.rect;
            });
        });
        {
            let mut items: Vec<super::menu::Entry> = FILTERS.iter().enumerate().map(|(i, (f, name))| super::menu::Item::new(&i.to_string(), tr(name)).checked(self.filter == *f).entry()).collect();
            items.extend(self.filter_menu_options()); // "Show compact view" (chrome/compact_list.rs)
            if let Some(a) = super::menu::webex_menu(ui.ctx(), &mut self.icons, t, "filters", filter_rect, super::menu::Side::Below, super::menu::Align::Right, true, &items) {
                if a == super::chrome::compact_list::MENU_ID { let on = !self.compact_view(); self.set_compact_view(on); }
                else if let Some((f, _)) = a.parse::<usize>().ok().and_then(|i| FILTERS.get(i)) { self.filter = *f; }
            }
        }
        }
        if self.tab == Tab::Teams && self.team_sel.is_none() {
            ui.add_space(8.0);
            for tm in self.teams.clone() {
                let n = self.spaces.iter().filter(|s| s.team == tm.id).count();
                if self.row(ui, t, &tm.name, &format!("{n} spaces"), t.text2, false, false, true, Some(team_tones(t, tm.color, &tm.id).0), None, None).clicked() { self.team_sel = Some(tm.id.clone()); }
            }
            return;
        }
        if !bare {
        ui.add_space(dm.list_title_gap);
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (l, name) in [(ListTab::All, "All"), (ListTab::Direct, "Direct"), (ListTab::Spaces, "Spaces"), (ListTab::Public, "Public")] {
                if text_tab(ui, tr(name), self.list_tab == l, t, t.tab_on).clicked() { self.list_tab = l }
            }
        });
        ui.add_space(3.0);
        }
        // The scroll bar with arrow buttons (a 16 pt rounded track with a chevron at each end, as on the message list); the rows
        // leave its width free. Night Chat: a thin bar that shows while the list is hovered, in the 8 pt right of the rows.
        let night = crate::ui::look::get().flat_list;
        let area = if night { crate::ui::look::thin_scroll(ui); crate::ui::widgets::vscroll().auto_shrink([false; 2]) }
            else { crate::ui::widgets::vscroll().auto_shrink([false; 2]).arrow_bar(!t.light) };
        area.show(ui, |ui| {
            ui.set_max_width(ui.available_width() - if night { 8.0 } else { crate::ui::autoscroll::BAR_W });
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(dm.list_scroll_top);
            if chats.is_some() { return self.external_rows(ui, t); }
            // "Recommended messages" entry at the top of the list: mint disc with a blue bolt (Settings > Customize the interface can hide it).
            if !bare && self.ui_shown(&super::customize::LIST, "recommended") {
                let (full, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), dm.recommended_h), Sense::hover());
                let r = Rect::from_min_max(full.min + Vec2::new(12.0, 0.0), full.max - Vec2::new(4.0, 0.0));
                let resp = ui.interact(r, ui.id().with("recommended"), Sense::click());
                if resp.hovered() { ui.painter().rect_filled(r, dm.recommended_h / 2.0, t.hover); }
                let c = r.left_center() + Vec2::new(dm.recommended_disc / 2.0 - 4.0, 0.0);
                // highlights_avatar_120.svg: #BEFADE disc with the blue bolt.
                self.icons.art(ui, "highlights_avatar_120", Rect::from_center_size(c, Vec2::splat(dm.recommended_disc)));
                ui.painter().text(r.left_center() + Vec2::new(dm.recommended_disc + 8.0, 0.0), egui::Align2::LEFT_CENTER, tr("Recommended messages"), FontId::proportional(16.4), t.text2);
                if resp.clicked() { self.filter = if self.filter == Filter::Notifications { Filter::None } else { Filter::Notifications } }
                ui.add_space(dm.recommended_gap);
            }
            if self.skeleton_rows(ui, t) { return; }
            let mut list = self.visible_idx();
            // Discord's DM list (`home: no_teams`, at home): favourites are its pinned DMs, on top (newest first among them as
            // among the others), no section header.
            if flat && self.team_sel.is_none() && self.layout.variant(Cp::SpaceList, "home") == "no_teams" {
                super::chrome::server_bar::pinned_first(&mut list, |i| self.spaces[i].favorite);
            }
            if flat {
                if super::new_message::is_open(ui.ctx()) { self.new_message_row(ui, t); }
                for &i in &list { self.space_row_at(ui, t, i) }
                self.external_rows(ui, t);
                return;
            }
            let (fav, other): (Vec<usize>, Vec<usize>) = list.into_iter().partition(|&i| self.spaces[i].favorite);
            if !fav.is_empty() && self.section(ui, t, "fav", "Favorites", true) { ui.add_space(3.0); for &i in &fav { self.space_row_at(ui, t, i) } }
            self.external_rows(ui, t);
            if !other.is_empty() && (fav.is_empty() || self.section(ui, t, "other", "Other", false)) {
                ui.add_space(3.0);
                if super::new_message::is_open(ui.ctx()) { self.new_message_row(ui, t); } // the temporary "New message" row
                for &i in &other { self.space_row_at(ui, t, i) }
            }
        });
    }
}

#[cfg(test)]
mod list_width_tests {
    #[test]
    fn list_width_limits_are_the_originals() {
        // Wide window: at most 400.
        assert_eq!(super::list_width_max(1920.0, 58.0, 4.0), 400.0);
        // Narrow window: the chat keeps 560, but never below the 280 minimum.
        assert_eq!(super::list_width_max(1000.0, 58.0, 4.0), 1000.0 - 58.0 - 4.0 - 560.0);
        assert_eq!(super::list_width_max(700.0, 58.0, 4.0), 280.0);
    }
}
