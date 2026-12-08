//! The server bar: the rail variant `source: teams_and_spaces` (docs/data-api.md §9, Night Chat). Instead of the pages it
//! shows a home button (Messaging), the teams as coloured icons (a team works like a folder: picking it filters the space
//! list to its spaces) and "Create a space", like the reference app's server list: no direct chats or favourites (they are
//! in the space list) and no page buttons (Contacts, Calling and Meetings top the space list, Settings is in the self panel).
//! Every click goes through the action bus or the same calls as the page rail.
//!
//! Look: 40 pt icons on a 48 pt pitch, 4 pt from the top and 8 from the bottom, all of them one fixed rounded square (radius
//! 12); a team shows its picture (the one its spaces show) when it has one, else its initials on the neutral item colour (Discord's
//! server without an icon, accent when hovered or selected); a 32 x 1 separator under the home button with the 8 pt gap on both sides; a pill on the bar's left edge, 4 pt visible
//! with rounded right corners, 8 pt high for unread, 20 hovered, 40 selected, its height and fade animated over 0.2 s.
use crate::*;

const ICON: f32 = 40.0;
const PITCH: f32 = 48.0;
const GAP: f32 = PITCH - ICON;
const RADIUS: f32 = 12.0;

/// What one server-bar item shows: a glyph, a plugin's one-colour icon (a mask), the team's picture (texture, size in px) or its
/// initials.
enum Face<'a> { Glyph(&'static str), Mask(egui::TextureId), Picture(egui::TextureId, [usize; 2]), Initials(&'a str) }

/// The server (team) whose channel list shows `s` in Discord's layout (`space_list` `home: no_teams`), or `None` for home (the
/// DMs): a direct chat, a group space of no team, and a space of a team the server bar doesn't show (no icon to reach it).
pub(crate) fn server_of<'a>(s: &'a crate::cloud::Space, teams: &[crate::cloud::Team]) -> Option<&'a str> {
    (!s.team.is_empty() && teams.iter().any(|t| t.id == s.team)).then_some(s.team.as_str())
}

/// The space whose picture is the icon of `team`: its general space (`general`, else the space with the team's id) when that has
/// a picture, else the first of the team's spaces that has one. The space rows show the same pictures (`spaceavatar:<id>`).
pub(crate) fn team_picture_space<'a>(team: &str, general: Option<&str>, spaces: &'a [crate::cloud::Space], has_pic: impl Fn(&str) -> bool) -> Option<&'a str> {
    let general = general.filter(|g| !g.is_empty()).unwrap_or(team);
    spaces.iter().filter(|s| s.team == team && has_pic(&s.id)).min_by_key(|s| s.id != general).map(|s| s.id.as_str())
}

/// Discord's pinned DMs: the favourites (`pinned`) move to the top of the home list; both groups keep their order (newest first).
pub(crate) fn pinned_first(list: &mut [usize], pinned: impl Fn(usize) -> bool) { list.sort_by_key(|&i| !pinned(i)); }

/// A server's initials as Discord shows them: the first character of each word (up to three), as written.
fn initials(name: &str) -> String { name.split_whitespace().filter_map(|w| w.chars().next()).take(3).collect() }

/// The centre-crop of a `w` x `h` picture as texture coordinates (the icon is square).
fn square_uv([w, h]: [usize; 2]) -> Rect {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let (u, v) = (if w > h { (w - h) / w / 2.0 } else { 0.0 }, if h > w { (h - w) / h / 2.0 } else { 0.0 });
    Rect::from_min_max(pos2(u, v), pos2(1.0 - u, 1.0 - v))
}

