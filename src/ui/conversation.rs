#![allow(clippy::too_many_arguments)]
use crate::*;

/// The cover picture across the chat banner, drawn as the image itself: cropped to fill, rounded top corners (the card's
/// 10 pt), no overlay. Dark.png is used for both themes.
fn cover_banner(p: &egui::Painter, tex: egui::TextureId, r: Rect, uv: Rect, radius: f32, _card: Color32) {
    use egui::emath::GuiRounding;
    let r = r.round_to_pixels(p.ctx().pixels_per_point());
    let map = |q: egui::Pos2| pos2(egui::lerp(uv.left()..=uv.right(), (q.x - r.left()) / r.width()), egui::lerp(uv.top()..=uv.bottom(), (q.y - r.top()) / r.height()));
    // Antialiased rounded top corners (a plain triangle fan had stair-stepped ones).
    let pts = crate::ui::widgets::rounded_rect_points(r, [radius, 0.0, 0.0, radius], p.ctx().pixels_per_point(), f32::INFINITY);
    crate::ui::widgets::fill_convex_aa(p, &pts, tex, 1, |q| (Color32::WHITE, map(q)));
}
impl App {
    pub(crate) fn conversation(&mut self, ui: &mut egui::Ui, t: &Th, now: f64) {
        self.shot_script(ui.ctx()); // screenshot-mode test steps only (messages.rs)
        let Some(id) = self.selected.clone() else {
            ui.centered_and_justified(|ui| ui.label(RichText::new(if self.client.is_some() { self.status.as_str() } else { "Pick a space" }).color(t.text2)));
            return;
        };
        let space = self.spaces.iter().find(|s| s.id == id).cloned().unwrap_or_default();
        let person = if space.direct { self.direct_person(&space) } else { None };

        // The content card: theme-gradient-primary (#1A1A1A→#0F0F0F) over the whole panel,
        // rounded top corners, with the banner, messages and composer painted on top.
        let full = ui.max_rect();
        // Only the top-left corner is rounded: the card runs flat into the window's right edge, so it is painted 10 pt wider and
        // its right-hand rounding falls outside the window.
        crate::ui::theme::backdrop::surface(ui.painter(), full); // a Discord gradient scheme: its gradient under the card's own overlay
        vgrad(ui.painter(), Rect::from_min_max(full.min, pos2(full.max.x + 10.0, full.max.y)), L::CardRadius.get(), t.conv, t.conv_b);
        crate::ui::theme::decor::card(ui.painter(), Rect::from_min_max(full.min, pos2(full.max.x + 10.0, full.max.y)), L::CardRadius.get(), false);
        let dm = self.conv_metrics(); // banner geometry
        let banner = Rect::from_min_size(full.min, Vec2::new(full.width(), dm.banner_h));
        // A layout's search box at the right end of the header (`search: side`, WebCord): the header's own content keeps the rest.
        let view = self.header_view();
        let search_box = self.chat_search_box_rect(ui.ctx(), banner, if view.is_some() { banner.center().y } else { banner.top() + dm.banner_actions_y });
        let head = search_box.map_or(banner, |b| super::chat_search::header_rest(banner, b));
        let pin_rect = if let Some(v) = view { self.view_header(ui, t, &v, &space, person.as_ref(), head, now) }
            else if self.header_pills() { self.pills_header(ui, t, &space, person.as_ref(), head, now) } else {
            self.chat_header(ui, t, &space, person.as_ref(), head, now);
            self.space_tabs_row(ui, t, &space, head, now)
        };
        if let Some(b) = search_box {
            // The header's bottom line goes on under the box.
            ui.painter().hline(head.right()..=banner.right(), banner.bottom() - 1.0, Stroke::new(1.0_f32, t.sep));
            self.chat_search_box(ui, t, &space, b);
        }

        // A closed chat has the read-only notice instead of the composer (ui/closed.rs).
        // Editing a message: the live input box moves into the edit overlay at the top; the own one keeps its idle height (ui/edit_overlay.rs).
        let editing = matches!(self.compose, Compose::Edit { .. }) && !space.closed && !space.announcement;
        let composer_h = if space.closed || space.announcement { super::closed::notice_h() } else if editing { self.composer_idle_height() } else { self.composer_height(ui.ctx()) }; // grows with text rows / chips
        if space.closed && self.conv_tab == ConvTab::Profile { self.conv_tab = ConvTab::Messages; }
        // A layout's side panel: the search results (`search: side`) while a search is open, else the profile panel beside a 1:1
        // conversation (`profile_panel: side`, WebCord), a card floating below the header. The rest of the conversation narrows
        // to its left, in a child whose box and clip end at the panel.
        let side = if let Some(sr) = self.chat_search_panel_rect(ui.ctx(), full, banner.bottom()) {
            self.chat_search_panel(ui, t, sr);
            Some(sr.left())
        } else if let Some(pr) = self.profile_panel_rect(&space, full, banner.bottom()) {
            self.profile_panel(ui, t, &space, person.as_ref(), pr, now);
            Some(pr.left() - super::profile_panel::GAP)
        } else if let Some(mr) = self.member_list_rect(&space, full, banner.bottom()) {
            // A group space's member list (`member_list: side`, WebCord and Discord): flat, from the header to the bottom.
            self.member_list(ui, t, &space, mr, now);
            Some(mr.left())
        } else { None };
        if let Some(edge) = side {
            let rest = Rect::from_min_max(full.min, pos2(edge, full.bottom()));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(rest).layout(*ui.layout()));
            c.set_clip_rect(rest.intersect(ui.clip_rect()));
            self.conversation_rest(&mut c, t, &space, person.as_ref(), &id, banner, pin_rect, composer_h, editing, now);
            return;
        }
        self.conversation_rest(ui, t, &space, person.as_ref(), &id, banner, pin_rect, composer_h, editing, now);
    }

    /// The conversation below its header in `ui`'s box: the inline call stage, the messages or the open tab, the composer.
    fn conversation_rest(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, person: Option<&Person>, id: &str, banner: Rect, pin_rect: Rect, composer_h: f32, editing: bool, now: f64) {
        let full = ui.max_rect();
        let space = space.clone();
        // A layout that shows the call inside its conversation (`conversation` variant `call: inline`, WebCord): the stage
        // under the header, the messages below it (all of the conversation while the stage is in full screen).
        let mut top = banner.bottom();
        if self.inline_call_space() == Some(id) {
            top += self.inline_call_stage(ui, t, Rect::from_min_max(pos2(full.left(), top), full.max), now);
            if self.call.win.inline.full { self.space_dialogs(ui.ctx(), t, &space); return; }
        }
        let body = Rect::from_min_max(pos2(full.left(), top), pos2(full.right(), full.bottom() - composer_h));
        self.conversation_body(ui, t, &space, person, id, body, pin_rect, now);
        self.composer_area(ui, t, &space, Rect::from_min_max(pos2(full.left(), top), full.max), composer_h, editing, now);
        self.space_dialogs(ui.ctx(), t, &space);
    }

    /// The chat header (`chat_header`): the cover banner, the title with the favourite star, the status or team line and the
    /// call / meeting actions, inside `banner`.
    pub(crate) fn chat_header(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, person: Option<&Person>, banner: Rect, now: f64) {
        let dm = self.conv_metrics();
        // The banner picture: in a direct chat the other person's own cover (their own, else the global default "@default", via
        // App::cover_for); in a group space only the space's own cover, never the user's; no cover = the flat header. Cropped to
        // fill; textures are cached by the app (photos.rs), nothing is decoded per frame.
        let bar = self.header_bar();
        let cover_tex = if bar { None } else if space.direct {
            match &person { Some(p) => self.cover_for(ui.ctx(), &p.id, &p.email), None => None }
        } else { self.space_cover_tex(ui.ctx(), &space.id) };
        if let Some((tid, [w, h])) = cover_tex {
            let (ia, ra) = (w as f32 / h.max(1) as f32, banner.width() / banner.height());
            let uv = if ia > ra { let u = ra / ia; Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0)) }
                     else { let v = ia / ra; Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0)) };
            cover_banner(ui.painter(), tid, banner, uv, 10.0, t.conv);
        }
        let has_cover = cover_tex.is_some(); // title (semibold 20) + favourite star at x=21 / y=28 inside the card
        let title_g = ui.painter().text(pos2(banner.left() + 21.0, banner.top() + dm.banner_title_y), egui::Align2::LEFT_CENTER, &space.title, if bar { F::Title.semibold() } else { F::Banner.semibold() }, if has_cover { Color32::WHITE } else { t.text1 });
        let sr = Rect::from_center_size(pos2(title_g.right() + 21.0, banner.top() + dm.banner_actions_y), Vec2::splat(24.0));
        let sresp = ui.interact(sr, ui.id().with("fav-star"), Sense::click());
        self.icons.paint(ui, if space.favorite { "favorite-filled" } else { "favorite-regular" }, Rect::from_center_size(sr.center(), Vec2::splat(17.0)), if space.favorite { t.star } else { t.text2 });
        if sresp.on_hover_text(crate::shortcuts::native_hint(&format!("{} (Ctrl+Shift+F)", tr("Favorite")))).clicked() { self.act(Act::SpaceFavorite(space.id.clone(), !space.favorite), ui.ctx()) }
        let line = person.as_ref().map(|p| self.person_line(p, super::chrome::now_ms()));
        let (sub, sub_col) = header_subline(t, line, space, &self.teams, t.text2);
        if !sub.is_empty() && !bar { ui.painter().text(pos2(banner.left() + 21.0, banner.top() + dm.banner_sub_y), egui::Align2::LEFT_CENTER, sub, F::Secondary.font(), sub_col); }
        // Top-right actions: a group space shows the calendar button and the grey "Meet" pill; a direct space shows the round
        // action buttons.
        let cy = banner.top() + dm.banner_actions_y;
        if space.direct {
            // Direct-chat row (28 pt circles on a 34 pt pitch), right to left: video + handset (emerald-60), share (cobalt-60),
            // schedule (disabled look, gray-70), start-chat/AI ring (gray-40). Hover / pressed use the next palette steps (-70 / -80).
            // Glyphs are outline icons.
            let mut x = banner.right() - 22.0;
            let closed = space.closed; // closed chat: all five disabled
            let mut put = |s: &mut Self, ui: &mut egui::Ui, which: u8| -> egui::Response {
                let r = Rect::from_center_size(pos2(x - 14.0, cy), Vec2::splat(28.0));
                x -= 34.0;
                let resp = ui.interact(r, ui.id().with(("banner-btn", which)), if closed { Sense::hover() } else { Sense::click() });
                let (icon, fill, ring, glyph): (&'static str, Option<[Color32; 3]>, Color32, Color32) = match which {
                    // Closed: ink 20 % / 40 %.
                    0..=2 if closed => (["video-regular", "handset-regular", "share-screen-regular"][which as usize], Some([t.ink_a(0.2); 3]), Color32::TRANSPARENT, t.ink_a(0.4)),
                    3 if closed => ("calendar-add-regular", None, t.ink_a(0.2), t.ink_a(0.4)),
                    4 if closed => ("start-chat-regular", None, t.ink_a(0.2), t.ink_a(0.4)),
                    0 => ("video-regular", Some([t.c(C::CallButton), t.c(C::CallButtonHover), t.c(C::CallButtonDown)]), Color32::TRANSPARENT, Color32::WHITE),
                    1 => ("handset-regular", Some([t.c(C::CallButton), t.c(C::CallButtonHover), t.c(C::CallButtonDown)]), Color32::TRANSPARENT, Color32::WHITE),
                    2 => ("share-screen-regular", Some([t.c(C::ShareButton), t.c(C::ShareButtonHover), t.c(C::ShareButtonDown)]), Color32::TRANSPARENT, Color32::WHITE),
                    3 => ("calendar-add-regular", None, t.at(tok!("button-primary-background:disabled")), t.at(tok!("button-primary-background:disabled"))), // 20 %
                    _ => ("start-chat-regular", None, t.text2, t.text1),
                };
                let c = r.center();
                if let Some([n, h, p]) = fill {
                    ui.painter().circle_filled(c, 14.0, if resp.is_pointer_button_down_on() { p } else if resp.hovered() { h } else { n });
                } else {
                    if resp.hovered() && which == 4 && !closed { ui.painter().circle_filled(c, 14.0, t.ink_a(0.10)); }
                    ui.painter().circle_stroke(c, 13.5, Stroke::new(1.0_f32, ring));
                }
                s.icons.paint(ui, icon, Rect::from_center_size(c, Vec2::splat(16.0)), glyph);
                if resp.hovered() && !closed { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                resp
            };
            // Tooltips: "Video call" (PhoneWidgetBody), "Audio Call", "Screen Share", "Schedule a meeting. Share a link and
            // meet later". All three call buttons place the 1:1 call through the guarded call path (`start_call_with`); the video
            // button starts it with our camera on.
            let peer = person.as_ref().filter(|p| !p.email.is_empty()).map(|p| (p.email.clone(), p.name.clone()))
                .or_else(|| space.participants.iter().find(|p| !p.email.is_empty() && !p.email.eq_ignore_ascii_case(&self.me.email)).map(|p| (p.email.clone(), p.name.clone())));
            let mut call_peer = None; // Some(with video)
            // Where calling is impossible (`calls_offered`) the three call buttons are left out, not disabled.
            if self.calls_offered(space) {
                if put(self, ui, 0).on_hover_text(tr("Video call")).clicked() { call_peer = Some(true); }
                if put(self, ui, 1).on_hover_text(tr("Audio call")).clicked() { call_peer = Some(false); }
                if put(self, ui, 2).on_hover_text(tr("Screen share")).clicked() { call_peer = Some(false); }
            }
            if let Some(video) = call_peer { match &peer { Some((e, n)) => self.act(Act::CallStart { email: e.clone(), name: n.clone(), video }, ui.ctx()), None => self.toast(crate::cloud::locus::call_allowed("", None).err().unwrap_or_default(), now) } }
            if put(self, ui, 3).on_hover_text(tr("Schedule a meeting. Share the link and meet later")).clicked() {
                let inv: Vec<String> = peer.iter().map(|(e, _)| e.clone()).collect();
                self.open_scheduler(&space.title, &inv);
            }
            if put(self, ui, 4).on_hover_text(tr("AI summary")).clicked() { self.toast(tr("The AI summary is not available in this version"), now) }        } else {
            // "Meet" starts the space's meeting; while one runs it is the green "Join" ("Meeting in progress"). Both join the
            // space's meeting through its locus (cloud/locus/session.rs `join_space`); audio only.
            // Where no meeting can be started or joined (`calls_offered`) the pill is left out and the calendar moves right.
            let (label, tip) = meet_pill(space.meeting);
            let galley = ui.painter().layout_no_wrap(label.to_string(), F::BodyLarge.font(), Color32::WHITE);
            let w = if self.calls_offered(space) { (galley.size().x + 26.0).max(65.0) } else { 0.0 };
            let pill = Rect::from_center_size(pos2(banner.right() - 26.0 - w / 2.0, cy), Vec2::new(w, 28.0));
            if w > 0.0 {
                let in_call = self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none());
                let presp = ui.interact(pill, ui.id().with("meet-pill"), if in_call { Sense::hover() } else { Sense::click() });
                let down = presp.is_pointer_button_down_on();
                let fill = match (in_call, space.meeting) {
                    (true, _) => t.at(tok!("button-primary-background:disabled")),
                    // the call buttons' emerald (-60 / -70 hover / -80 pressed) for "join the running meeting"
                    (false, true) => if down { t.c(C::CallButtonDown) } else if presp.hovered() { t.c(C::CallButtonHover) } else { t.c(C::CallButton) },
                    // the enabled primary button (button-primary-background, as in ui/invite.rs)
                    (false, false) => if down { t.at(tok!("button-primary-background:pressed")) } else if presp.hovered() { t.at(tok!("button-primary-background:hovered")) } else { t.white_btn },
                };
                ui.painter().rect_filled(pill, 14.0, fill);
                let text = if in_call { t.at(tok!("button-primary-text:disabled")) } else if space.meeting { Color32::WHITE } else { t.white_btn_text };
                ui.painter().text(pill.center(), egui::Align2::CENTER_CENTER, label, F::BodyLarge.font(), text);
                if presp.hovered() && !in_call { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                if presp.on_hover_text(if in_call { tr("A call is already in progress.") } else { tip }).clicked() { self.join_space_meeting(space, now); }
            }
            // A 28 pt round S button, 6 pt before the pill.
            let cal = Rect::from_center_size(pos2(pill.left() - if w > 0.0 { 6.0 } else { 0.0 } - 14.0, cy), Vec2::splat(28.0));
            let cresp = ui.interact(cal, ui.id().with("cal-btn"), Sense::click());
            if cresp.hovered() { ui.painter().circle_filled(cal.center(), 14.0, t.hover); }
            ui.painter().circle_stroke(cal.center(), 13.5, Stroke::new(1.0_f32, t.at(tok!("button-secondary-border:disabled"))));
            self.icons.paint(ui, "calendar-add-regular", Rect::from_center_size(cal.center(), Vec2::splat(15.0)), t.ink_a(0.8));
            // The in-app scheduler with the space's people invited ("Schedule a meeting. Share a link and meet later").
            if cresp.on_hover_text(tr("Schedule a meeting. Share the link and meet later")).clicked() {
                let inv: Vec<String> = space.participants.iter().filter(|p| !p.email.is_empty() && !p.email.eq_ignore_ascii_case(&self.me.email)).map(|p| p.email.clone()).collect();
                self.open_scheduler(&space.title, &inv);
            }
        }
    }

    /// The space tabs row (`space_tabs`): Messages / People / Content / Meetings / Apps and the space actions (settings with
    /// its menu, search, pinned messages) on the banner. Returns the pin button's rect, which anchors the pinned-messages popover.
    pub(crate) fn space_tabs_row(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, banner: Rect, now: f64) -> Rect {
        let dm = self.conv_metrics();
        // Tabs: pills 28 px high centred 89 px below the card top; space actions at the right.
        let mut gear_rect = Rect::NOTHING;
        let mut pin_rect = Rect::NOTHING;
        let trow = Rect::from_min_size(pos2(banner.left() + 17.0, banner.top() + dm.banner_tabs_y), Vec2::new(banner.width() - 34.0, 28.0));
        let mut h = ui.new_child(egui::UiBuilder::new().max_rect(trow).layout(egui::Layout::left_to_right(egui::Align::Center)));
        h.spacing_mut().item_spacing.x = 12.0;
        h.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            // Direct chat = Messages / Profile / Content / Meetings / +Apps; space = Messages / People (N) / Content / Meetings /
            // +Apps ("People (N)").
            let second = if space.direct { (ConvTab::Profile, tr("Profile").to_string()) } else if space.participants.is_empty() { (ConvTab::People, tr("People").to_string()) } else { (ConvTab::People, format!("{} ({})", tr("People"), space.participants.len())) };
            for (ct, name) in [(ConvTab::Messages, tr("Messages").to_string()), second, (ConvTab::Content, tr("Content").to_string()), (ConvTab::Meetings, "Meetings".to_string()), (ConvTab::Apps, tr("Apps").to_string())] {
                if space.closed && ct == ConvTab::Profile { continue; } // closed chat: no Profile tab
                // Settings > Customize the interface; the open tab stays visible until another one is picked.
                let key = match ct { ConvTab::Profile | ConvTab::People => "people", ConvTab::Content => "content", ConvTab::Meetings => "meetings", ConvTab::Apps => "apps", ConvTab::Messages => "" };
                if !key.is_empty() && self.conv_tab != ct && !self.ui_shown(&super::customize::SPACE_TABS, key) { continue; }
                if text_tab(ui, &name, self.conv_tab == ct, t, t.tab_on).clicked() { self.conv_tab = ct }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 9.0;
                ui.add_space(27.0 - 17.0);
                let gear = self.icons.button(ui, "settings-regular", 28.0, 17.0, t.text1, t.tab_on).on_hover_text(tr("Space settings"));
                if gear.clicked() { super::menu::menu_toggle(ui.ctx(), "gear"); }
                gear_rect = gear.rect;
                // search = the search field with "In: <space>" (ui/search_results.rs), pin list = "Pinned messages" popover
                let sbtn = self.icons.button(ui, "search-regular", 28.0, 17.0, t.text1, t.tab_on).on_hover_text(tr("Search in space"));
                if sbtn.clicked() { self.find_in_space(ui.ctx(), &space.id); }
                let pbtn = self.icons.button(ui, "pin-list-regular", 28.0, 17.0, t.text1, t.tab_on).on_hover_text(tr("View pinned messages"));
                if pbtn.clicked() { super::space_tabs::pins_toggle(ui.ctx(), &space.id); }
                pin_rect = pbtn.rect;
            });
        });

        // The gear menu (German items), caret pointing up at the gear.
        let gear_items = self.gear_entries(space);
        if let Some(a) = super::menu::webex_menu(ui.ctx(), &mut self.icons, t, "gear", gear_rect, super::menu::Side::Below, super::menu::Align::Right, true, &gear_items) { self.space_action(ui.ctx(), &a, space, now); }
        pin_rect
    }

    /// The conversation's body in `body`: the message list (`message_list`) with its find, loading and welcome states, or
    /// the open space tab's page.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn conversation_body(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, person: Option<&Person>, id: &str, body: Rect, pin_rect: Rect, now: f64) {
        let (space, id) = (space.clone(), id.to_string());
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        let msgs = self.messages.get(&id).cloned().unwrap_or_default();
        // the tabs' bodies live in ui/space_tabs/ + ui/profile.rs
        match self.conv_tab {
            ConvTab::Messages => { if !self.find_view(&mut b, t, &space, &msgs) {
                // An empty direct chat shows the welcome item (ui/welcome.rs); until the first page is here: the loading item (or Retry);
                // a chat that loaded empty gets the welcome item.
                match self.list_load_state(&id) {
                    st @ (super::messages::ListLoad::Loading | super::messages::ListLoad::Failed) => self.list_loading_view(&mut b, &id, st),
                    _ => match self.welcome_for(&space) { Some(w) => self.welcome_item(&mut b, t, w, now), None => self.message_list(&mut b, t, &id, &msgs) },
                }
            } }
            _ => self.space_tab_body(&mut b, t, &space, person, &msgs, now),
        }
        self.pins_popover(ui.ctx(), t, pin_rect, &id);
    }

    /// The bottom of the conversation (`composer`): the composer, the read-only notice of a closed or announcement space, or
    /// the edit overlay over `below_banner` while a message is edited. `composer_h` is the composer's height.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn composer_area(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, below_banner: Rect, composer_h: f32, editing: bool, now: f64) {
        let (full, banner_bottom) = (below_banner, below_banner.top());
        let space = space.clone();
        // the message box lives in ui/composer/ (toolbar, emoji/mention popups, markdown, drafts).
        if space.closed { let r = Rect::from_min_max(pos2(full.left(), full.bottom() - composer_h), full.max); self.closed_notice(ui, t, r); }
        else if space.announcement { let r = Rect::from_min_max(pos2(full.left(), full.bottom() - composer_h), full.max); self.announcement_notice(ui, t, r); } // announcement space
        else if editing { self.edit_overlay(ui, t, &space, Rect::from_min_max(pos2(full.left(), banner_bottom), full.max), composer_h, now); }
        else { self.composer(ui, t, &space, now); }
    }
}

