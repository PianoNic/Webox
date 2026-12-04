//! The profile panel beside a 1:1 conversation (`conversation` variant `profile_panel: side`, WebCord): opened and closed
//! with `panel.toggle` `profile` (the header's person button), kept open across conversations and restarts. It floats: a
//! rounded card with a 1 pt border and a soft shadow, 8 pt from the window's edge, the header, the bottom and the messages.
//!
//! From the top: a banner (the person's cover, else a colour from their picture), round "Call" and "…" buttons on it, the
//! large picture overlapping the banner with its presence dot, the name, e-mail and status line, a card with the directory
//! details Webex has (job title, department, member since; each only when Webex gives it), and "Show full profile" at the
//! bottom, which opens the contact card. Nothing is shown that Webex does not have.
use crate::*;
use crate::ui::theme::values::C;
use super::menu::{self, Align, Item, Side};

/// The panel's width.
pub(crate) const W: f32 = 340.0;
const BANNER: f32 = 120.0;
const AVATAR: f32 = 80.0;
/// The ring of the panel's colour around the picture.
const RING: f32 = 6.0;
const PAD: f32 = 16.0;
/// The card's corner radius, and its distance to the window's edge, the header, the bottom and the messages.
const RADIUS: f32 = 8.0;
pub(crate) const GAP: f32 = 8.0;
/// The messages keep at least this much beside the panel; a narrower conversation does not show it.
const MIN_REST: f32 = 400.0;
const MENU: &str = "profile-panel-more";

/// The banner colour from a picture's average colour: kept between dark and light enough that the white buttons on it and
/// both the dark and the light panel read well.
pub(crate) fn banner_tint(avg: Color32) -> Color32 {
    let [r, g, b, _] = avg.to_array();
    let l = 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32;
    let (lo, hi) = (60.0, 150.0);
    let mix = |c: u8, to: f32, k: f32| (c as f32 + (to - c as f32) * k).round().clamp(0.0, 255.0) as u8;
    let (to, k) = if l > hi { (0.0, 1.0 - hi / l) } else if l < lo { (255.0, (lo - l) / (255.0 - l)) } else { return avg };
    Color32::from_rgb(mix(r, to, k), mix(g, to, k), mix(b, to, k))
}

/// The uv rectangle that crops a picture of `size` to fill `r`.
pub(crate) fn fill_uv([w, h]: [usize; 2], r: Rect) -> Rect {
    let (ia, ra) = (w as f32 / h.max(1) as f32, r.width() / r.height().max(1.0));
    if ia > ra { let u = ra / ia; Rect::from_min_max(pos2((1.0 - u) / 2.0, 0.0), pos2((1.0 + u) / 2.0, 1.0)) }
    else { let v = ia / ra; Rect::from_min_max(pos2(0.0, (1.0 - v) / 2.0), pos2(1.0, (1.0 + v) / 2.0)) }
}

impl App {
    /// Where the profile panel goes in a conversation that fills `full`, below `top`: when the layout asks for it, the
    /// conversation is a 1:1 that is not closed, the panel is open and the conversation is wide enough. None otherwise.
    pub(crate) fn profile_panel_rect(&self, space: &Space, full: Rect, top: f32) -> Option<Rect> {
        let side = self.layout.variant(crate::ui::layout::Component::Conversation, "profile_panel") == "side";
        if !side || !space.direct || space.closed || !self.profile_panel_open() || full.width() < W + 2.0 * GAP + MIN_REST { return None }
        // A floating card: GAP from the right edge, the header and the bottom (the caller leaves GAP to its left too).
        Some(Rect::from_min_max(pos2(full.right() - GAP - W, top + GAP), pos2(full.right() - GAP, full.bottom() - GAP)))
    }

    /// The banner colour for a person without a cover: from their picture, else the initials' background.
    pub(crate) fn banner_color(&mut self, ctx: &egui::Context, t: &Th, p: &Person) -> Color32 {
        let _ = self.photo_for(ctx, &p.id, &p.email); // decodes the picture, which notes its average colour
        [p.id.as_str(), p.email.as_str()].into_iter().find_map(|k| self.photos.avg_color(k)).map_or(t.avatar, banner_tint)
    }

