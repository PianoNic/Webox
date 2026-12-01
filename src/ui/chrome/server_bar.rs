//! The server bar: the rail variant `source: teams_and_spaces` (docs/data-api.md §9, Night Chat). Instead of the pages it
//! shows a home button (Messaging), the teams as coloured icons (a team works like a folder: picking it filters the space
//! list to its spaces), the favourite spaces outside teams, and "Create a space"; the other pages and Settings sit at the
//! bottom so every page stays reachable. Every click goes through the action bus or the same calls as the page rail.
//!
//! Look: 40 pt icons on a 48 pt pitch, 4 pt from the top and 8 from the bottom, all of them one fixed rounded square (radius
//! 12); a 32 x 1 separator under the home button with the 8 pt gap on both sides; a pill on the bar's left edge, 4 pt visible
//! with rounded right corners, 8 pt high for unread, 20 hovered, 40 selected, its height and fade animated over 0.2 s.
use crate::*;

const ICON: f32 = 40.0;
const PITCH: f32 = 48.0;
const GAP: f32 = PITCH - ICON;
const RADIUS: f32 = 12.0;

/// What one server-bar item shows.
enum Face<'a> { Glyph(&'static str), Initials(&'a str, Color32), Space(&'a Space) }

impl App {
    pub(crate) fn server_bar(&mut self, ctx: &egui::Context, t: &Th, width: f32, right: bool) {
        (if right { egui::SidePanel::right("rail") } else { egui::SidePanel::left("rail") }).exact_width(width).resizable(false)
            .show_separator_line(false).frame(egui::Frame::NONE).show(ctx, |ui| {
            let area = ui.max_rect();
            let cx = area.center().x;
            // Bottom group first (it must always fit): Meetings, Calling, Contacts, Settings.
            let bottom: [(Tab, &str, &str); 4] = [(Tab::Meetings, "calendar-month-filled", "Meetings"), (Tab::Calling, "handset-filled", "Calling"),
                (Tab::Contacts, "contacts-filled", "Contacts"), (Tab::Settings, "settings-regular", "Settings")];
            let mut by = area.bottom() - GAP - ICON / 2.0;
            for (tab, icon, label) in bottom.iter().rev() {
                let sel = self.tab == *tab;
                if self.bar_item(ui, t, pos2(cx, by), Face::Glyph(icon), sel, false, tr(label), ("sb-page", *label)).clicked() { self.act(Act::Tab(*tab), ctx) }
                by -= PITCH;
            }
            let limit = by - PITCH / 2.0;
            let mut y = area.top() + 4.0 + ICON / 2.0;
            // Home: Messaging without a team.
            // Home is selected on Messaging unless the open space has its own item below (a favourite outside teams).
            let open_fav = self.selected.as_deref().is_some_and(|id| self.spaces.iter().any(|s| s.id == id && s.favorite && s.team.is_empty()));
            let home = self.tab == Tab::Messaging && self.team_sel.is_none() && !open_fav;
            let unread_dm = self.spaces.iter().any(|s| s.unread && s.team.is_empty());
            if self.bar_item(ui, t, pos2(cx, y), Face::Glyph("chat-filled"), home, unread_dm, tr("Messaging"), ("sb-home", "")).clicked() {
                self.act(Act::Tab(Tab::Messaging), ctx);
            }
            y += ICON / 2.0 + GAP;
            ui.painter().rect_filled(Rect::from_min_size(pos2(cx - 16.0, y), Vec2::new(32.0, 1.0)), 1.0, t.sep);
            y += 1.0 + GAP + ICON / 2.0;
            // Teams, then favourite spaces outside teams; what does not fit above the bottom group is left out.
            let teams: Vec<(String, String, Color32)> = self.teams.iter()
                .map(|tm| (tm.id.clone(), tm.name.clone(), tm.color.map_or(t.avatar, |(r, g, b)| Color32::from_rgb(r, g, b)))).collect();
            for (id, name, colour) in &teams {
                if y + ICON / 2.0 > limit { break }
                let sel = self.team_sel.as_deref() == Some(id.as_str());
                let unread = self.spaces.iter().any(|s| s.unread && &s.team == id);
                if self.bar_item(ui, t, pos2(cx, y), Face::Initials(name, *colour), sel, unread, name.clone(), ("sb-team", id.as_str())).clicked() {
                    self.open_team(id);
                }
                y += PITCH;
            }
            let favs: Vec<Space> = self.spaces.iter().filter(|s| s.favorite && s.team.is_empty() && !s.hidden).cloned().collect();
            for s in &favs {
                if y + ICON / 2.0 > limit { break }
                let sel = self.selected.as_deref() == Some(s.id.as_str()) && self.team_sel.is_none() && self.tab == Tab::Messaging;
                if self.bar_item(ui, t, pos2(cx, y), Face::Space(s), sel, s.unread, s.title.clone(), ("sb-space", s.id.as_str())).clicked() {
                    self.act(Act::SpaceOpen(s.id.clone()), ctx);
                }
                y += PITCH;
            }
            if y + ICON / 2.0 <= limit && self.bar_item(ui, t, pos2(cx, y), Face::Glyph("plus-regular"), false, false, tr("Create a space"), ("sb-new", "")).clicked() {
                self.act(Act::CreateSpace, ctx);
            }
        });
    }

    /// One item centred on `c`: the icon, its hover / selected shape and the pill on the bar's left edge.
    /// A team is a folder: its spaces in the list, the messaging arrangement (frame.rs, the Teams page with a team), and one
    /// of its spaces open (the open one when it belongs to the team, else the first).
    pub(crate) fn open_team(&mut self, id: &str) {
        self.tab = Tab::Teams;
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
            Face::Initials(name, colour) => {
                p.rect_filled(r, RADIUS, colour);
                p.text(c, egui::Align2::CENTER_CENTER, name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase(), F::Body.semibold(), Color32::WHITE);
            }
            Face::Space(s) => {
                let photo = self.direct_person(s).and_then(|pp| self.photo_for(ui.ctx(), &pp.id, &pp.email));
                match photo {
                    Some(tex) => { egui::Image::new((tex, r.size())).corner_radius(RADIUS).paint_at(ui, r); }
                    None => {
                        p.rect_filled(r, RADIUS, t.avatar);
                        p.text(c, egui::Align2::CENTER_CENTER, crate::ui::widgets::initials(&s.title, !s.direct), F::Body.semibold(), t.avatar_text);
                    }
                }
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
