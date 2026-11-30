//! Night Chat's own views (docs/data-api.md §9.3), native for now and placed by the layout: the self panel under the space
//! list (`space_list` variant `footer: self_panel`), the Contacts view with Online / All / Pending (`contacts_view`) and the
//! "Active now" column (`active_now`). Colours come from the theme (Night Chat's palette), sizes from §9.4.
//!
//! Their data goes through `Seen`, a small read model with the data model's names (presence state, `online`, `in_call`,
//! the status line, activity items), so the views can move onto declarative bindings (data-api D2) without new data work.
use crate::*;
use crate::ui::chrome::fit_text;

/// Presence as the data model names it (`Presence.state`, data-api §2.2).
pub(crate) fn presence_state(status: &str) -> &'static str {
    match status {
        "active" => "active", "inactive" => "inactive", "away" => "away", "DoNotDisturb" => "dnd", "busy" => "busy",
        "OutOfOffice" => "ooo", "meeting" => "meeting", "call" => "call", "presenting" => "presenting", "quiet" => "quiet",
        "calendar" => "calendar", _ => "unknown",
    }
}
/// `Presence.online` (data-api §2.2).
pub(crate) fn online(status: &str) -> bool { matches!(presence_state(status), "active" | "busy" | "call" | "meeting" | "presenting" | "calendar") }
/// `Presence.in_call` (data-api §2.2).
pub(crate) fn in_call(status: &str) -> bool { matches!(presence_state(status), "call" | "meeting" | "presenting") }

/// The Contacts view's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum PeopleTab { #[default] Online, All, Pending }

