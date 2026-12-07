//! A person's card as a small popout beside what was clicked, for theme packages with `"popups": "flat"` (WebCord, Discord),
//! in place of the centred contact card (profile.rs): no backdrop, `user_popout.width` wide, `menu.radius` corners on the
//! `popout.background` surface, closed by Esc or a click outside.
//!
//! From the top: a banner (the person's cover, else a colour from their picture, as the profile panel does), small round
//! buttons on it (call, video call, "…"), the picture overlapping the banner with its presence shape, the name in bold, the
//! e-mail, the presence line, a card with the directory details Webex has (job title, department, member since; each only
//! when Webex gives it), and a "Message @name" field that opens the direct chat and sends what was typed. "…" holds the
//! other actions: open the chat, show the full profile (the direct chat with its profile panel), copy the e-mail.
use crate::*;
use crate::ui::theme::values::{C, L};
use super::menu::{self, Align, Item, Side};

const BANNER: f32 = 105.0;
const BANNER_FLAT: f32 = 60.0;
const AVATAR: f32 = 80.0;
const RING: f32 = 6.0;
const PAD: f32 = 16.0;
const FIELD_H: f32 = 40.0;
const MORE: &str = "user-popout-more";

fn anchor_key() -> egui::Id { egui::Id::new("user-popout-anchor") }
fn text_key() -> egui::Id { egui::Id::new("user-popout-text") }

/// The rect a person's card opens beside: the widget clicked this frame, else a point at the pointer, else the window's
/// centre.
pub(crate) fn click_anchor(ctx: &egui::Context) -> Rect {
    if let Some(r) = ctx.interaction_snapshot(|s| s.clicked).and_then(|id| ctx.read_response(id)).map(|r| r.rect) { return r }
    match ctx.input(|i| i.pointer.latest_pos()) {
        Some(p) => Rect::from_center_size(p, Vec2::splat(2.0)),
        None => Rect::from_center_size(ctx.screen_rect().center(), Vec2::ZERO),
    }
}

/// Remembers where the card opens (see [`click_anchor`]); `at` overrides it.
pub(crate) fn set_anchor(ctx: &egui::Context, at: Option<Rect>) {
    let r = at.unwrap_or_else(|| click_anchor(ctx));
    ctx.data_mut(|d| { d.insert_temp(anchor_key(), r); d.remove::<String>(text_key()); });
}

/// Where a popout of `size` goes beside `anchor` in `screen`: to its right with a gap of 8, else to its left, else over it;
/// its top on the anchor's top, moved up as far as needed to stay 8 inside the window.
pub(crate) fn place(anchor: Rect, size: Vec2, screen: Rect) -> Rect {
    const GAP: f32 = 8.0;
    let x = if anchor.right() + GAP + size.x <= screen.right() - GAP { anchor.right() + GAP }
        else if anchor.left() - GAP - size.x >= screen.left() + GAP { anchor.left() - GAP - size.x }
        else { (anchor.center().x - size.x / 2.0).clamp(screen.left() + GAP, (screen.right() - GAP - size.x).max(screen.left() + GAP)) };
    let y = anchor.top().min(screen.bottom() - GAP - size.y).max(screen.top() + GAP);
    Rect::from_min_size(pos2(x, y), size)
}

impl App {
    /// The direct chat with `p`, opened, with `text` sent in it; a new chat is created with the text as its first message.
    pub(crate) fn message_person(&mut self, p: &Person, text: String, now: f64) {
        let text = text.trim().to_string();
        let sent_here = |s: &mut Self| { if let (Some(id), false) = (s.selected.clone(), text.is_empty()) { s.post_to(id, text.clone()); } };
        if self.nav_open_chat(p) { return sent_here(self) }
        let who = if p.id.is_empty() { p.email.clone() } else { p.id.clone() };
        match &self.client {
            Some(c) if !who.is_empty() => {
                c.req(Req::Direct { who, text: text.clone(), invite: false });
                self.expect_direct_person(p);
                self.tab = Tab::Messaging; self.team_sel = None;
            }
            _ => { if self.open_or_create_direct(p, now) { sent_here(self) } }
        }
    }

