//! The member list beside a group space (`conversation` variant `member_list: side`, WebCord and Discord): Discord's member
//! list, opened and closed with `panel.toggle` `members` (the header's people button), kept open across spaces and restarts.
//! A flat panel at the right, the channel list's surface, from under the header to the bottom; the conversation narrows to
//! its left.
//!
//! At the top a row with the search field (only when the space has more than [`SEARCH_FROM`] members) and a small "Add
//! people" button. Below, the members in Discord's role groups: the moderators (when the space has any), then who is
//! online, then who is offline (dimmed, without a status dot), each under a "Name — count" header and sorted by name. A row
//! is a 32 pt picture with its presence shape, the name, a muted activity line when there is one (a status message, "In a
//! meeting", "In a call") and a small tag for bots and people of another organisation. A click opens the person's popout
//! to the left of the panel, a right click their menu. Only the rows in view are drawn; the full list is asked for once
//! (`space_people`).
use crate::*;
use crate::cloud::spaces_ext::MemberTag;
use crate::ui::theme::values::C;
use super::menu::{self, Align, Entry, Item, Side};

/// The panel's width (Discord's member list).
pub(crate) const W: f32 = 240.0;
/// The messages keep at least this much beside the panel; a narrower conversation does not show it.
const MIN_REST: f32 = 400.0;
/// The search field shows above more members than this.
pub(crate) const SEARCH_FROM: usize = 20;
/// A member's row, and the pitch between rows (Discord: 42 pt with 1 pt above and below).
const ROW_H: f32 = 42.0;
const ROW_PITCH: f32 = 44.0;
/// A group's header: 40 pt, its text at the bottom (24 pt above it in Discord); the first one sits closer to the top row.
const HEAD_H: f32 = 40.0;
const FIRST_HEAD_H: f32 = 28.0;
const TOP_H: f32 = 44.0;
const AVATAR: f32 = 32.0;
const MENU: &str = "member-list-ctx";

/// Discord's role groups of a member list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Group { Moderators, Online, Offline }

impl Group {
    fn label(self) -> &'static str { match self { Group::Moderators => tr("Moderators"), Group::Online => tr("Online"), Group::Offline => tr("Offline") } }
}

/// Whether a status counts as online: available, busy, away, do not disturb, quiet hours, in a meeting, a call or presenting.
/// Inactive, out of office and unknown are offline.
pub(crate) fn is_online(status: &str) -> bool {
    matches!(crate::extras::data::build::presence_state(status), "active" | "busy" | "away" | "dnd" | "quiet" | "meeting" | "call" | "presenting")
}

/// A group's header: "Online — 8".
pub(crate) fn header(g: Group, n: usize) -> String { format!("{} — {n}", g.label()) }

/// The muted line under a member's name: what they are doing ("In a meeting", "In a call", "Presenting"), else their status
/// message; None without either (Discord shows no line then).
pub(crate) fn activity(status: &str, text: &str) -> Option<String> {
    let q = |s: &str| crate::i18n::tr("QObject", s).into_owned();
    match crate::extras::data::build::presence_state(status) {
        "meeting" => Some(q("In a meeting")),
        "call" => Some(q("In a call")),
        "presenting" => Some(q("Presenting")),
        _ => { let t = text.trim(); (!t.is_empty()).then(|| t.to_string()) }
    }
}

/// The members of `list` (status already live) that match `q` (name or e-mail, any case), in Discord's groups: moderators
/// first, then online, then offline, each sorted by name; groups without anyone are left out.
pub(crate) fn group(list: Vec<Person>, q: &str, moderator: impl Fn(&Person) -> bool) -> Vec<(Group, Vec<Person>)> {
    let q = q.trim().to_lowercase();
    let mut out: Vec<(Group, Vec<Person>)> = vec![(Group::Moderators, vec![]), (Group::Online, vec![]), (Group::Offline, vec![])];
    for p in list {
        if !q.is_empty() && !p.name.to_lowercase().contains(&q) && !p.email.to_lowercase().contains(&q) { continue }
        let g = if moderator(&p) { 0 } else if is_online(&p.status) { 1 } else { 2 };
        out[g].1.push(p);
    }
    for (_, l) in &mut out { l.sort_by_cached_key(|p| (p.name.to_lowercase(), p.email.to_lowercase())); }
    out.retain(|(_, l)| !l.is_empty());
    out
}