/// An "Active now" item (data-api §9.6 `ActivityItem`): a busy person, or a meeting running in one of my spaces.
pub(crate) enum Activity { Person(Person, &'static str), SpaceMeeting(Space) }

const ROW: f32 = 62.0;

impl App {
    /// The people a Contacts tab lists, by name; `q` filters by name or e-mail.
    pub(crate) fn contacts_for(&self, tab: PeopleTab, q: &str) -> Vec<Person> {
        let q = q.trim().to_lowercase();
        let pending: Vec<Person> = self.spaces.iter().filter(|s| s.direct && s.unread).filter_map(|s| self.direct_person(s)).collect();
        let mut v: Vec<Person> = match tab {
            PeopleTab::Online => self.people.iter().filter(|p| online(&p.status)).cloned().collect(),
            PeopleTab::All => self.people.clone(),
            // Webex has no friend requests: unread 1:1 conversations stand in (data-api §9.7).
            PeopleTab::Pending => pending,
        };
        v.retain(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.email.to_lowercase().contains(&q));
        v.sort_by_key(|p| p.name.to_lowercase());
        v
    }

    /// "Active now": people in a call, meeting or presenting, then the meetings running in my spaces.
    pub(crate) fn activity(&self) -> Vec<Activity> {
        let mut v: Vec<Activity> = self.people.iter().filter(|p| in_call(&p.status)).map(|p| {
            let label = match presence_state(&p.status) { "call" => "In a call", "presenting" => "Presenting", _ => "In a meeting" };
            Activity::Person(p.clone(), label)
        }).collect();
        v.extend(self.spaces.iter().filter(|s| s.meeting).cloned().map(Activity::SpaceMeeting));
        v
    }

    /// The self panel (`r`: 56 pt inside a 1 pt border, corner 8): the account block (my avatar, name and status line; opens
    /// the status menu) and three 32 pt buttons 8 apart with 20 pt icons: the microphone (mutes the running call), the
    /// headset (audio settings) and Settings. Inner padding 8.
    pub(crate) fn self_panel(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect) {
        use super::night_chat::{size, BORDER_MUTED, PANEL_FILL};
        ui.painter().rect(r, 8.0, PANEL_FILL, Stroke::new(1.0_f32, BORDER_MUTED), egui::StrokeKind::Inside);
        let ctx = ui.ctx().clone();
        let me = self.me.clone();
        let inner = r.shrink(1.0 + 8.0);
        let cy = r.center().y;
        let (b, gap) = (size::BUTTON, size::BUTTON_GAP);
        let gear = Rect::from_min_size(pos2(inner.right() - b, cy - b / 2.0), Vec2::splat(b));
        let headset = gear.translate(Vec2::new(-(b + gap), 0.0));
        let mic = headset.translate(Vec2::new(-(b + gap), 0.0));
        // The account block: 4 pt around the avatar, its hover fill corner 4.
        let block = Rect::from_min_max(pos2(inner.left(), cy - 21.0), pos2(mic.left() - gap, cy + 21.0));
        let br = ui.interact(block, ui.id().with("nc-self-block"), Sense::click());
        if br.hovered() { ui.painter().rect_filled(block, 4.0, super::night_chat::button_hover()); }
        let av = Rect::from_min_size(pos2(block.left() + 4.0, cy - 16.0), Vec2::splat(32.0));
        let photo = self.photo_for(&ctx, &me.id, &me.email);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(av));
        avatar_photo(&mut c, &mut self.icons, t, &me.name, 32.0, false, None, Some(me.status.as_str()), photo);
        if br.on_hover_text(tr("Set a status")).clicked() { super::menu::menu_open(&ctx, "status"); }
        let line = self.presence_line(&me, super::chrome::now_ms());
        let tx = av.right() + 8.0;
        let max_w = block.right() - 4.0 - tx;
        fit_text(ui.painter(), tx, cy - 8.0, &me.name, egui::FontId::new(16.0, egui::FontFamily::Name("semibold".into())), t.text1, max_w);
        fit_text(ui.painter(), tx, cy + 10.0, &line, F::Caption.semibold(), t.text2, max_w);
        let in_a_call = self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none());
        for (b, icon, tip, id) in [(mic, if self.call.muted { "microphone-muted-regular" } else { "microphone-regular" }, tr("Mute"), "nc-mic"),
                                   (headset, "headset-regular", tr("Audio"), "nc-headset"), (gear, "settings-regular", tr("Settings"), "nc-gear")] {
            let enabled = id != "nc-mic" || in_a_call;
            let resp = ui.interact(b, ui.id().with(id), if enabled { Sense::click() } else { Sense::hover() });
            let hover = ctx.animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.2);
            if hover > 0.0 { ui.painter().rect_filled(b, 8.0, super::night_chat::button_hover().gamma_multiply(hover)); }
            self.icons.paint(ui, icon, Rect::from_center_size(b.center(), Vec2::splat(size::BUTTON_ICON)), if enabled { t.text1 } else { t.text2 });
            if resp.on_hover_text(tip).clicked() && enabled {
                match id {
                    "nc-mic" => self.act(Act::CallMute, &ctx),
                    "nc-headset" => { self.act(Act::Prefs, &ctx); ctx.data_mut(|d| d.insert_temp(egui::Id::new("settings-goto"), super::settings::nav::Page::Audio)); }
                    _ => self.act(Act::Prefs, &ctx),
                }
            }
        }
    }

    /// A list row in Night Chat (`row` in ui/chrome/mod.rs hands over after placing it): 42 pt, corner 8, the 32 pt avatar 8
    /// in, the name (16 semibold) 12 after it with the subtitle (12) below; the row menu's "···" on hover; an unread row has the
    /// 4 x 8 pill at the list's left edge and its name in the primary text.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn night_row(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, resp: &egui::Response, title: &str, sub: &str, sub_color: Color32, selected: bool, unread: bool, space: bool, av_bg: Option<Color32>, status: Option<&str>, photo: Option<egui::TextureId>) -> egui::Response {
        let g = crate::ui::theme::density::NIGHT_CHAT;
        let hovered = ui.rect_contains_pointer(r);
        if selected || resp.is_pointer_button_down_on() { ui.painter().rect_filled(r, 8.0, t.selected); } else if hovered { ui.painter().rect_filled(r, 8.0, t.hover); }
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(pos2(r.left() + g.avatar_left + g.avatar / 2.0, r.center().y), Vec2::splat(g.avatar))));
        avatar_photo(&mut c, &mut self.icons, t, title, g.avatar, space, av_bg, status, photo);
        let tx = r.left() + g.text_x;
        let draft_at = self.row_draft.then(|| pos2(r.right() - if hovered || selected { 40.0 } else { 8.0 } - 7.0, r.center().y));
        let max_w = draft_at.map_or(r.right() - if hovered || selected { 40.0 } else { 8.0 }, |c| c.x - 13.0) - tx;
        let title_col = if selected || unread || hovered { t.text1 } else { t.text2 };
        let font = egui::FontId::new(g.title_pt, egui::FontFamily::Name("semibold".into()));
        if sub.is_empty() { fit_text(ui.painter(), tx, r.center().y, title, font, title_col, max_w); }
        else {
            fit_text(ui.painter(), tx, r.center().y - 7.0, title, font, title_col, max_w);
            fit_text(ui.painter(), tx, r.center().y + 9.0, &sub.replace('\n', " "), F::Caption.font(), sub_color, max_w);
        }
        if let Some(c) = draft_at { self.icons.paint(ui, "draft-indicator-bold", Rect::from_center_size(c, Vec2::splat(14.0)), t.text2); }
        if unread {
            let pill = Rect::from_min_size(pos2(r.left() - 9.0, r.center().y - 4.0), Vec2::new(4.0, 8.0));
            ui.painter().rect_filled(pill, egui::CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, t.text1);
        }
        if (hovered || selected) && !self.row_salt.is_empty() {
            let dots = Rect::from_center_size(pos2(r.right() - 8.0 - 12.0, r.center().y), Vec2::splat(24.0));
            let d = ui.interact(dots, ui.id().with(("row-dots", &self.row_salt)), Sense::click());
            if d.hovered() { ui.painter().rect_filled(dots, 4.0, t.hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            self.icons.paint(ui, "more-regular", Rect::from_center_size(dots.center(), Vec2::splat(16.0)), if d.hovered() { t.text1 } else { t.text2 });
            if d.clicked() {
                let ctx = ui.ctx().clone();
                let same = ctx.data(|dd| dd.get_temp::<(String, Rect)>(egui::Id::new("row-menu-target"))).is_some_and(|(s, _)| s == self.row_salt) && super::menu::menu_is_open(&ctx, "row");
                if same { super::menu::menu_close(&ctx, "row"); } else {
                    ctx.data_mut(|dd| dd.insert_temp(egui::Id::new("row-menu-target"), (self.row_salt.clone(), dots)));
                    super::menu::menu_open(&ctx, "row");
                }
            }
        }
        resp.clone()
    }

    /// The Contacts view: title, the Online / All / Pending tabs, "New message", search, and the people rows.
    pub(crate) fn contacts_view(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect) {
        let ctx = ui.ctx().clone();
        let tab_id = egui::Id::new("nc-contacts-tab");
        let q_id = egui::Id::new("nc-contacts-q");
        let mut tab: PeopleTab = ctx.data(|d| d.get_temp(tab_id)).unwrap_or_default();
        let mut q: String = ctx.data(|d| d.get_temp(q_id)).unwrap_or_default();
        // Header: 48 pt.
        let head = Rect::from_min_size(r.min, Vec2::new(r.width(), 48.0));
        let mut x = head.left() + 20.0;
        self.icons.paint(ui, "people-regular", Rect::from_center_size(pos2(x + 10.0, head.center().y), Vec2::splat(20.0)), t.text2);
        x += 30.0;
        let g = ui.painter().text(pos2(x, head.center().y), egui::Align2::LEFT_CENTER, tr("Contacts"), F::Subtitle.semibold(), t.text1);
        x = g.right() + 16.0;
        ui.painter().vline(x, (head.center().y - 12.0)..=(head.center().y + 12.0), Stroke::new(1.0_f32, t.sep));
        x += 16.0;
        let pending_n = self.spaces.iter().filter(|s| s.direct && s.unread).count();
        for (k, label) in [(PeopleTab::Online, tr("Online").to_string()), (PeopleTab::All, tr("All").to_string()),
                           (PeopleTab::Pending, if pending_n > 0 { format!("{} {}", tr("Pending"), pending_n) } else { tr("Pending").to_string() })] {
            let gal = ui.painter().layout_no_wrap(label.clone(), F::Title.semibold(), t.text1);
            let b = Rect::from_min_size(pos2(x, head.center().y - 16.0), Vec2::new(gal.size().x + 24.0, 32.0));
            let resp = ui.interact(b, ui.id().with(("nc-tab", label.as_str())), Sense::click());
            let on = tab == k;
            if on || resp.hovered() { ui.painter().rect_filled(b, 8.0, if on { t.selected } else { t.hover }); }
            ui.painter().galley(pos2(b.left() + 12.0, b.center().y - gal.size().y / 2.0), gal, if on || resp.hovered() { t.text1 } else { t.text2 });
            if resp.clicked() { tab = k; }
            x = b.right() + 8.0;
        }
        // "Add friend" maps to a new message (data-api §9.7).
        // A round accent button at the right end, so the row fits narrow windows.
        let _ = x;
        let b = Rect::from_center_size(pos2(head.right() - 20.0 - 14.0, head.center().y), Vec2::splat(28.0));
        let resp = ui.interact(b, ui.id().with("nc-new"), Sense::click());
        ui.painter().circle_filled(b.center(), 14.0, if resp.hovered() { t.link } else { t.accent });
        self.icons.paint(ui, "plus-regular", Rect::from_center_size(b.center(), Vec2::splat(16.0)), Color32::WHITE);
        if resp.on_hover_text(tr("New message")).clicked() { self.act(Act::CreateSpace, &ctx); }
        ui.painter().hline(r.x_range(), head.bottom(), Stroke::new(1.0_f32, t.sep));
        // Search: 36 pt, radius 8.
        let sr = Rect::from_min_size(pos2(r.left() + 20.0, head.bottom() + 16.0), Vec2::new(r.width() - 40.0, 36.0));
        ui.painter().rect_filled(sr, 8.0, t.search);
        self.icons.paint(ui, "search-regular", Rect::from_center_size(pos2(sr.right() - 20.0, sr.center().y), Vec2::splat(16.0)), t.text2);
        let mut sc = ui.new_child(egui::UiBuilder::new().max_rect(sr.shrink2(Vec2::new(12.0, 8.0))));
        sc.add(egui::TextEdit::singleline(&mut q).frame(false).hint_text(tr("Search")).desired_width(sr.width() - 56.0).font(F::Body.font()));
        // Section header and rows.
        let people = self.contacts_for(tab, &q);
        let title = match tab { PeopleTab::Online => tr("Online"), PeopleTab::All => tr("All contacts"), PeopleTab::Pending => tr("Pending") };
        let hy = sr.bottom() + 24.0;
        ui.painter().text(pos2(r.left() + 30.0, hy), egui::Align2::LEFT_CENTER, format!("{} — {}", title.to_uppercase(), people.len()), F::Caption.semibold(), t.text2);
        let list = Rect::from_min_max(pos2(r.left() + 20.0, hy + 14.0), pos2(r.right() - 20.0, r.bottom()));
        let mut lc = ui.new_child(egui::UiBuilder::new().max_rect(list));
        if people.is_empty() {
            lc.painter().text(list.center_top() + Vec2::new(0.0, 60.0), egui::Align2::CENTER_CENTER, tr("Nobody here yet"), F::Body.font(), t.text2);
        }
        super::night_chat::thin_scroll(&mut lc);
        egui::ScrollArea::vertical().id_salt("nc-contacts-list").auto_shrink([false, false]).show_rows(&mut lc, ROW, people.len(), |ui, range| {
            for p in &people[range] { self.friend_row(ui, t, p); }
        });
        ctx.data_mut(|d| { d.insert_temp(tab_id, tab); d.insert_temp(q_id, q); });
    }

    /// One people row (61 pt): avatar with presence, name, status line; message and more buttons.
    fn friend_row(&mut self, ui: &mut egui::Ui, t: &Th, p: &Person) {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
        if resp.hovered() { ui.painter().rect_filled(r.shrink2(Vec2::new(0.0, 2.0)), 8.0, t.hover); }
        ui.painter().hline(r.x_range().shrink(10.0), r.top(), Stroke::new(1.0_f32, t.sep));
        let av = Rect::from_center_size(pos2(r.left() + 10.0 + 16.0, r.center().y), Vec2::splat(32.0));
        let photo = self.photo_for(ui.ctx(), &p.id, &p.email);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(av));
        avatar_photo(&mut c, &mut self.icons, t, &p.name, 32.0, false, None, Some(p.status.as_str()), photo);
        let tx = av.right() + 12.0;
        let max_w = r.right() - 2.0 * 44.0 - 12.0 - tx;
        fit_text(ui.painter(), tx, r.center().y - 9.0, &p.name, F::Body.semibold(), t.text1, max_w);
        let line = self.presence_line(p, super::chrome::now_ms());
        fit_text(ui.painter(), tx, r.center().y + 10.0, &line, F::Secondary.font(), t.text2, max_w);
        let ctx = ui.ctx().clone();
        let mut acted = false;
        for (k, icon, tip) in [(0, "chat-regular", tr("Message")), (1, "more-regular", tr("More"))] {
            let b = Rect::from_center_size(pos2(r.right() - 10.0 - 18.0 - (1 - k) as f32 * 44.0, r.center().y), Vec2::splat(36.0));
            let br = ui.interact(b, ui.id().with(("nc-row-btn", &p.email, k)), Sense::click());
            ui.painter().circle_filled(b.center(), 18.0, if br.hovered() { t.selected } else { t.search });
            self.icons.paint(ui, icon, Rect::from_center_size(b.center(), Vec2::splat(18.0)), if br.hovered() { t.text1 } else { t.text2 });
            if br.on_hover_text(tip).clicked() {
                acted = true;
                if k == 0 { if !self.nav_open_chat(p) { Self::contact_card_open(&ctx, p) } } else { Self::contact_card_open(&ctx, p) }
            }
        }
        if resp.clicked() && !acted { Self::contact_card_open(&ctx, p); }
    }

    /// The "Active now" column (264 pt, its left border drawn by the caller): the title (20 semibold, 8 above and 9 below it,
    /// 6 + 16 from the column's top and sides), then one card per item: corner 16, 12 apart, a 1 pt border, padded 16 / 15 /
    /// 14, a 36 pt header with the 32 pt avatar, 12 to the name (16 semibold) and the detail line (14), and Join for a meeting.
    pub(crate) fn active_now(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, now: f64) {
        const CARD: f32 = 16.0 + 36.0 + 16.0;
        let side = 16.0;
        let title_top = r.top() + 6.0 + 8.0;
        ui.painter().text(pos2(r.left() + side, title_top + 12.0), egui::Align2::LEFT_CENTER, tr("Active now"), F::Banner.semibold(), t.text1);
        let items = self.activity();
        let mut y = title_top + 24.0 + 9.0;
        let w = r.width() - 2.0 * side;
        let name_font = egui::FontId::new(16.0, egui::FontFamily::Name("semibold".into()));
        if items.is_empty() {
            let job = egui::text::LayoutJob::simple(tr("When someone is in a call or meeting, it shows here.").to_string(), egui::FontId::proportional(14.0), t.text2, w - 32.0);
            let g = ui.fonts(|f| f.layout_job(job));
            let card = Rect::from_min_size(pos2(r.left() + side, y), Vec2::new(w, 16.0 + 22.0 + 4.0 + g.size().y + 16.0));
            ui.painter().rect_filled(card, 8.0, super::night_chat::PANEL_FILL);
            ui.painter().text(pos2(card.center().x, card.top() + 16.0 + 11.0), egui::Align2::CENTER_CENTER, tr("It's quiet for now..."), name_font, t.text1);
            ui.painter().galley(pos2(card.center().x - g.size().x / 2.0, card.top() + 16.0 + 22.0 + 4.0), g, t.text2);
            return;
        }
        for it in items {
            if y + CARD > r.bottom() { break }
            let card = Rect::from_min_size(pos2(r.left() + side, y), Vec2::new(w, CARD));
            let cr = ui.interact(card, ui.id().with(("nc-act-card", y as i32)), Sense::click());
            let fill = if cr.hovered() { rgb(0x28282D) } else { rgb(0x242429) };
            ui.painter().rect(card, 16.0, fill, Stroke::new(1.0_f32, t.sep), egui::StrokeKind::Inside);
            let head = Rect::from_min_max(pos2(card.left() + 15.0, card.top() + 16.0), pos2(card.right() - 14.0, card.top() + 16.0 + 36.0));
            let av = Rect::from_min_size(pos2(head.left(), head.center().y - 16.0), Vec2::splat(32.0));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(av));
            let (name, line) = match &it {
                Activity::Person(p, label) => {
                    let photo = self.photo_for(ui.ctx(), &p.id, &p.email);
                    avatar_photo(&mut c, &mut self.icons, t, &p.name, 32.0, false, None, Some(p.status.as_str()), photo);
                    (p.name.clone(), tr(label).to_string())
                }
                Activity::SpaceMeeting(s) => {
                    avatar_photo(&mut c, &mut self.icons, t, &s.title, 32.0, true, None, None, None);
                    (s.title.clone(), tr("Meeting in progress").to_string())
                }
            };
            let tx = av.right() + 12.0;
            let join_w = if matches!(it, Activity::SpaceMeeting(_)) { 56.0 + 12.0 } else { 0.0 };
            let max_w = head.right() - join_w - tx;
            fit_text(ui.painter(), tx, head.center().y - 9.0, &name, name_font.clone(), t.text1, max_w);
            fit_text(ui.painter(), tx, head.center().y + 10.0, &line, egui::FontId::proportional(14.0), t.text2, max_w);
            match &it {
                Activity::SpaceMeeting(s) => {
                    let b = Rect::from_min_size(pos2(head.right() - 56.0, head.center().y - 16.0), Vec2::new(56.0, 32.0));
                    let br = ui.interact(b, ui.id().with(("nc-join", &s.id)), Sense::click());
                    ui.painter().rect_filled(b, 8.0, if br.hovered() { t.c(C::CallButtonHover) } else { t.c(C::CallButton) });
                    ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, tr("Join"), F::Secondary.semibold(), Color32::WHITE);
                    if br.clicked() { let s = s.clone(); self.join_space_meeting(&s, now); }
                }
                Activity::Person(p, _) => { if cr.clicked() { Self::contact_card_open(ui.ctx(), p); } }
            }
            y += CARD + 12.0;
        }
    }
}

const fn rgb(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_follows_the_data_model() {
        assert_eq!(presence_state("DoNotDisturb"), "dnd");
        assert_eq!(presence_state("whatever"), "unknown");
        assert!(online("active") && online("meeting") && !online("inactive") && !online("DoNotDisturb"));
        assert!(in_call("presenting") && in_call("call") && !in_call("active"));
    }
}