/// The group space header's meeting pill: "Meet" starts the space's meeting, "Join" joins the
/// one in progress; the tooltip is the official one ("Meeting in progress").
impl App {
    /// Whether the layout asks for the chat header as a bar (`conversation` variant `header: bar`).
    pub(crate) fn header_bar(&self) -> bool { matches!(self.layout.variant(crate::ui::layout::Component::Conversation, "header"), "bar" | "pills") }
    /// Whether the bar carries the space tabs as pills (`header: pills`, Night Chat): 49 pt, no tabs row below.
    pub(crate) fn header_pills(&self) -> bool { self.layout.variant(crate::ui::layout::Component::Conversation, "header") == "pills" }
    /// The conversation's header geometry: the density's, or the bar's (a 48 pt row with the title and actions, no cover, the
    /// tabs row below it: 84 pt in all instead of the banner).
    pub(crate) fn conv_metrics(&self) -> crate::ui::theme::density::Metrics {
        let mut m = *crate::ui::theme::density::m();
        if self.header_bar() { m.banner_h = 84.0; m.banner_title_y = 24.0; m.banner_actions_y = 24.0; m.banner_tabs_y = 50.0; }
        if self.header_pills() { m.banner_h = 49.0; }
        // A header view is as high as its root says.
        if let Some(h) = self.header_view().and_then(|v| self.layout.set.as_ref().and_then(|s| s.view(&v)).and_then(|n| n.h)) { m.banner_h = h; }
        m
    }