/// One line of the list: a group's header, or member `i` of group `g`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Line { Head(usize), Member(usize, usize) }

/// The lines of `groups` with their top and height, from 0 down; the total height last.
pub(crate) fn lines(groups: &[(Group, Vec<Person>)]) -> (Vec<(f32, f32, Line)>, f32) {
    let mut v = Vec::with_capacity(groups.iter().map(|g| g.1.len() + 1).sum());
    let mut y = 0.0;
    for (gi, (_, l)) in groups.iter().enumerate() {
        let h = if gi == 0 { FIRST_HEAD_H } else { HEAD_H };
        v.push((y, h, Line::Head(gi)));
        y += h;
        for i in 0..l.len() { v.push((y, ROW_PITCH, Line::Member(gi, i))); y += ROW_PITCH; }
    }
    (v, y + 8.0)
}

/// The lines of `all` that touch the band `top..bottom`.
pub(crate) fn visible(all: &[(f32, f32, Line)], top: f32, bottom: f32) -> &[(f32, f32, Line)] {
    let a = all.partition_point(|(y, h, _)| y + h <= top);
    let b = all.partition_point(|(y, _, _)| *y < bottom);
    &all[a..b.max(a)]
}

fn key(space: &str) -> egui::Id { egui::Id::new(("member-list-q", space)) }

impl App {
    /// Where the member list goes in a conversation that fills `full`, below `top`: when the layout asks for it, the space is
    /// a group space, the list is open and the conversation is wide enough. None otherwise.
    pub(crate) fn member_list_rect(&self, space: &Space, full: Rect, top: f32) -> Option<Rect> {
        let side = self.layout.variant(crate::ui::layout::Component::Conversation, "member_list") == "side";
        if !side || space.direct || cloud::is_external(&space.id) || !self.member_list_open() || full.width() < W + MIN_REST { return None }
        Some(Rect::from_min_max(pos2(full.right() - W, top), full.max))
    }

    /// The status text a person set (their custom status or out-of-office note), empty without one.
    fn status_text(&self, p: &Person) -> String {
        [p.id.as_str(), p.email.as_str()].iter().find_map(|k| self.photos.presence_info.get(*k).or_else(|| self.photos.presence_info.get(&k.to_lowercase())))
            .map(|(_, t)| t.clone()).unwrap_or_default()
    }

    /// The space's members with their live presence (from the people list, else what the participant entry says).
    fn members_live(&mut self, space: &Space) -> Vec<Person> {
        let list = self.space_people(space);
        let mut live: HashMap<String, &Person> = HashMap::with_capacity(self.people.len() * 2);
        for x in &self.people {
            if !x.id.is_empty() { live.insert(x.id.clone(), x); }
            if !x.email.is_empty() { live.insert(x.email.to_lowercase(), x); }
        }
        let me = |p: &Person| p.id == self.me.id || (!p.email.is_empty() && p.email.eq_ignore_ascii_case(&self.me.email));
        list.into_iter().map(|mut p| {
            if me(&p) { p.status = self.me.status.clone(); return p }
            if let Some(x) = live.get(&p.id).or_else(|| live.get(&p.email.to_lowercase())) {
                if p.name.is_empty() { p.name = x.name.clone(); }
                if p.email.is_empty() { p.email = x.email.clone(); }
                if !x.status.is_empty() { p.status = x.status.clone(); }
            } else if let Some(s) = self.photos.outside_status.get(&p.id).filter(|s| !s.is_empty()) { p.status = s.clone(); }
            p
        }).collect()
    }