impl App {
    pub(crate) fn server_bar(&mut self, ctx: &egui::Context, t: &Th, width: f32, right: bool) {
        (if right { egui::SidePanel::right("rail") } else { egui::SidePanel::left("rail") }).exact_width(width).resizable(false)
            .show_separator_line(false).frame(egui::Frame::NONE).show(ctx, |ui| {
            let area = ui.max_rect();
            let cx = area.center().x;
            let limit = area.bottom() - GAP - self.self_panel_room(); // a spanning self panel sits below the icons
            let mut y = area.top() + 4.0 + ICON / 2.0;
            // Home: Messaging without a team or a plugin's own space.
            let space = self.chat_space();
            let home = self.team_sel.is_none() && space.is_none();
            let unread_dm = self.spaces.iter().any(|s| s.unread && !s.hidden && server_of(s, &self.teams).is_none()) || self.mixed_chat_unread();
            // WebCord's home icon: the chat bubble, or the Webex or Discord logo when chosen and available (themes_page.rs).
            let glyph = if crate::icons::has_override(crate::icons::HOME_LOGO) { crate::icons::HOME_LOGO } else { "chat-filled" };
            if self.bar_item(ui, t, pos2(cx, y), Face::Glyph(glyph), home, unread_dm, tr("Messaging"), ("sb-home", "")).clicked() {
                self.act(Act::Tab(Tab::Messaging), ctx);
            }
            y += ICON / 2.0 + GAP;
            ui.painter().rect_filled(Rect::from_min_size(pos2(cx - 16.0, y), Vec2::new(32.0, 1.0)), 1.0, t.sep);
            y += 1.0;
            // Teams and "Create a space" below the separator; they scroll (wheel over the bar) when they don't fit, so every team
            // (and with it every team space, which shows only under its team) stays reachable.
            let clip = Rect::from_min_max(pos2(area.left(), y), pos2(area.right(), area.bottom()));
            // Plugins whose chats have a space of their own come first, each like a server with its icon (ui/external.rs).
            let sources = self.chat_spaces();
            let content = (sources.len() + self.teams.len() + 1) as f32 * PITCH + GAP;
            let sid = ui.id().with("sb-scroll");
            let mut off: f32 = ui.ctx().data(|d| d.get_temp(sid)).unwrap_or(0.0);
            if ui.rect_contains_pointer(clip) { off -= ui.input(|i| i.smooth_scroll_delta.y); }
            off = off.clamp(0.0, (content - clip.height()).max(0.0));
            ui.ctx().data_mut(|d| d.insert_temp(sid, off));
            let mut y = y + GAP + ICON / 2.0 - off;
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(area));
            ui.set_clip_rect(clip.intersect(ui.clip_rect()));
            let ui = &mut ui;
            let visible = |y: f32| y + ICON / 2.0 > clip.top() && y - ICON / 2.0 < limit + GAP;
            for src in &sources {
                if visible(y) {
                    let face = match self.chat_icon(ui.ctx(), src) { Some((tex, _, true)) => Face::Mask(tex), Some((tex, size, false)) => Face::Picture(tex, size), None => Face::Initials(&src.name) };
                    if self.bar_item(ui, t, pos2(cx, y), face, space.as_deref() == Some(src.key.as_str()), src.unread > 0, src.name.clone(), ("sb-chats", src.key.as_str())).clicked() {
                        self.open_chat_space(&src.key);
                    }
                }
                y += PITCH;
            }
            let teams: Vec<(String, String)> = self.teams.iter().map(|tm| (tm.id.clone(), tm.name.clone())).collect();
            for (id, name) in &teams {
                if visible(y) {
                    let sel = self.team_sel.as_deref() == Some(id.as_str());
                    let unread = self.spaces.iter().any(|s| s.unread && !s.hidden && &s.team == id);
                    let general = self.team_info(id).map(|i| i.general);
                    let pic = team_picture_space(id, general.as_deref(), &self.spaces, |s| self.photos.image_bytes(&format!("spaceavatar:{s}")).is_some()).map(str::to_string);
                    let face = match pic.and_then(|s| self.space_avatar(ui.ctx(), &s)) { Some((tex, size)) => Face::Picture(tex, size), None => Face::Initials(name) };
                    if self.bar_item(ui, t, pos2(cx, y), face, sel, unread, name.clone(), ("sb-team", id.as_str())).clicked() {
                        self.open_team(id);
                    }
                }
                y += PITCH;
            }
            if visible(y) && self.bar_item(ui, t, pos2(cx, y), Face::Glyph("plus-regular"), false, false, tr("Create a space"), ("sb-new", "")).clicked() {
                self.create_server_open(ctx, None); // the "Create a space" dialog in a theme's flat look (ui/create_dm.rs)
            }
        });
    }

    /// One item centred on `c`: the icon, its hover / selected shape and the pill on the bar's left edge.
    /// A team is a folder: its spaces in the list, the messaging arrangement (frame.rs, the Teams page with a team), and one
    /// of its spaces open (the open one when it belongs to the team, else the first).
    pub(crate) fn open_team(&mut self, id: &str) {
        self.tab = Tab::Teams;
        self.ext.space = None;
        self.team_sel = Some(id.to_string());
        let open_here = self.selected.as_deref().and_then(|s| self.spaces.iter().find(|x| x.id == s)).is_some_and(|s| s.team == id);
        if !open_here { if let Some(first) = self.visible_idx().first().map(|&i| self.spaces[i].id.clone()) { self.open_space(first) } }
    }

    fn bar_item(&mut self, ui: &mut egui::Ui, t: &Th, c: egui::Pos2, face: Face, sel: bool, unread: bool, tip: impl Into<egui::WidgetText>, id: (&str, &str)) -> egui::Response {
        let r = Rect::from_center_size(c, Vec2::splat(ICON));
        let resp = ui.interact(r, ui.id().with(id), Sense::click());
        let hot = resp.hovered();
        let p = ui.painter().clone();
        match face {
            Face::Glyph(icon) => {
                // Neutral at rest, the accent with a white glyph hovered or selected.
                let on = sel || hot;
                p.rect_filled(r, RADIUS, if on { t.accent } else { t.hover });
                self.icons.paint(ui, icon, Rect::from_center_size(c, Vec2::splat(20.0)), if on { Color32::WHITE } else { t.text1 });
            }
            Face::Mask(tex) => {
                // A plugin's one-colour icon (an SVG): drawn like the glyphs, in their colours.
                let on = sel || hot;
                p.rect_filled(r, RADIUS, if on { t.accent } else { t.hover });
                p.image(tex, Rect::from_center_size(c, Vec2::splat(20.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), if on { Color32::WHITE } else { t.text1 });
            }
            Face::Picture(tex, size) => {
                // The picture fills the icon's shape; a logo with transparency sits on the neutral icon colour.
                p.rect_filled(r, RADIUS, t.hover);
                egui::Image::from_texture(egui::load::SizedTexture::new(tex, Vec2::new(size[0] as f32, size[1] as f32)))
                    .uv(square_uv(size)).corner_radius(RADIUS).paint_at(ui, r);
            }
            Face::Initials(name) => {
                // Discord's server without an icon: not the Webex team colour but the neutral item colour with light initials,
                // the accent with white initials hovered or selected (like the glyphs).
                let on = sel || hot;
                p.rect_filled(r, RADIUS, if on { t.accent } else { t.hover });
                p.text(c, egui::Align2::CENTER_CENTER, initials(name), F::Body.semibold(), if on { Color32::WHITE } else { t.text1 });
            }
        }
        if hot { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        // The pill on the left edge of the bar: hidden it is 8 high, transparent and 4 pt further left.
        let want: f32 = if sel { 40.0 } else if hot { 20.0 } else if unread { 8.0 } else { 0.0 };
        let pid = ui.id().with(("sb-pill", id));
        let h = ui.ctx().animate_value_with_time(pid.with("h"), want.max(8.0), 0.2);
        let shown = ui.ctx().animate_value_with_time(pid.with("a"), if want > 0.0 { 1.0 } else { 0.0 }, 0.2);
        if shown > 0.0 {
            let left = ui.max_rect().left() - 4.0 * (1.0 - shown);
            p.rect_filled(Rect::from_min_size(pos2(left, c.y - h / 2.0), Vec2::new(4.0, h)), egui::CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, crate::alpha(t.text1, shown));
        }
        resp.on_hover_text(tip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::{Space, Team};

    fn sp(id: &str, direct: bool, team: &str) -> Space { Space { id: id.into(), title: id.into(), direct, team: team.into(), ..Default::default() } }
    fn team(id: &str) -> Team { Team { id: id.into(), name: id.into(), color: None } }

    /// Discord's DM list: direct chats and group spaces of no team at home, team spaces only under their server; a space of a
    /// team the bar doesn't show stays at home (no chat is lost).
    #[test]
    fn home_lists_chats_of_no_team_and_servers_their_spaces() {
        let teams = [team("T"), team("U")];
        let spaces = [sp("dm", true, ""), sp("group", false, ""), sp("T", false, "T"), sp("design", false, "T"), sp("u1", false, "U"), sp("orphan", false, "gone")];
        let list = |sel: Option<&str>| spaces.iter().filter(|s| server_of(s, &teams) == sel).map(|s| s.id.as_str()).collect::<Vec<_>>();
        assert_eq!(list(None), ["dm", "group", "orphan"]);
        assert_eq!(list(Some("T")), ["T", "design"]);
        assert_eq!(list(Some("U")), ["u1"]);
        // Every space is in exactly one list.
        assert_eq!(list(None).len() + list(Some("T")).len() + list(Some("U")).len(), spaces.len());
    }

    /// The server icon shows the general space's picture, else another of the team's pictures, else none (initials).
    #[test]
    fn team_icon_uses_the_picture_its_spaces_show() {
        let spaces = [sp("a", false, "T"), sp("T", false, "T"), sp("b", false, "T"), sp("x", false, "")];
        assert_eq!(team_picture_space("T", None, &spaces, |s| s == "T" || s == "a"), Some("T"));
        assert_eq!(team_picture_space("T", Some("b"), &spaces, |s| s != "x"), Some("b"));
        assert_eq!(team_picture_space("T", None, &spaces, |s| s == "b" || s == "x"), Some("b"));
        assert_eq!(team_picture_space("T", None, &spaces, |s| s == "x"), None);
    }

    /// Pinned (favourite) DMs first, each group in its own (newest-first) order.
    #[test]
    fn pinned_dms_come_first() {
        let fav = [false, true, false, true, false];
        let mut list = vec![0, 1, 2, 3, 4];
        pinned_first(&mut list, |i| fav[i]);
        assert_eq!(list, [1, 3, 0, 2, 4]);
    }

    #[test]
    fn initials_are_the_first_letters() {
        assert_eq!(initials("AI Team"), "AT");
        assert_eq!(initials("Example Company AG"), "ECA");
        assert_eq!(initials("  "), "");
    }

    #[test]
    fn square_uv_crops_the_middle() {
        assert_eq!(square_uv([100, 100]), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)));
        assert_eq!(square_uv([200, 100]), Rect::from_min_max(pos2(0.25, 0.0), pos2(0.75, 1.0)));
    }
}