    /// Night Chat's chat header in `bar` (49 pt with its 1 pt bottom border): 16 in, a 20 pt icon, 9 to the title (16
    /// semibold) and the favourite star, a 24 pt divider, the space tabs as pills (32 high, corner 8, 12 padding, 8 apart);
    /// at the right, 8 in, 32 pt icon buttons 8 apart with 20 pt icons: the calls (or the space meeting) and scheduling, then
    /// pinned messages, search and the space settings. Returns the pin button's rect (the pinned-messages popover's anchor).
    pub(crate) fn pills_header(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, person: Option<&Person>, bar: Rect, now: f64) -> Rect {
        let (b_size, b_gap, b_icon) = crate::ui::look::icon_button();
        let p = ui.painter().clone();
        p.hline(bar.x_range(), bar.bottom() - 0.5, Stroke::new(1.0_f32, t.sep));
        let cy = bar.top() + 24.0;
        let closed = space.closed;
        // Icon buttons from the right.
        let mut x = bar.right() - 8.0;
        let button = |s: &mut Self, ui: &mut egui::Ui, x: &mut f32, icon: &'static str, key: &str, enabled: bool, on: bool, tint: Option<Color32>| -> egui::Response {
            let r = Rect::from_min_size(pos2(*x - b_size, cy - b_size / 2.0), Vec2::splat(b_size));
            *x -= b_size + b_gap;
            let resp = ui.interact(r, ui.id().with(("nc-hdr", key)), if enabled { Sense::click() } else { Sense::hover() });
            if resp.hovered() && enabled { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            let col = if !enabled { alpha(t.text2, 0.4) } else if on || resp.hovered() { t.text1 } else { tint.unwrap_or(t.text2) };
            s.icons.paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(b_icon)), col);
            resp
        };
        let gear = button(self, ui, &mut x, "settings-regular", "gear", true, super::menu::menu_is_open(ui.ctx(), "gear"), None);
        let gear_rect = gear.rect;
        if gear.on_hover_text(tr("Space settings")).clicked() { super::menu::menu_toggle(ui.ctx(), "gear"); }
        if button(self, ui, &mut x, "search-regular", "search", true, false, None).on_hover_text(tr("Search in space")).clicked() {
            self.find_in_space(ui.ctx(), &space.id);
        }
        let pins = button(self, ui, &mut x, "pin-list-regular", "pins", true, false, None);
        let pin_rect = pins.rect;
        if pins.on_hover_text(tr("View pinned messages")).clicked() { super::space_tabs::pins_toggle(ui.ctx(), &space.id); }
        // A 1 x 24 divider between the space's tools and the calls.
        p.vline(x - 4.0 + 0.5, (cy - 12.0)..=(cy + 12.0), Stroke::new(1.0_f32, t.sep));
        x -= 8.0 + 1.0;
        let invite: Vec<String> = space.participants.iter().filter(|p| !p.email.is_empty() && !p.email.eq_ignore_ascii_case(&self.me.email)).map(|p| p.email.clone()).collect();
        if button(self, ui, &mut x, "calendar-add-regular", "schedule", !closed, false, None).on_hover_text(tr("Schedule a meeting. Share the link and meet later")).clicked() {
            self.open_scheduler(&space.title, &invite);
        }
        if !self.calls_offered(space) {
            // No calling here: no call or meeting buttons at all.
        } else if space.direct {
            // Share, audio and video call: all three place the 1:1 call through the guarded call path; video with our camera on.
            let peer = person.filter(|p| !p.email.is_empty()).map(|p| (p.email.clone(), p.name.clone()))
                .or_else(|| space.participants.iter().find(|p| !p.email.is_empty() && !p.email.eq_ignore_ascii_case(&self.me.email)).map(|p| (p.email.clone(), p.name.clone())));
            let mut call = None;
            if button(self, ui, &mut x, "share-screen-regular", "share", !closed, false, None).on_hover_text(tr("Screen share")).clicked() { call = Some(false); }
            if button(self, ui, &mut x, "handset-regular", "audio", !closed, false, None).on_hover_text(tr("Audio call")).clicked() { call = Some(false); }
            if button(self, ui, &mut x, "video-regular", "video", !closed, false, None).on_hover_text(tr("Video call")).clicked() { call = Some(true); }
            if let Some(video) = call { match &peer { Some((e, n)) => self.act(Act::CallStart { email: e.clone(), name: n.clone(), video }, ui.ctx()), None => self.toast(crate::cloud::locus::call_allowed("", None).err().unwrap_or_default(), now) } }
        } else {
            // The space meeting: green while one runs ("Join"), otherwise "Meet" starts it.
            let in_call = self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none());
            let (_, tip) = meet_pill(space.meeting);
            let resp = button(self, ui, &mut x, "video-regular", "meet", !in_call && !closed, false, space.meeting.then_some(t.green));
            if resp.on_hover_text(if in_call { tr("A call is already in progress.") } else { tip }).clicked() { self.join_space_meeting(space, now); }
        }
        let tools_left = x + b_gap;
        // Left: icon, title, star.
        let mut lx = bar.left() + 16.0;
        self.icons.paint(ui, if space.direct { "chat-regular" } else { "people-regular" }, Rect::from_min_size(pos2(lx, cy - 10.0), Vec2::splat(20.0)), t.text2);
        lx += 20.0 + 9.0;
        let title_font = egui::FontId::new(16.0, egui::FontFamily::Name("semibold".into()));
        let room = (tools_left - 16.0 - lx).max(0.0);
        let shown = super::chrome::fit_text(&p, lx, cy, &space.title, title_font, t.text1, (room * 0.45).max(80.0).min(room));
        let star = Rect::from_center_size(pos2(shown.right() + 4.0 + 12.0, cy), Vec2::splat(24.0));
        let sresp = ui.interact(star, ui.id().with("fav-star"), Sense::click());
        self.icons.paint(ui, if space.favorite { "favorite-filled" } else { "favorite-regular" }, Rect::from_center_size(star.center(), Vec2::splat(17.0)), if space.favorite { t.star } else { t.text2 });
        if sresp.on_hover_text(crate::shortcuts::native_hint(&format!("{} (Ctrl+Shift+F)", tr("Favorite")))).clicked() { self.act(Act::SpaceFavorite(space.id.clone(), !space.favorite), ui.ctx()) }
        // The tabs, those that fit before the tools.
        let dx = star.right() + 8.0;
        p.vline(dx + 0.5, (cy - 12.0)..=(cy + 12.0), Stroke::new(1.0_f32, t.sep));
        let mut tx = dx + 1.0 + 8.0;
        let second = if space.direct { (ConvTab::Profile, tr("Profile").to_string()) } else if space.participants.is_empty() { (ConvTab::People, tr("People").to_string()) } else { (ConvTab::People, format!("{} ({})", tr("People"), space.participants.len())) };
        let tab_font = egui::FontId::new(16.0, egui::FontFamily::Name("semibold".into()));
        for (ct, name) in [(ConvTab::Messages, tr("Messages").to_string()), second, (ConvTab::Content, tr("Content").to_string()), (ConvTab::Meetings, "Meetings".to_string()), (ConvTab::Apps, tr("Apps").to_string())] {
            if space.closed && ct == ConvTab::Profile { continue; }
            let key = match ct { ConvTab::Profile | ConvTab::People => "people", ConvTab::Content => "content", ConvTab::Meetings => "meetings", ConvTab::Apps => "apps", ConvTab::Messages => "" };
            let on = self.conv_tab == ct;
            if !key.is_empty() && !on && !self.ui_shown(&super::customize::SPACE_TABS, key) { continue; }
            let g = p.layout_no_wrap(name.clone(), tab_font.clone(), t.text1);
            let r = Rect::from_min_size(pos2(tx, cy - 16.0), Vec2::new(g.size().x + 24.0, 32.0));
            if r.right() > tools_left - 8.0 { continue }
            let resp = ui.interact(r, ui.id().with(("nc-tab", key)), Sense::click());
            if on { p.rect_filled(r, 8.0, t.selected); } else if resp.hovered() { p.rect_filled(r, 8.0, t.hover); }
            p.galley(pos2(r.left() + 12.0, cy - g.size().y / 2.0), g, if on || resp.hovered() { t.text1 } else { t.text2 });
            if resp.clicked() { self.conv_tab = ct; }
            tx = r.right() + 8.0;
        }
        let gear_items = self.gear_entries(space);
        if let Some(a) = super::menu::webex_menu(ui.ctx(), &mut self.icons, t, "gear", gear_rect, super::menu::Side::Below, super::menu::Align::Right, true, &gear_items) { self.space_action(ui.ctx(), &a, space, now); }
        pin_rect
    }

    /// The layout's view in the `conversation` slot `header`, if any: it draws the header instead of the built-in one.
    fn header_view(&self) -> Option<String> { self.layout.slot_view(crate::ui::layout::Component::Conversation, "header").map(str::to_string) }

    /// The chat header drawn by the layout's view in the `conversation` slot `header`, in `bar`: the view gets the selected
    /// space as `chat` and acts through the action bus. The space settings menu and the pinned messages open where its
    /// buttons were clicked. Returns the pinned-messages popover's anchor.
    fn view_header(&mut self, ui: &mut egui::Ui, t: &Th, view: &str, space: &Space, person: Option<&Person>, bar: Rect, now: f64) -> Rect {
        use crate::ui::view::bind::V;
        use std::borrow::Cow;
        let line = person.map(|p| self.person_line(p, super::chrome::now_ms()));
        let (sub, sub_col) = header_subline(t, line, space, &self.teams, t.text2);
        let in_call = self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none());
        let given = crate::ui::view::Given { key: "chat-header", avatar: None, vals: vec![
            V::Str(Cow::Borrowed(&space.id)), V::Str(Cow::Borrowed(&space.title)), V::Bool(space.direct), V::Str(Cow::Owned(sub)), V::Color(sub_col),
            V::Bool(space.favorite), V::Bool(space.closed), V::Bool(space.meeting), V::Bool(in_call),
            V::Str(Cow::Borrowed(crate::app::bus::conv_tab_id(self.conv_tab))), V::Num(space.participants.len() as f64), V::Bool(self.calls_offered(space))] };
        self.draw_view(ui, t, view, bar, Some(&given));
        let at = |k: &str| ui.ctx().data(|d| d.get_temp::<Rect>(egui::Id::new(k))).unwrap_or(Rect::from_min_size(pos2(bar.right() - 40.0, bar.top() + 8.0), Vec2::splat(32.0)));
        let gear_items = self.gear_entries(space);
        if let Some(a) = super::menu::webex_menu(ui.ctx(), &mut self.icons, t, "gear", at(crate::app::bus::GEAR_ANCHOR), super::menu::Side::Below, super::menu::Align::Right, true, &gear_items) { self.space_action(ui.ctx(), &a, space, now); }
        at(crate::app::bus::PINS_ANCHOR)
    }
}

