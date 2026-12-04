//! The status menu as a profile card (header variant `profile: card`, Night Chat): it opens from the layout's self panel,
//! above it, and holds the same entries as the menu list (profile_menu.rs), which also runs what they do.
//!
//! From the top: a banner (the cover, else `profile_card.banner`), the 80 pt picture overlapping it with its presence dot, a
//! status bubble next to it (the custom status, or "Set a status message"; it opens the status editor), the name, the
//! e-mail and the custom status; then the entries in rounded cards (`profile_card.group.*`) with separators: Edit profile,
//! the availability (its dot and name, ">" opens the presence submenu), Status; Settings, Help; Sign out (a door with an arrow
//! out; Sign in: the arrow going in), Exit (a power symbol, so quitting does not look like signing out).
use crate::*;
use crate::ui::theme::values::C;
use super::menu::{self, Side};

const W: f32 = 300.0;
const BANNER: f32 = 104.0;
const AVATAR: f32 = 80.0;
/// The ring of the popout's colour around the picture.
const RING: f32 = 6.0;
const ROW: f32 = 40.0;
const INSET: f32 = 12.0;
const GAP: f32 = 8.0;

/// One entry: id (as in the menu list), icon or presence dot, label, whether it opens a submenu.
struct Row { id: &'static str, icon: Option<&'static str>, dot: Option<Color32>, label: String, sub: bool }