    /// Draws the popout for `p`; true when it should close (Esc, a click outside, an action that leaves it).
    pub(crate) fn user_popout(&mut self, ctx: &egui::Context, t: &Th, p: &Person, now: f64) -> bool {
        let p = self.live_person(p);
        let anchor = ctx.data(|d| d.get_temp::<Rect>(anchor_key())).unwrap_or_else(|| Rect::from_center_size(ctx.screen_rect().center(), Vec2::ZERO));
        let me = p.id == self.me.id || (!p.email.is_empty() && p.email.eq_ignore_ascii_case(&self.me.email));
        let w = L::UserPopoutWidth.get();
        let cover = self.cover_for(ctx, &p.id, &p.email);
        let bh = if cover.is_some() { BANNER } else { BANNER_FLAT };
        let line = self.person_line(&p, super::chrome::now_ms());
        let info = self.person_details(&p);
        let mut rows: Vec<(&str, String)> = vec![];
        if !info.title.is_empty() { rows.push((tr("Job title"), info.title.clone())); }
        if !info.department.is_empty() { rows.push((tr("Department"), info.department.clone())); }
        if info.created_ms > 0 { rows.push((tr("Member since"), crate::i18n::format_date_time(info.created_ms, crate::i18n::DateStyle::Date))); }
        let card_h = if rows.is_empty() { 0.0 } else { 12.0 + rows.len() as f32 * 44.0 + 4.0 + 12.0 };
        let h = bh + AVATAR / 2.0 - RING + 12.0 + 26.0 + if p.email.is_empty() { 0.0 } else { 20.0 } + if line.is_empty() { 0.0 } else { 20.0 } + 12.0
            + card_h + if me { 4.0 } else { FIELD_H + PAD };
        let outer = place(anchor, Vec2::new(w, h), ctx.screen_rect());
        let bg = t.c(C::Popout);
        let rad = L::MenuRadius.get().max(8.0);
        let mut close = false;
        let mut more_rect = Rect::NOTHING;
        let name = if p.name.is_empty() { p.email.clone() } else { p.name.clone() };
        egui::Area::new(egui::Id::new("user-popout")).fixed_pos(outer.min).order(egui::Order::Foreground).show(ctx, |ui| {
            ui.set_clip_rect(outer.expand(24.0));
            let _ = ui.allocate_exact_size(outer.size(), Sense::click()); // clicks on the card stay in it
            let pt = ui.painter().clone();
            pt.add(egui::Shadow { offset: [0, 8], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 61 }) }.as_shape(outer, rad));
            pt.rect_filled(outer, rad, bg);
            // The banner: the cover cropped to fill, else the picture's colour.
            let top = egui::CornerRadius { nw: rad as u8, ne: rad as u8, sw: 0, se: 0 };
            let banner = Rect::from_min_size(outer.min, Vec2::new(w, bh));
            match cover {
                Some((tex, size)) => { egui::Image::from_texture(egui::load::SizedTexture::new(tex, banner.size())).uv(super::profile_panel::fill_uv(size, banner)).corner_radius(top).paint_at(ui, banner); }
                None => { let c = self.banner_color(ctx, t, &p); pt.rect_filled(banner, top, c); }
            }
            // Small round buttons at the banner's top right, right to left: "…", then the video call and the call.
            let mut x = banner.right() - 8.0;
            let mut round = |s: &mut Self, ui: &mut egui::Ui, icon: &'static str, key: &str, tip: &str| -> egui::Response {
                let c = Rect::from_min_size(pos2(x - 28.0, banner.top() + 8.0), Vec2::splat(28.0));
                x -= 28.0 + 6.0;
                let resp = ui.interact(c, egui::Id::new(("user-popout-btn", key)), Sense::click());
                pt.circle_filled(c.center(), 14.0, t.c(if resp.hovered() { C::ProfilePanelBannerButtonHover } else { C::ProfilePanelBannerButton }));
                s.icons.paint(ui, icon, Rect::from_center_size(c.center(), Vec2::splat(16.0)), Color32::WHITE);
                if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
                resp.on_hover_text(tip)
            };
            let more = round(self, ui, "more-regular", "more", tr("More"));
            if more.clicked() { menu::menu_toggle(ctx, MORE); }
            more_rect = more.rect;
            if !me && self.person_callable(&p) {
                let call = |s: &mut Self, video: bool| match p.email.is_empty() {
                    true => s.toast(cloud::locus::call_allowed("", None).err().unwrap_or_default(), now),
                    false => s.act(Act::CallStart { email: p.email.clone(), name: p.name.clone(), video }, ctx),
                };
                if round(self, ui, "video-regular", "video", tr("Video call")).clicked() { call(self, true); close = true; }
                if round(self, ui, "handset-regular", "call", tr("Call")).clicked() { call(self, false); close = true; }
            }
            // The picture in a ring of the card's colour, overlapping the banner, its presence shape at the lower right.
            let ac = pos2(outer.left() + PAD + AVATAR / 2.0, banner.bottom());
            pt.circle_filled(ac, AVATAR / 2.0 + RING, bg);
            let photo = self.photo_for(ctx, &p.id, &p.email);
            let mut au = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(ac, Vec2::splat(AVATAR))));
            let geom = super::widgets::BadgeGeom { cx: 0.85, cy: 0.85, d: 0.2, ring: 5.0, always: false };
            super::widgets::avatar_photo_with(&mut au, &mut self.icons, t, &name, AVATAR, false, None, Some(&p.status), photo, geom);
            // Name (bold), e-mail, presence line.
            let (tx, tw) = (outer.left() + PAD, w - 2.0 * PAD);
            let mut y = ac.y + AVATAR / 2.0 + 12.0 - RING;
            super::chrome::fit_text(&pt, tx, y + 13.0, &name, super::widgets::semibold(20.0), t.text1, tw);
            y += 26.0;
            if !p.email.is_empty() { super::chrome::fit_text(&pt, tx, y + 10.0, &p.email, F::Body.font(), t.text1, tw); y += 20.0; }
            if !line.is_empty() { super::chrome::fit_text(&pt, tx, y + 10.0, &line, F::Body.font(), t.text2, tw); y += 20.0; }
            y += 12.0;
            // The directory details Webex has, as small sections in a card.
            if !rows.is_empty() {
                let card = Rect::from_min_size(pos2(tx, y), Vec2::new(tw, card_h - 12.0));
                pt.rect_filled(card, 8.0, t.c(C::PopoutCard));
                let mut yy = card.top() + 12.0;
                for (head, val) in &rows {
                    super::chrome::fit_text(&pt, card.left() + 12.0, yy + 8.0, head, super::widgets::semibold(12.0), t.text1, card.width() - 24.0);
                    super::chrome::fit_text(&pt, card.left() + 12.0, yy + 26.0, val, F::Body.font(), t.text2, card.width() - 24.0);
                    yy += 44.0;
                }
                y = card.bottom() + 12.0;
            }
            // "Message @name": Enter opens the direct chat and sends the text.
            if !me {
                let fr = Rect::from_min_size(pos2(tx, y), Vec2::new(tw, FIELD_H));
                pt.rect_filled(fr, L::SelectRadius.get(), t.c(C::SelectBackground));
                let mut text: String = ctx.data(|d| d.get_temp(text_key())).unwrap_or_default();
                let mut fu = ui.new_child(egui::UiBuilder::new().max_rect(fr.shrink2(Vec2::new(12.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                let hint = crate::trq!("Message @{{0}}", p.name.split_whitespace().next().unwrap_or(&name));
                let te = fu.add(egui::TextEdit::singleline(&mut text).frame(false).desired_width(fr.width() - 24.0).font(F::Body.font())
                    .text_color(t.c(C::SelectText)).hint_text(RichText::new(hint).color(t.text2)).id(egui::Id::new("user-popout-field")));
                if te.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) && !text.trim().is_empty() {
                    let msg = std::mem::take(&mut text);
                    self.message_person(&p, msg, now);
                    close = true;
                }
                ctx.data_mut(|d| d.insert_temp(text_key(), text));
            }
        });
        let items = vec![
            Item::new("chat", tr("Message")).icon("chat-regular").enabled(!me).entry(),
            Item::new("profile", tr("Show full profile")).icon("user-regular").entry(),
            menu::Entry::Sep,
            Item::new("copy", tr("Copy email")).icon("copy-regular").enabled(!p.email.is_empty()).entry(),
        ];
        match menu::webex_menu(ctx, &mut self.icons, t, MORE, more_rect, Side::Below, Align::Left, false, &items).as_deref() {
            Some("chat") => { self.open_or_create_direct(&p, now); close = true; }
            Some("profile") => { // the direct chat with its profile panel beside the messages
                if self.open_or_create_direct(&p, now) { self.settings["profile_panel"] = serde_json::json!(true); }
                close = true;
            }
            Some("copy") => { ctx.copy_text(p.email.clone()); self.toast(tr("Email copied"), now); }
            _ => {}
        }
        let more_open = menu::menu_is_open(ctx, MORE);
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !more_open { close = true; }
        if let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
            let in_menu = menu::menu_body(ctx, MORE).is_some_and(|b| more_open && b.contains(pos));
            if !outer.expand(2.0).contains(pos) && !in_menu && !anchor.contains(pos) { close = true; }
        }
        if close { menu::menu_close(ctx, MORE); ctx.data_mut(|d| d.remove::<String>(text_key())); }
        close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popout_opens_beside_what_was_clicked() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1200.0, 800.0));
        let size = Vec2::new(300.0, 400.0);
        // An avatar in the message list: to its right, top aligned with it.
        let avatar = Rect::from_min_size(pos2(320.0, 200.0), Vec2::splat(40.0));
        assert_eq!(place(avatar, size, screen).min, pos2(368.0, 200.0));
        // A member near the right edge: to its left.
        let member = Rect::from_min_size(pos2(1000.0, 100.0), Vec2::new(180.0, 40.0));
        assert_eq!(place(member, size, screen).right(), 992.0);
        // Low in the window: moved up to stay inside.
        let low = Rect::from_min_size(pos2(320.0, 700.0), Vec2::splat(40.0));
        assert_eq!(place(low, size, screen).bottom(), 792.0);
    }
}
