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

const ROW: f32 = 61.0;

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

    /// The self panel (58 pt): my avatar (opens the status menu), name and status, the microphone (mutes the running
    /// call) and Settings.
    pub(crate) fn self_panel(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect) {
        ui.painter().rect_filled(r, 8.0, t.search);
        let ctx = ui.ctx().clone();
        let me = self.me.clone();
        let av = Rect::from_center_size(pos2(r.left() + 8.0 + 16.0, r.center().y), Vec2::splat(32.0));
        let photo = self.photo_for(&ctx, &me.id, &me.email);
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(av));
        avatar_photo(&mut c, &mut self.icons, t, &me.name, 32.0, false, None, Some(me.status.as_str()), photo);
        let ar = ui.interact(av, ui.id().with("nc-self-avatar"), Sense::click());
        if ar.on_hover_text(tr("Set a status")).clicked() { super::menu::menu_open(&ctx, "status"); }
        let line = self.presence_line(&me, super::chrome::now_ms());
        let tx = av.right() + 8.0;
        let max_w = r.right() - 2.0 * 36.0 - 8.0 - tx;
        fit_text(ui.painter(), tx, r.center().y - 8.0, &me.name, F::Body.semibold(), t.text1, max_w);
        fit_text(ui.painter(), tx, r.center().y + 9.0, &line, F::Caption.font(), t.text2, max_w);
        // Right: microphone (only with a call), Settings.
        let in_a_call = self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none());
        let mic = Rect::from_center_size(pos2(r.right() - 8.0 - 16.0 - 36.0, r.center().y), Vec2::splat(32.0));
        let gear = Rect::from_center_size(pos2(r.right() - 8.0 - 16.0, r.center().y), Vec2::splat(32.0));
        for (b, icon, tip, id) in [(mic, if self.call.muted { "microphone-muted-regular" } else { "microphone-regular" }, tr("Mute"), "nc-mic"),
                                   (gear, "settings-regular", tr("Settings"), "nc-gear")] {
            let enabled = id != "nc-mic" || in_a_call;
            let resp = ui.interact(b, ui.id().with(id), if enabled { Sense::click() } else { Sense::hover() });
            if resp.hovered() && enabled { ui.painter().rect_filled(b, 6.0, t.hover); }
            self.icons.paint(ui, icon, Rect::from_center_size(b.center(), Vec2::splat(18.0)), if enabled { t.text1 } else { t.text2 });
            if resp.on_hover_text(tip).clicked() && enabled {
                if id == "nc-mic" { self.act(Act::CallMute, &ctx) } else { self.act(Act::Prefs, &ctx) }
            }
        }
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
            let gal = ui.painter().layout_no_wrap(label.clone(), F::Body.semibold(), t.text1);
            let b = Rect::from_min_size(pos2(x, head.center().y - 14.0), Vec2::new(gal.size().x + 20.0, 28.0));
            let resp = ui.interact(b, ui.id().with(("nc-tab", label.as_str())), Sense::click());
            let on = tab == k;
            if on || resp.hovered() { ui.painter().rect_filled(b, 6.0, if on { t.selected } else { t.hover }); }
            ui.painter().galley(pos2(b.left() + 10.0, b.center().y - gal.size().y / 2.0), gal, if on { t.text1 } else { t.text2 });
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

    /// The "Active now" column: busy people and running space meetings as cards; Join for a meeting.
    pub(crate) fn active_now(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, now: f64) {
        ui.painter().text(pos2(r.left() + 16.0, r.top() + 28.0), egui::Align2::LEFT_CENTER, tr("Active now"), F::Heading.semibold(), t.text1);
        let items = self.activity();
        let mut y = r.top() + 56.0;
        if items.is_empty() {
            let c = pos2(r.center().x, y + 40.0);
            ui.painter().text(c, egui::Align2::CENTER_CENTER, tr("It's quiet for now..."), F::Body.semibold(), t.text1);
            ui.painter().text(c + Vec2::new(0.0, 22.0), egui::Align2::CENTER_CENTER, tr("When someone is in a call or meeting, it shows here."), F::Secondary.font(), t.text2);
            return;
        }
        for it in items {
            if y + 64.0 > r.bottom() { break }
            let card = Rect::from_min_size(pos2(r.left() + 16.0, y), Vec2::new(r.width() - 32.0, 64.0));
            ui.painter().rect_filled(card, 8.0, t.search);
            let av = Rect::from_center_size(pos2(card.left() + 16.0 + 16.0, card.center().y), Vec2::splat(32.0));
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
            let join_w = if matches!(it, Activity::SpaceMeeting(_)) { 64.0 } else { 0.0 };
            fit_text(ui.painter(), tx, card.center().y - 9.0, &name, F::Body.semibold(), t.text1, card.right() - 12.0 - join_w - tx);
            fit_text(ui.painter(), tx, card.center().y + 10.0, &line, F::Secondary.font(), t.text2, card.right() - 12.0 - join_w - tx);
            match &it {
                Activity::SpaceMeeting(s) => {
                    let b = Rect::from_center_size(pos2(card.right() - 12.0 - 28.0, card.center().y), Vec2::new(56.0, 28.0));
                    let br = ui.interact(b, ui.id().with(("nc-join", &s.id)), Sense::click());
                    ui.painter().rect_filled(b, 6.0, if br.hovered() { t.c(C::CallButtonHover) } else { t.c(C::CallButton) });
                    ui.painter().text(b.center(), egui::Align2::CENTER_CENTER, tr("Join"), F::Secondary.semibold(), Color32::WHITE);
                    if br.clicked() { let s = s.clone(); self.join_space_meeting(&s, now); }
                }
                Activity::Person(p, _) => {
                    let cr = ui.interact(card, ui.id().with(("nc-act", &p.email)), Sense::click());
                    if cr.clicked() { Self::contact_card_open(ui.ctx(), p); }
                }
            }
            y += 72.0;
        }
    }
}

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