impl App {
    /// Draws the card while the status menu is open; returns the picked entry's id (the caller runs it). The item rects are
    /// kept like the menu list's, so the submenus open next to their rows.
    pub(crate) fn profile_card(&mut self, ctx: &egui::Context, t: &Th, anchor: Rect, side: Side, cs: &str, photo: Option<egui::TextureId>) -> Option<String> {
        if !menu::menu_is_open(ctx, "status") { return None; }
        let presence = presence_text(&self.me.status);
        let dot = match self.me.status.as_str() {
            "active" => t.c(C::PresenceOnline), "inactive" | "quiet" | "OutOfOffice" => t.c(C::PresenceIdle), "DoNotDisturb" => t.c(C::PresenceDnd),
            _ => alpha(t.text2, 0.8),
        };
        let groups: [Vec<Row>; 3] = [
            vec![
                Row { id: "edit", icon: Some("edit-regular"), dot: None, label: crate::tr!("ApplicationMenuController", "Edit profile").into_owned(), sub: false },
                Row { id: "avail", icon: None, dot: Some(dot), label: if presence.is_empty() { crate::tr!("ApplicationMenuController", "Availability").into_owned() } else { presence.to_string() }, sub: true },
                Row { id: "custom", icon: Some("emoji-happy-regular"), dot: None, label: crate::tr!("ApplicationMenuController", "Status").into_owned(), sub: false },
            ],
            vec![
                Row { id: "settings", icon: Some("settings-regular"), dot: None, label: tr("Settings").to_string(), sub: false },
                Row { id: "help", icon: Some("help-circle-regular"), dot: None, label: tr("Help").to_string(), sub: true },
            ],
            vec![
                if self.client.is_some() { Row { id: "signout", icon: Some("sign-out-regular"), dot: None, label: tr("Sign out").to_string(), sub: false } }
                else { Row { id: "signin", icon: Some("sign-in-regular"), dot: None, label: tr("Sign in").to_string(), sub: false } },
                Row { id: "exit", icon: Some("power-regular"), dot: None, label: crate::tr!("ApplicationMenuController", "Exit %1").replace("%1", crate::i18n::APP_NAME), sub: false },
            ],
        ];
        // Height: banner, the picture's part below it, name, e-mail, status, then the cards.
        let head = BANNER + AVATAR / 2.0 - RING + 10.0 + 26.0 + 20.0 + if cs.is_empty() { 0.0 } else { 20.0 } + 12.0;
        let h = head + groups.iter().map(|g| g.len() as f32 * ROW + 8.0).sum::<f32>() + GAP * 2.0 + 12.0;
        let screen = ctx.screen_rect();
        let x = (anchor.left() - 4.0).clamp(8.0, (screen.right() - W - 8.0).max(8.0));
        let y = match side { Side::Above => anchor.top() - 8.0 - h, _ => anchor.bottom() + 8.0 }.clamp(8.0, (screen.bottom() - h - 8.0).max(8.0));
        let outer = Rect::from_min_size(pos2(x, y), Vec2::new(W, h));
        let bg = t.c(C::Popout);
        let mut picked: Option<String> = None;
        let mut rects: Vec<(String, Rect)> = Vec::new();
        let cover = self.cover.as_ref().map(|c| (c.id(), c.size()));
        let (name, email, status) = (self.me.name.clone(), self.me.email.clone(), self.me.status.clone());
        egui::Area::new(egui::Id::new("profile-card")).fixed_pos(outer.min).order(egui::Order::Foreground).interactable(true).show(ctx, |ui| {
            ui.set_clip_rect(outer.expand(24.0));
            let _ = ui.allocate_exact_size(outer.size(), Sense::click()); // clicks on the card stay in it
            let p = ui.painter().clone();
            p.add(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 110 }) }.as_shape(outer, 8.0));
            p.rect_filled(outer, 8.0, bg);
            // Banner: the cover cropped to fill, else the theme's colour.
            let banner = Rect::from_min_size(outer.min, Vec2::new(W, BANNER));
            let cr = egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
            match cover {
                Some((tid, [w, hh])) => {
                    let (ia, ra) = (w as f32 / hh.max(1) as f32, banner.width() / banner.height());
                    let uv = if ia > ra { let u = ra / ia; Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0)) }
                             else { let v = ia / ra; Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0)) };
                    egui::Image::from_texture(egui::load::SizedTexture::new(tid, banner.size())).uv(uv).corner_radius(cr).paint_at(ui, banner);
                }
                None => { p.rect_filled(banner, cr, t.c(C::ProfileCardBanner)); }
            }
            p.rect_stroke(outer, 8.0, Stroke::new(1.0_f32, t.sep), egui::StrokeKind::Inside);
            // The picture in a ring of the card's colour, its presence dot at the lower right.
            let ac = pos2(outer.left() + 16.0 + AVATAR / 2.0, banner.bottom() - RING);
            p.circle_filled(ac, AVATAR / 2.0 + RING, bg);
            let mut au = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(ac, Vec2::splat(AVATAR))));
            let geom = super::widgets::BadgeGeom { cx: 0.85, cy: 0.85, d: 0.2, ring: 5.0, always: false };
            super::widgets::avatar_photo_with(&mut au, &mut self.icons, t, &name, AVATAR, false, None, Some(&status), photo, geom);
            // The status bubble: the custom status, or the invitation to set one.
            let bx = ac.x + AVATAR / 2.0 + 12.0;
            let (btxt, bcol) = if cs.is_empty() { (crate::trq!("Set a status message").into_owned(), t.text2) } else { (cs.to_string(), t.text1) };
            let bg_ = p.layout_no_wrap(btxt.clone(), F::Secondary.font(), bcol);
            let bw = (8.0 + 16.0 + 6.0 + bg_.size().x + 12.0).min(outer.right() - 12.0 - bx);
            let bubble = Rect::from_min_size(pos2(bx, banner.bottom() - 2.0), Vec2::new(bw, 30.0));
            let bresp = ui.interact(bubble, egui::Id::new("profile-card-bubble"), Sense::click());
            let group = t.c(C::PopoutCard);
            p.rect_filled(bubble, 15.0, if bresp.hovered() { t.c(C::PopoutCardHover) } else { group });
            p.circle_filled(pos2(bx - 2.0, bubble.top() + 4.0), 4.0, group); // the bubble's tail towards the picture
            self.icons.paint(ui, "plus-circle-regular", Rect::from_center_size(pos2(bubble.left() + 8.0 + 8.0, bubble.center().y), Vec2::splat(16.0)), t.text2);
            super::chrome::fit_text(&p, bubble.left() + 30.0, bubble.center().y, &btxt, F::Secondary.font(), bcol, bubble.width() - 42.0);
            if bresp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
            if bresp.clicked() { picked = Some("custom".into()); }
            // Name, e-mail, status.
            let tx = outer.left() + 16.0;
            let mut yy = ac.y + AVATAR / 2.0 + 10.0;
            super::chrome::fit_text(&p, tx, yy + 13.0, &name, super::widgets::semibold(20.0), t.text1, W - 32.0);
            yy += 26.0;
            super::chrome::fit_text(&p, tx, yy + 10.0, &email, F::Body.font(), t.text1, W - 32.0);
            yy += 20.0;
            if !cs.is_empty() { super::chrome::fit_text(&p, tx, yy + 10.0, cs, F::Body.font(), t.text2, W - 32.0); yy += 20.0; }
            yy += 12.0;
            // The entries, in cards.
            for (gi, g) in groups.iter().enumerate() {
                let card = Rect::from_min_size(pos2(outer.left() + INSET, yy), Vec2::new(W - 2.0 * INSET, g.len() as f32 * ROW + 8.0));
                p.rect_filled(card, 8.0, group);
                for (i, r) in g.iter().enumerate() {
                    let row = Rect::from_min_size(pos2(card.left() + 4.0, card.top() + 4.0 + i as f32 * ROW), Vec2::new(card.width() - 8.0, ROW));
                    let resp = ui.interact(row, egui::Id::new(("profile-card-row", gi, i)), Sense::click());
                    if resp.hovered() { p.rect_filled(row, 6.0, t.c(C::PopoutCardHover)); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                    if i > 0 && !resp.hovered() { p.hline((row.left() + 8.0)..=(row.right() - 8.0), row.top(), Stroke::new(1.0_f32, t.sep)); }
                    let ic = Rect::from_center_size(pos2(row.left() + 8.0 + 9.0, row.center().y), Vec2::splat(18.0));
                    if let Some(name) = r.icon { self.icons.paint(ui, name, ic, if resp.hovered() { t.text1 } else { t.text2 }); }
                    if let Some(c) = r.dot { p.circle_filled(ic.center(), 6.0, c); }
                    super::chrome::fit_text(&p, row.left() + 36.0, row.center().y, &r.label, F::Body.semibold(), if resp.hovered() { t.text1 } else { t.text2 }, row.width() - 36.0 - 28.0);
                    if r.sub { self.icons.paint(ui, "arrow-right-regular", Rect::from_center_size(pos2(row.right() - 14.0, row.center().y), Vec2::splat(14.0)), t.text2); }
                    rects.push((r.id.to_string(), row));
                    if resp.clicked() { picked = Some(r.id.to_string()); }
                }
                yy = card.bottom() + GAP;
            }
        });
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(("webex-menu-rects", "status")), rects));
        // Esc, a click elsewhere (the anchor toggles it itself) or a pick closes it; a submenu entry reopens it as needed.
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape)) || picked.as_deref().is_some_and(|a| a != "avail" && a != "help");
        if let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
            if !outer.expand(2.0).contains(pos) && !anchor.contains(pos) { close = true; }
        }
        if close { menu::menu_close(ctx, "status"); }
        picked
    }
}