pub(crate) fn meet_pill(meeting: bool) -> (&'static str, &'static str) {
    if meeting { (tr("Join"), tr("Meeting in progress")) } else { (tr("Meet"), tr("Start a meeting in the space")) }
}

impl App {
    /// "Meet" / "Join": joins (or starts) the group space's meeting; the call window shows it under the space's name.
    pub(crate) fn join_space_meeting(&mut self, space: &Space, now: f64) {
        if space.direct { return; }
        if !self.calls_offered(space) { self.toast(tr("Calling isn't available in this space."), now); return; }
        if self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none()) { self.toast(tr("A call is already in progress."), now); return; }
        if self.client.is_none() { self.toast(tr("Not connected"), now); return; }
        let choice = self.call_choice(); // joined muted / deafened when so
        self.prime_video(false); // the space meeting starts with the camera off; the video button turns it on
        let Some(c) = &self.client else { return };
        c.req(Req::Call(crate::cloud::locus::CallReq::JoinSpace(space.id.clone(), choice)));
        self.call.begin(Some(space.id.clone()));
        self.call.cur = Some(super::call::Shown { state: crate::cloud::locus::CallState::Connecting, name: space.title.clone(), email: String::new(), since: now, confirmed: false, ended_at: None });
    }

    /// Whether calls / meetings are offered in `space` (`cloud::locus::can_call`, the reason logged once). Every call
    /// and meeting button asks this; where it is false they are hidden.
    pub(crate) fn calls_offered(&self, space: &Space) -> bool {
        use crate::cloud::locus::can_call;
        can_call::can_call_logged(space, &self.me, can_call::Entitlements::current())
    }

    /// Whether a person's card offers calling them: never myself, not without the entitlement or after a refusal.
    pub(crate) fn person_callable(&self, p: &Person) -> bool {
        use crate::cloud::locus::can_call;
        can_call::can_call_person(p, &self.me, can_call::Entitlements::current())
    }

    /// A group space's own custom cover (the data side's `space_cover`); None = flat header. Never the user's own cover.
    pub(crate) fn space_cover_tex(&mut self, ctx: &egui::Context, id: &str) -> Option<(egui::TextureId, [usize; 2])> {
        // Same lookup as photos.rs `App::space_cover` (Resp::SpaceCovers files images as "spacecover:<id>").
        self.photos.image(ctx, &format!("spacecover:{id}"))
    }
}