    /// Draws the member list of the group space `space` in `r`.
    pub(crate) fn member_list(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, r: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(r, 0.0, t.c(C::MemberList));
        // Discord's seam at its left edge (`border-inline-start: 1px solid var(--border-subtle)`).
        ui.painter().vline(r.left() + 0.5, r.y_range(), Stroke::new(1.0_f32, t.c(C::MemberListBorder)));
        let _ = ui.interact(r, ui.id().with("member-list"), Sense::click()); // clicks on the panel stay in it
        let members = self.members_live(space);
        let total = members.len();
        // The top row: the search field (large spaces only) and the "Add people" button.
        let top = Rect::from_min_size(r.min, Vec2::new(r.width(), TOP_H));
        let btn = Rect::from_center_size(pos2(top.right() - 8.0 - 14.0, top.center().y), Vec2::splat(28.0));
        let mut q = ctx.data(|d| d.get_temp::<String>(key(&space.id))).unwrap_or_default();
        if total > SEARCH_FROM {
            let field = Rect::from_min_max(pos2(top.left() + 8.0, top.center().y - 14.0), pos2(btn.left() - 6.0, top.center().y + 14.0));
            ui.painter().rect_filled(field, 4.0, t.c(C::SearchBox));
            self.icons.paint(ui, "search-regular", Rect::from_center_size(pos2(field.right() - 14.0, field.center().y), Vec2::splat(14.0)), t.text2);
            let inner = Rect::from_min_max(field.min + Vec2::new(8.0, 0.0), field.max - Vec2::new(26.0, 0.0));
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
            c.add(egui::TextEdit::singleline(&mut q).hint_text(RichText::new(tr("Search")).color(t.text2).size(13.0))
                .font(egui::FontId::proportional(13.0)).frame(false).desired_width(inner.width()).id(egui::Id::new(("member-list-search", &space.id))));
            ctx.data_mut(|d| d.insert_temp(key(&space.id), q.clone()));
        } else {
            q.clear();
            ui.painter().text(pos2(top.left() + 16.0, top.center().y), egui::Align2::LEFT_CENTER, tr("Members"), super::widgets::semibold(12.0), t.text2);
        }
        let add = ui.interact(btn, ui.id().with("member-list-add"), Sense::click());
        if add.hovered() { ui.painter().rect_filled(btn, 4.0, t.c(C::MemberListRowHover)); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
        self.icons.paint(ui, "people-add-regular", Rect::from_center_size(btn.center(), Vec2::splat(18.0)), if add.hovered() { t.text1 } else { t.text2 });
        if add.on_hover_text(tr("Add people")).clicked() { self.add_people = true; }

        let groups = group(members, &q, |p| self.is_moderator(&space.id, p));
        let (all, height) = lines(&groups);
        let body = Rect::from_min_max(pos2(r.left(), top.bottom()), r.max);
        let mut lst = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        lst.set_clip_rect(body.intersect(ui.clip_rect()));
        let mut clicked: Option<(Person, Rect)> = None;
        let mut menu_for: Option<Person> = None;
        super::widgets::vscroll().id_salt(("member-list-scroll", &space.id)).auto_shrink([false; 2]).show_viewport(&mut lst, |ui, view| {
            let (w, origin) = (ui.available_width(), ui.max_rect().min);
            ui.set_min_size(Vec2::new(w, height));
            if groups.is_empty() {
                ui.painter().text(pos2(origin.x + w / 2.0, origin.y + 30.0), egui::Align2::CENTER_CENTER, tr("No results"), egui::FontId::proportional(14.0), t.text2);
            }
            for &(y, h, line) in visible(&all, view.top(), view.bottom()) {
                let band = Rect::from_min_size(pos2(origin.x, origin.y + y), Vec2::new(w, h));
                match line {
                    Line::Head(gi) => {
                        let (g, l) = &groups[gi];
                        super::chrome::fit_text(ui.painter(), band.left() + 16.0, band.bottom() - 10.0, &header(*g, l.len()), super::widgets::semibold(12.0), t.text2, w - 24.0);
                    }
                    Line::Member(gi, i) => {
                        let l = &groups[gi].1;
                        let row = Rect::from_min_size(pos2(band.left() + 8.0, band.top() + (ROW_PITCH - ROW_H) / 2.0), Vec2::new(w - 16.0, ROW_H));
                        let p = &l[i];
                        let resp = ui.interact(row, ui.id().with(("member", gi, &p.id, &p.email)), Sense::click());
                        let hot = resp.hovered() && super::widgets::hover_ok(ui, row);
                        self.member_row(ui, t, space, p, !is_online(&p.status), row, hot);
                        if hot { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                        if resp.clicked() { clicked = Some((p.clone(), row)); }
                        if resp.secondary_clicked() { menu_for = Some(p.clone()); }
                    }
                }
            }
        });
        // The popout opens to the left of the panel, level with the row.
        if let Some((p, row)) = clicked {
            Self::contact_card_open_at(&ctx, &p, Some(Rect::from_min_max(pos2(r.left(), row.top()), pos2(r.right(), row.bottom()))));
        }
        if let Some(p) = menu_for {
            let at = Rect::from_min_size(ctx.input(|i| i.pointer.interact_pos()).unwrap_or(r.left_top()), Vec2::splat(1.0));
            ctx.data_mut(|d| d.insert_temp(egui::Id::new(MENU), (p.id, p.name, p.email, p.status, at)));
            menu::menu_open(&ctx, MENU);
        }
        self.member_menu(&ctx, t, space, now);
    }

    /// One member's row in `row`: picture with presence shape, name, tag, activity line; dimmed when `offline` (full
    /// strength under the pointer).
    fn member_row(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, p: &Person, offline: bool, row: Rect, hot: bool) {
        let ctx = ui.ctx().clone();
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(row));
        if offline && !hot { c.set_opacity(0.4); }
        if hot { c.painter().rect_filled(row, 4.0, t.c(C::MemberListRowHover)); }
        let photo = self.photo_for(&ctx, &p.id, &p.email);
        let mut au = c.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(pos2(row.left() + 8.0 + AVATAR / 2.0, row.center().y), Vec2::splat(AVATAR))));
        super::widgets::avatar_photo(&mut au, &mut self.icons, t, &p.name, AVATAR, false, None, (!offline).then_some(p.status.as_str()), photo);
        let x = row.left() + 8.0 + AVATAR + 12.0;
        let max_w = row.right() - 8.0 - x;
        let act = if offline { None } else { activity(&p.status, &self.status_text(p)) };
        let name = if p.name.is_empty() { p.email.as_str() } else { p.name.as_str() };
        let cy = if act.is_some() { row.center().y - 8.0 } else { row.center().y };
        let tag = self.member_tag(&space.id, p).map(|k| match k { MemberTag::Bot => tr("BOT"), MemberTag::External => tr("EXTERNAL") });
        let tag_font = super::widgets::semibold(10.0);
        let tag_w = tag.map_or(0.0, |s| c.fonts(|f| f.layout_no_wrap(s.to_string(), tag_font.clone(), Color32::WHITE).size().x) + 8.0 + 4.0);
        let pc = c.painter().clone();
        let nr = super::chrome::fit_text(&pc, x, cy, name, super::widgets::semibold(16.0), t.c(if hot { C::MemberListNameHover } else { C::MemberListName }), max_w - tag_w);
        if let Some(s) = tag {
            let tr_ = Rect::from_min_size(pos2(nr.right() + 4.0, cy - 7.5), Vec2::new(tag_w - 4.0, 15.0));
            pc.rect_filled(tr_, 3.0, t.c(C::MemberListTag));
            pc.text(tr_.center(), egui::Align2::CENTER_CENTER, s, tag_font, Color32::WHITE);
        }
        if let Some(a) = act { super::chrome::fit_text(&pc, x, row.center().y + 10.0, &a, egui::FontId::proportional(12.0), t.text2, max_w); }
    }

    /// The menu of the member right-clicked: profile, message, call, copy the e-mail, and the moderator actions Webex has
    /// (assign / remove as moderator, remove from the space) where this user may use them.
    fn member_menu(&mut self, ctx: &egui::Context, t: &Th, space: &Space, now: f64) {
        let Some((id, name, email, status, at)) = ctx.data(|d| d.get_temp::<(String, String, String, String, Rect)>(egui::Id::new(MENU))) else { return };
        if !menu::menu_is_open(ctx, MENU) { return }
        let p = Person { id, name, email, status };
        let mine = p.id == self.me.id || (!p.email.is_empty() && p.email.eq_ignore_ascii_case(&self.me.email));
        let mut items = vec![Item::new("card", tr("Profile")).icon("user-regular").entry()];
        if !mine {
            items.push(Item::new("chat", tr("Message")).icon("chat-regular").entry());
            items.push(Item::new("call", tr("Call")).icon("handset-regular").enabled(!p.email.is_empty()).entry());
        }
        items.push(Item::new("copy", tr("Copy email")).icon("copy-regular").enabled(!p.email.is_empty()).entry());
        // As on the People page: in an unmoderated space everyone may, in a moderated one only its moderators.
        if !self.moderated(&space.id) || self.i_moderate(&space.id) {
            items.push(Entry::Sep);
            if self.is_moderator(&space.id, &p) { items.push(Item::new("unmod", tr("Remove as moderator")).icon("participant-remove-regular").entry()); }
            else { items.push(Item::new("mod", tr("Assign as moderator")).icon("participant-add-regular").entry()); }
            if !mine { items.push(Item::new("remove", tr("Remove from space")).icon("participant-remove-regular").danger().entry()); }
        }
        match menu::webex_menu(ctx, &mut self.icons, t, MENU, at, Side::Below, Align::Left, false, &items).as_deref() {
            Some("card") => Self::contact_card_open_at(ctx, &p, Some(at)),
            Some("chat") => { self.open_or_create_direct(&p, now); }
            Some("call") => self.act(Act::CallStart { email: p.email.clone(), name: p.name.clone(), video: false }, ctx),
            Some("copy") => { ctx.copy_text(p.email.clone()); self.toast(tr("Email copied"), now); }
            Some("mod") => self.set_moderator(&space.id, &p, true),
            Some("unmod") => self.set_moderator(&space.id, &p, false),
            Some("remove") => self.remove_person(&space.id, &p),
            _ => {}
        }
    }

    /// Screenshot mode (`WEBOX_SHOT_MEMBER_LIST=<n>`): opens the member list and gives the sample space `s1` `n` made-up
    /// members (a moderator, people online with a status message, in a meeting and in a call, a bot, an external guest,
    /// people offline). Not saved.
    pub(crate) fn member_list_shot(&mut self, n: usize) {
        use crate::ui::spaces_ext::with;
        self.settings["member_list"] = serde_json::json!(true);
        const NAMES: [&str; 24] = ["Ada Brunner", "Ben Keller", "Clara Vogt", "David Frei", "Elena Moser", "Felix Baumann", "Greta Wyss",
            "Hannah Graf", "Ivo Schmid", "Julia Meier", "Kai Bühler", "Lea Fischer", "Marco Huber", "Nora Kunz", "Oskar Roth", "Pia Lang",
            "Quentin Hess", "Rosa Egli", "Simon Gerber", "Tara Wolf", "Urs Marti", "Vera Steiner", "Will Zbinden", "Zoe Arnold"];
        const STATUS: [&str; 24] = ["active", "DoNotDisturb", "meeting", "active", "call", "busy", "inactive", "active", "away", "inactive",
            "active", "inactive", "OutOfOffice", "active", "inactive", "presenting", "inactive", "active", "inactive", "inactive", "active",
            "inactive", "inactive", "active"];
        let mut list = vec![self.me.clone()];
        for i in 0..n.min(NAMES.len()) {
            let mail = format!("{}@example.org", NAMES[i].split(' ').next().unwrap_or("x").to_lowercase());
            list.push(Person { id: format!("shot-member-{i}"), name: NAMES[i].into(), email: mail, status: STATUS[i].into() });
        }
        self.photos.presence_info.insert("shot-member-0".into(), (None, "Working from home".into()));
        self.photos.presence_info.insert("shot-member-3".into(), (None, "Back at 2 pm".into()));
        with(|x| {
            x.people.insert("s1".into(), list);
            x.moderators.entry("s1".into()).or_default().insert("shot-member-1".into());
            let tags = x.tags.entry("s1".into()).or_default();
            tags.insert("shot-member-7".into(), MemberTag::Bot);
            tags.insert("shot-member-5".into(), MemberTag::External);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(name: &str, status: &str) -> Person { Person { id: name.to_lowercase(), name: name.into(), email: format!("{}@x.org", name.to_lowercase()), status: status.into() } }
    fn names(g: &[(Group, Vec<Person>)]) -> Vec<(Group, Vec<&str>)> { g.iter().map(|(g, l)| (*g, l.iter().map(|p| p.name.as_str()).collect())).collect() }

    #[test]
    fn members_fall_into_moderators_online_and_offline_sorted_by_name() {
        let list = vec![p("zoe", "active"), p("Bea", "inactive"), p("ann", "DoNotDisturb"), p("Max", "meeting"), p("Kim", ""), p("Ole", "OutOfOffice"), p("Mod", "inactive"), p("Abe", "away")];
        let g = group(list, "", |p| p.name == "Mod");
        assert_eq!(names(&g), vec![
            (Group::Moderators, vec!["Mod"]),
            (Group::Online, vec!["Abe", "ann", "Max", "zoe"]),
            (Group::Offline, vec!["Bea", "Kim", "Ole"]),
        ]);
    }

    #[test]
    fn empty_groups_are_left_out_and_the_search_filters_by_name_or_email() {
        let list = vec![p("Ann", "active"), p("Bob", "active"), p("Cid", "inactive")];
        assert_eq!(names(&group(list.clone(), "", |_| false)), vec![(Group::Online, vec!["Ann", "Bob"]), (Group::Offline, vec!["Cid"])]);
        assert_eq!(names(&group(list.clone(), " CID@", |_| false)), vec![(Group::Offline, vec!["Cid"])]);
        assert_eq!(names(&group(list.clone(), "bo", |_| false)), vec![(Group::Online, vec!["Bob"])]);
        assert!(group(list, "nobody", |_| false).is_empty());
    }

    #[test]
    fn who_counts_as_online() {
        for s in ["active", "busy", "away", "DoNotDisturb", "meeting", "call", "presenting", "quiet"] { assert!(is_online(s), "{s}"); }
        for s in ["inactive", "OutOfOffice", "", "whatever"] { assert!(!is_online(s), "{s}"); }
    }

    #[test]
    fn headers_and_activity_lines() {
        // In the active language: "Moderators — 2", "Offline — 25", "In a meeting" in English.
        assert_eq!(header(Group::Moderators, 2), format!("{} — 2", tr("Moderators")));
        assert_eq!(header(Group::Offline, 25), format!("{} — 25", tr("Offline")));
        let q = |s: &str| Some(crate::i18n::tr("QObject", s).into_owned());
        assert_eq!(activity("meeting", "ignored"), q("In a meeting"));
        assert_eq!(activity("call", ""), q("In a call"));
        assert_eq!(activity("active", "  Working from home ").as_deref(), Some("Working from home"));
        assert_eq!(activity("active", ""), None);
        assert_eq!(activity("DoNotDisturb", " "), None);
    }

    #[test]
    fn only_the_lines_in_view_are_drawn() {
        let g = group((0..100).map(|i| p(&format!("P{i:03}"), if i % 2 == 0 { "active" } else { "inactive" })).collect(), "", |_| false);
        let (all, h) = lines(&g);
        assert_eq!(all.len(), 102);
        assert_eq!(all[0].2, Line::Head(0));
        assert_eq!(all[51].2, Line::Head(1));
        assert!((h - (FIRST_HEAD_H + HEAD_H + 100.0 * ROW_PITCH + 8.0)).abs() < 0.01);
        let v = visible(&all, 1000.0, 1400.0);
        assert!(v.len() <= 11 && !v.is_empty(), "{}", v.len());
        assert!(v.iter().all(|(y, h, _)| y + h > 1000.0 && *y < 1400.0));
        assert!(visible(&all, h + 10.0, h + 100.0).is_empty());
    }
}