    /// What Webex's directory said about `p` (asked once, the first time the panel shows them).
    pub(crate) fn person_details(&mut self, p: &Person) -> cloud::PersonInfo {
        let keys = [p.id.clone(), p.email.to_lowercase()];
        if let Some(i) = keys.iter().filter(|k| !k.is_empty()).find_map(|k| self.photos.person_info.get(k)) { return i.clone() }
        let key = if p.id.is_empty() { p.email.to_lowercase() } else { p.id.clone() };
        // Asked only while signed in, so an offline start asks again once connected.
        if let Some(c) = self.client.as_ref().filter(|_| !key.is_empty()) {
            if self.photos.info_asked.insert(key) { c.req(Req::PersonInfo { id: p.id.clone(), email: p.email.clone() }); }
        }
        cloud::PersonInfo::default()
    }

    /// Draws the panel in `r` for the 1:1 conversation `space` with `person`.
    pub(crate) fn profile_panel(&mut self, ui: &mut egui::Ui, t: &Th, space: &Space, person: Option<&Person>, r: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let bg = t.c(C::ProfilePanel);
        // The card: rounded on all corners, a soft shadow and a 1 pt border, set off from the conversation behind it.
        ui.painter().add(egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color: Color32::from_black_alpha(if t.light { 24 } else { 70 }) }.as_shape(r, RADIUS));
        ui.painter().rect_filled(r, RADIUS, bg);
        let p = ui.painter_at(r);
        let border = |p: &egui::Painter| { p.rect_stroke(r, RADIUS, Stroke::new(1.0_f32, t.sep), egui::StrokeKind::Inside); };
        let _ = ui.interact(r, ui.id().with("profile-panel"), Sense::click()); // clicks on the panel stay in it
        let Some(person) = person else {
            p.text(pos2(r.center().x, r.top() + 40.0), egui::Align2::CENTER_CENTER, tr("No profile information available"), F::Body.font(), t.text2);
            border(&p);
            return;
        };
        let person = self.live_person(person);
        // The banner: the cover cropped to fill, else the picture's colour.
        let top = egui::CornerRadius { nw: RADIUS as u8, ne: RADIUS as u8, sw: 0, se: 0 };
        let banner = Rect::from_min_size(r.min, Vec2::new(r.width(), BANNER));
        match self.cover_for(&ctx, &person.id, &person.email) {
            Some((tex, size)) => { egui::Image::from_texture(egui::load::SizedTexture::new(tex, banner.size())).uv(fill_uv(size, banner)).corner_radius(top).paint_at(ui, banner); }
            None => { let c = self.banner_color(&ctx, t, &person); p.rect_filled(banner, top, c); }
        }
        // Round buttons at the banner's top right, right to left: "…" (the person's menu), then the call.
        let me = person.id == self.me.id || (!person.email.is_empty() && person.email.eq_ignore_ascii_case(&self.me.email));
        let mut x = banner.right() - 12.0;
        let mut round = |s: &mut Self, ui: &mut egui::Ui, icon: &'static str, key: &str, tip: &str| -> egui::Response {
            let c = Rect::from_min_size(pos2(x - 32.0, banner.top() + 12.0), Vec2::splat(32.0));
            x -= 32.0 + 8.0;
            let resp = ui.interact(c, ui.id().with(("profile-panel-btn", key)), Sense::click());
            p.circle_filled(c.center(), 16.0, t.c(if resp.hovered() { C::ProfilePanelBannerButtonHover } else { C::ProfilePanelBannerButton }));
            s.icons.paint(ui, icon, Rect::from_center_size(c.center(), Vec2::splat(18.0)), Color32::WHITE);
            if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            resp.on_hover_text(tip)
        };
        let more = round(self, ui, "more-regular", "more", tr("More"));
        if more.clicked() { menu::menu_toggle(&ctx, MENU); }
        let more_rect = more.rect;
        if !me && self.person_callable(&person) && round(self, ui, "handset-regular", "call", tr("Call")).clicked() {
            match person.email.is_empty() {
                true => self.toast(cloud::locus::call_allowed("", None).err().unwrap_or_default(), now),
                false => self.act(Act::CallStart { email: person.email.clone(), name: person.name.clone(), video: false }, &ctx),
            }
        }
        let items = vec![
            Item::new("profile", tr("Show full profile")).icon("user-regular").entry(),
            Item::new("copy", tr("Copy email")).icon("copy-regular").enabled(!person.email.is_empty()).entry(),
        ];
        match menu::webex_menu(&ctx, &mut self.icons, t, MENU, more_rect, Side::Below, Align::Right, true, &items).as_deref() {
            Some("profile") => Self::contact_card_open(&ctx, &person),
            Some("copy") => { ctx.copy_text(person.email.clone()); self.toast(tr("Email copied"), now); }
            _ => {}
        }
        // The picture in a ring of the panel's colour, overlapping the banner, its presence dot at the lower right.
        let ac = pos2(r.left() + PAD + AVATAR / 2.0, banner.bottom() - RING);
        p.circle_filled(ac, AVATAR / 2.0 + RING, bg);
        let photo = self.photo_for(&ctx, &person.id, &person.email);
        let mut au = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(ac, Vec2::splat(AVATAR))));
        let geom = super::widgets::BadgeGeom { cx: 0.85, cy: 0.85, d: 0.2, ring: 5.0, always: false };
        super::widgets::avatar_photo_with(&mut au, &mut self.icons, t, &person.name, AVATAR, false, None, Some(&person.status), photo, geom);
        // Name, e-mail, status line.
        let (tx, tw) = (r.left() + PAD, r.width() - 2.0 * PAD);
        let mut y = ac.y + AVATAR / 2.0 + 12.0;
        let name = if person.name.is_empty() { space.title.as_str() } else { person.name.as_str() };
        super::chrome::fit_text(&p, tx, y + 13.0, name, super::widgets::semibold(20.0), t.text1, tw);
        y += 28.0;
        if !person.email.is_empty() { super::chrome::fit_text(&p, tx, y + 10.0, &person.email, F::Body.font(), t.text1, tw); y += 20.0; }
        let line = self.person_line(&person, super::chrome::now_ms());
        if !line.is_empty() { super::chrome::fit_text(&p, tx, y + 10.0, &line, F::Body.font(), t.text2, tw); y += 20.0; }
        y += 14.0;
        // The directory details Webex has, in a card: a small bold heading over each value.
        let info = self.person_details(&person);
        let mut rows: Vec<(&str, String)> = vec![];
        if !info.title.is_empty() { rows.push((tr("Job title"), info.title.clone())); }
        if !info.department.is_empty() { rows.push((tr("Department"), info.department.clone())); }
        if info.created_ms > 0 { rows.push((tr("Member since"), crate::i18n::format_date_time(info.created_ms, crate::i18n::DateStyle::Date))); }
        let button = Rect::from_min_size(pos2(tx, r.bottom() - PAD - 36.0), Vec2::new(tw, 36.0));
        if !rows.is_empty() {
            let card = Rect::from_min_size(pos2(tx, y), Vec2::new(tw, 12.0 + rows.len() as f32 * 44.0 + 4.0));
            let cp = ui.painter_at(Rect::from_min_max(r.min, pos2(r.right(), button.top() - 8.0)));
            cp.rect_filled(card, 8.0, t.c(C::ProfilePanelCard));
            let mut yy = card.top() + 12.0;
            for (head, val) in &rows {
                super::chrome::fit_text(&cp, card.left() + 12.0, yy + 8.0, head, super::widgets::semibold(12.0), t.text1, card.width() - 24.0);
                super::chrome::fit_text(&cp, card.left() + 12.0, yy + 26.0, val, F::Body.font(), t.text2, card.width() - 24.0);
                yy += 44.0;
            }
        }
        // "Show full profile": the contact card.
        let bresp = ui.interact(button, ui.id().with("profile-panel-full"), Sense::click());
        p.rect_filled(button, 8.0, t.c(if bresp.hovered() { C::ProfilePanelButtonHover } else { C::ProfilePanelButton }));
        p.text(button.center(), egui::Align2::CENTER_CENTER, tr("Show full profile"), F::Body.semibold(), t.text1);
        if bresp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
        if bresp.clicked() { Self::contact_card_open(&ctx, &person); }
        border(&p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_tint_keeps_mid_colours_and_tames_the_extremes() {
        let mid = Color32::from_rgb(90, 110, 160);
        assert_eq!(banner_tint(mid), mid);
        let lum = |c: Color32| { let [r, g, b, _] = c.to_array(); 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32 };
        assert!(lum(banner_tint(Color32::WHITE)) <= 151.0, "a white picture gives a banner the white buttons read on");
        assert!(lum(banner_tint(Color32::BLACK)) >= 59.0, "a black picture gives a banner apart from the dark panel");
    }

    #[test]
    fn the_cover_is_cropped_to_fill_the_banner() {
        let r = Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(340.0, 120.0));
        let uv = fill_uv([1000, 1000], r); // square picture, wide banner: a band across the middle
        assert_eq!((uv.left(), uv.right()), (0.0, 1.0));
        assert!((uv.height() - 120.0 / 340.0).abs() < 1e-5 && (uv.center().y - 0.5).abs() < 1e-5);
    }
}