/// The line under the header title: a direct chat's presence line (grey), or for a space of a team the team's name in the
/// team's text colour (26 pt below the title, the same place as the direct chat's line). Otherwise nothing.
pub(crate) fn header_subline(t: &Th, person_line: Option<String>, space: &Space, teams: &[Team], grey: Color32) -> (String, Color32) {
    if let Some(l) = person_line { return (l, grey) }
    match teams.iter().find(|x| !space.team.is_empty() && x.id == space.team).filter(|x| !x.name.trim().is_empty()) {
        Some(tm) => (tm.name.clone(), team_tones(t, tm.color, &tm.id).1),
        None => (String::new(), grey),
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;

    /// A group space offers "Meet"; with a meeting in progress it is "Join" with the official
    /// "Meeting in progress" tooltip. Both are enabled now (the pill was a disabled placeholder).
    #[test]
    fn the_meet_pill_turns_into_join_while_a_meeting_runs() {
        assert_eq!(meet_pill(false).0, tr("Meet"));
        assert_eq!(meet_pill(true), (tr("Join"), tr("Meeting in progress")));
        assert_ne!(meet_pill(false).0, meet_pill(true).0);
    }

    #[test]
    fn team_spaces_show_the_team_name_in_the_team_colour() {
        let grey = Color32::GRAY;
        let t = crate::dark();
        let teams = vec![Team { id: "t".into(), name: "Product Team".into(), color: Some((0x12, 0x34, 0x56)) }];
        let general = Space { id: "t".into(), team: "t".into(), title: "General".into(), ..Default::default() };
        assert_eq!(header_subline(&t, None, &general, &teams, grey), ("Product Team".to_string(), team_tones(&t, Some((0x12, 0x34, 0x56)), "t").1));
        let other = Space { id: "s".into(), team: "t".into(), ..Default::default() };
        assert_eq!(header_subline(&t, None, &other, &teams, grey).0, "Product Team");
        // No team, or a team whose name isn't known: no line.
        assert_eq!(header_subline(&t, None, &Space::default(), &teams, grey), (String::new(), grey));
        let unnamed = vec![Team { id: "t".into(), name: String::new(), color: None }];
        assert_eq!(header_subline(&t, None, &general, &unnamed, grey).0, "");
        // A direct chat keeps its grey presence line.
        assert_eq!(header_subline(&t, Some("Available".into()), &Space { direct: true, ..Default::default() }, &teams, grey), ("Available".to_string(), grey));
    }
}
