//! Settings > My Account and Settings > Profiles: the first rows of the grouped navigation in the chat themes (WebCord,
//! Discord), laid out like Discord's pages of the same names. The default theme keeps its "Edit profile" dialog.
//!
//! My Account: a card with your banner (your Webex cover, else a colour from your picture), your picture overlapping it with
//! your presence, your name in bold and an "Edit User Profile" button (opens Profiles); inside it a darker card with your
//! display name (with "Edit"), e-mail; then what Webex's directory says about you (job title, department, member since; each
//! only when Webex gives it) and Sign Out.
//!
//! Profiles: the form at the left (display name; the picture and banner come from Webex, which Webox can't change), a live
//! preview of your card at the right, and Discord's "Careful — you have unsaved changes!" bar with Reset / Save Changes at
//! the page's bottom while the form differs from what Webex has. Save sends `Req::SetDisplayName`.
use super::{nav::Page, pill};
use crate::ui::theme::values::C;
use crate::*;

/// The profile editor's values.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Draft { pub name: String }

/// The profile form: what Webex has (`saved`) and what is being edited.
#[derive(Clone, Debug, Default)]
pub(crate) struct Form { saved: Draft, edit: Draft }

impl Form {
    /// Webex's current values. While nothing is edited the form follows them; an edit in progress keeps its values.
    pub(crate) fn sync(&mut self, now: Draft) {
        if !self.dirty() { self.edit = now.clone(); }
        self.saved = now;
    }
    /// Whether the form differs from what Webex has (spaces at the ends don't count).
    pub(crate) fn dirty(&self) -> bool { self.edit.name.trim() != self.saved.name.trim() }
    /// Whether "Save Changes" may go: something changed and the name is not empty.
    pub(crate) fn can_save(&self) -> bool { self.dirty() && !self.edit.name.trim().is_empty() }
    /// Back to what Webex has.
    pub(crate) fn reset(&mut self) { self.edit = self.saved.clone(); }
    /// The new display name to send, when Save may go; the form then counts as saved.
    pub(crate) fn save(&mut self) -> Option<String> {
        if !self.can_save() { return None }
        let name = self.edit.name.trim().to_string();
        self.edit.name = name.clone();
        self.saved = self.edit.clone();
        Some(name)
    }
}

const FORM_ID: &str = "settings-profile-form";
const CARD_RADIUS: f32 = 8.0;
const BANNER: f32 = 100.0;
const AVATAR: f32 = 80.0;
const RING: f32 = 6.0;
const PREVIEW_W: f32 = 300.0;
/// The unsaved-changes bar's height.
pub(super) const BAR_H: f32 = 52.0;

fn form(ctx: &egui::Context) -> Form { ctx.data(|d| d.get_temp(egui::Id::new(FORM_ID))).unwrap_or_default() }
fn store(ctx: &egui::Context, f: Form) { ctx.data_mut(|d| d.insert_temp(egui::Id::new(FORM_ID), f)); }
/// Opens another settings page at the next frame.
fn goto(ctx: &egui::Context, p: Page) { ctx.data_mut(|d| d.insert_temp(egui::Id::new("settings-goto"), p)); }

impl App {
    /// Screenshot runs: `WEBOX_SHOT_PROFILE_NAME=<text>` starts the Profiles form with that name typed in (the unsaved bar).
    pub(super) fn shot_profile_edit(&self, ctx: &egui::Context) {
        if let Ok(n) = std::env::var("WEBOX_SHOT_PROFILE_NAME") {
            let saved = Draft { name: self.me.name.clone() };
            store(ctx, Form { saved, edit: Draft { name: n } });
        }
    }

    /// The banner of your card in `r` (top corners rounded `rad`): your cover cropped to fill, else your picture's colour.
    fn my_banner(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, rad: f32) {
        let ctx = ui.ctx().clone();
        let top = egui::CornerRadius { nw: rad as u8, ne: rad as u8, sw: 0, se: 0 };
        match self.my_cover(&ctx) {
            Some((tex, size)) => { egui::Image::from_texture(egui::load::SizedTexture::new(tex, r.size())).uv(crate::ui::profile_panel::fill_uv(size, r)).corner_radius(top).paint_at(ui, r); }
            None => { let me = self.me.clone(); let c = self.banner_color(&ctx, t, &me); ui.painter().rect_filled(r, top, c); }
        }
    }

    /// Your picture (`size`) centred on `c` in a ring of `ring_bg`, with your presence.
    fn my_avatar(&mut self, ui: &mut egui::Ui, t: &Th, c: egui::Pos2, size: f32, ring_bg: Color32, name: &str) {
        let ctx = ui.ctx().clone();
        let me = self.live_person(&self.me.clone());
        ui.painter().circle_filled(c, size / 2.0 + RING, ring_bg);
        let photo = self.photo_for(&ctx, &me.id, &me.email);
        let mut au = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(c, Vec2::splat(size))));
        let geom = crate::ui::widgets::BadgeGeom { cx: 0.85, cy: 0.85, d: 0.2, ring: 5.0, always: false };
        crate::ui::widgets::avatar_photo_with(&mut au, &mut self.icons, t, name, size, false, None, Some(&me.status), photo, geom);
    }

    /// Settings > My Account.
    pub(super) fn page_account(&mut self, ui: &mut egui::Ui, t: &Th) {
        let ctx = ui.ctx().clone();
        let w = ui.available_width();
        let name = if self.me.name.is_empty() { self.me.email.clone() } else { self.me.name.clone() };
        let email = self.me.email.clone();
        // (label, value, Edit opens Profiles): only what Webex has.
        let mut rows: Vec<(&str, String, bool)> = vec![(tr("Display name"), self.me.name.clone(), true)];
        if !email.is_empty() { rows.push((tr("Email"), email.clone(), false)); }
        let inner_h = 16.0 + rows.len() as f32 * 64.0 - 24.0 + 16.0;
        let head_h = 72.0;
        let (card, _) = ui.allocate_exact_size(Vec2::new(w, BANNER + head_h + inner_h + 16.0), Sense::hover());
        let outer_bg = t.c(C::Popout);
        ui.painter().rect_filled(card, CARD_RADIUS, outer_bg);
        self.my_banner(ui, t, Rect::from_min_size(card.min, Vec2::new(w, BANNER)), CARD_RADIUS);
        // The picture overlapping the banner, the name beside it, "Edit User Profile" at the right.
        let ac = pos2(card.left() + 16.0 + AVATAR / 2.0, card.top() + BANNER + 4.0);
        self.my_avatar(ui, t, ac, AVATAR, outer_bg, &name);
        let row_y = card.top() + BANNER + 36.0;
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(pos2(card.left(), row_y - 16.0), pos2(card.right() - 16.0, row_y + 16.0)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)));
        if pill::button(&mut bu, t, tr("Edit User Profile"), true, true, true).clicked() { goto(&ctx, Page::Profiles); }
        let name_x = ac.x + AVATAR / 2.0 + 16.0;
        let name_room = (bu.min_rect().left() - 16.0 - name_x).max(40.0);
        crate::ui::chrome::fit_text(ui.painter(), name_x, row_y, &name, crate::ui::widgets::bold(20.0), t.text1, name_room);
        // The inner card with the account's rows.
        let inner = Rect::from_min_size(pos2(card.left() + 16.0, card.top() + BANNER + head_h), Vec2::new(w - 32.0, inner_h));
        ui.painter().rect_filled(inner, CARD_RADIUS, t.c(C::SettingsSidebar));
        let mut y = inner.top() + 16.0;
        for (label, value, edit) in &rows {
            let r = Rect::from_min_size(pos2(inner.left() + 16.0, y), Vec2::new(inner.width() - 32.0, 40.0));
            let mut room = r.width();
            if *edit {
                let mut eu = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
                if pill::button(&mut eu, t, tr("Edit"), true, true, false).clicked() { goto(&ctx, Page::Profiles); }
                room = eu.min_rect().left() - r.left() - 12.0;
            }
            crate::ui::chrome::fit_text(ui.painter(), r.left(), r.top() + 8.0, &label.to_uppercase(), crate::ui::widgets::bold(12.0), t.text2, room);
            let v = if value.is_empty() { "—" } else { value.as_str() };
            crate::ui::chrome::fit_text(ui.painter(), r.left(), r.top() + 28.0, v, F::Body.font(), t.text1, room);
            y += 64.0;
        }
        // What Webex's directory says about you.
        let me = self.me.clone();
        let info = self.person_details(&me);
        let mut facts: Vec<(&str, String)> = vec![];
        if !info.title.is_empty() { facts.push((tr("Job title"), info.title.clone())); }
        if !info.department.is_empty() { facts.push((tr("Department"), info.department.clone())); }
        if info.created_ms > 0 { facts.push((tr("Member since"), crate::i18n::format_date_time(info.created_ms, crate::i18n::DateStyle::Date))); }
        if !facts.is_empty() {
            pill::section(ui, t, tr("Account"), "", false, |ui| {
                for (k, v) in &facts {
                    ui.label(RichText::new(*k).font(F::Body.semibold()).color(t.text1));
                    ui.label(RichText::new(v).font(F::Body.font()).color(t.text2));
                    ui.add_space(12.0);
                }
            });
        }
        let signed_in = self.client.is_some();
        let mut sign = false;
        pill::section(ui, t, if signed_in { tr("Sign Out") } else { tr("Sign In") }, "", false, |ui| {
            sign = pill::button(ui, t, if signed_in { tr("Sign Out") } else { tr("Sign In") }, true, true, false).clicked();
        });
        if sign {
            if signed_in { self.sc.sign_out_ask = true; } else { self.need_login = true; self.login_error.clear(); }
        }
    }

    /// Settings > Profiles: the form at the left, the preview at the right (below the form when the page is narrow).
    pub(super) fn page_profiles(&mut self, ui: &mut egui::Ui, t: &Th, now: f64) {
        let ctx = ui.ctx().clone();
        let mut f = form(&ctx);
        f.sync(Draft { name: self.me.name.clone() });
        let w = ui.available_width();
        let side = w >= PREVIEW_W + 24.0 + 280.0;
        let form_w = if side { w - PREVIEW_W - 24.0 } else { w };
        let top = ui.cursor().min;
        let mut fu = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(top, Vec2::new(form_w, f32::INFINITY))).layout(egui::Layout::top_down(egui::Align::Min)));
        fu.spacing_mut().item_spacing.y = 0.0;
        pill::section(&mut fu, t, tr("Display name"), "", true, |ui| {
            pill::text_field(ui, t, &mut f.edit.name, &self.me.email, form_w);
        });
        pill::section(&mut fu, t, tr("Profile picture"), tr("Your picture and banner come from your Webex account. Webox shows them but can't change them."), false, |_| {});
        let form_bottom = fu.min_rect().bottom();
        let shown = if f.edit.name.trim().is_empty() { self.me.email.clone() } else { f.edit.name.trim().to_string() };
        let preview_at = if side { pos2(top.x + form_w + 24.0, top.y) } else { pos2(top.x, form_bottom + 24.0) };
        let pr = self.profile_preview(ui, t, preview_at, &shown, now);
        let bottom = if side { form_bottom.max(pr.bottom()) } else { pr.bottom() };
        ui.allocate_rect(Rect::from_min_max(top, pos2(top.x + w, bottom)), Sense::hover());
        store(&ctx, f);
    }

    /// Your card as others see it in the person popout, with `name` as edited; gives its rect.
    fn profile_preview(&mut self, ui: &mut egui::Ui, t: &Th, at: egui::Pos2, name: &str, _now: f64) -> Rect {
        let me = self.live_person(&self.me.clone());
        let line = self.person_line(&me, crate::ui::chrome::now_ms());
        let h = BANNER + AVATAR / 2.0 - RING + 12.0 + 26.0 + if me.email.is_empty() { 0.0 } else { 20.0 } + if line.is_empty() { 0.0 } else { 20.0 } + 16.0;
        let r = Rect::from_min_size(at, Vec2::new(PREVIEW_W, h));
        let caps = pill::caps_galley(ui, t, tr("Preview"), PREVIEW_W);
        let card = Rect::from_min_max(pos2(r.left(), r.top() + caps.size().y + 8.0), pos2(r.right(), r.bottom() + caps.size().y + 8.0));
        ui.painter().galley(r.min, caps, t.text2);
        let bg = t.c(C::Popout);
        ui.painter().add(egui::Shadow { offset: [0, 8], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 61 }) }.as_shape(card, CARD_RADIUS));
        ui.painter().rect_filled(card, CARD_RADIUS, bg);
        self.my_banner(ui, t, Rect::from_min_size(card.min, Vec2::new(PREVIEW_W, BANNER)), CARD_RADIUS);
        let ac = pos2(card.left() + 16.0 + AVATAR / 2.0, card.top() + BANNER);
        self.my_avatar(ui, t, ac, AVATAR, bg, name);
        let (tx, tw) = (card.left() + 16.0, PREVIEW_W - 32.0);
        let mut y = ac.y + AVATAR / 2.0 + 12.0 - RING;
        crate::ui::chrome::fit_text(ui.painter(), tx, y + 13.0, name, crate::ui::widgets::semibold(20.0), t.text1, tw);
        y += 26.0;
        if !me.email.is_empty() { crate::ui::chrome::fit_text(ui.painter(), tx, y + 10.0, &me.email, F::Body.font(), t.text1, tw); y += 20.0; }
        if !line.is_empty() { crate::ui::chrome::fit_text(ui.painter(), tx, y + 10.0, &line, F::Body.font(), t.text2, tw); }
        card
    }

    /// Discord's unsaved-changes bar at the bottom of `area` while the Profiles form differs from what Webex has: Reset and
    /// Save Changes. Draws nothing otherwise.
    pub(super) fn profiles_unsaved_bar(&mut self, ui: &mut egui::Ui, t: &Th, area: Rect, now: f64) {
        let ctx = ui.ctx().clone();
        let mut f = form(&ctx);
        if !f.dirty() { return }
        let bar = Rect::from_min_size(pos2(area.left(), area.bottom() - BAR_H - 20.0), Vec2::new(area.width(), BAR_H));
        ui.painter().add(egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(80) }.as_shape(bar, 6.0));
        ui.painter().rect_filled(bar, 6.0, t.c(C::Popout));
        let _ = ui.interact(bar, egui::Id::new("settings-unsaved-bar"), Sense::click()); // clicks on the bar stay in it
        let mut bu = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(Vec2::new(12.0, 10.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
        bu.spacing_mut().item_spacing.x = 12.0;
        let save = save_button(&mut bu, t, tr("Save Changes"), f.can_save());
        let reset = bu.add(egui::Label::new(RichText::new(tr("Reset")).font(F::Body.semibold()).color(t.text1)).sense(Sense::click()));
        if reset.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
        let room = bu.min_rect().left() - bar.left() - 24.0;
        crate::ui::chrome::fit_text(ui.painter(), bar.left() + 16.0, bar.center().y, tr("Careful — you have unsaved changes!"), F::Body.semibold(), t.text1, room);
        if reset.clicked() { f.reset(); }
        if save.clicked() {
            if let Some(name) = f.save() {
                self.me.name = name.clone();
                match &self.client { Some(c) => c.req(Req::SetDisplayName(name)), None => self.toast(tr("Saved on this computer only: you are not signed in."), now) }
            }
        }
        store(&ctx, f);
    }
}

/// Discord's green "Save Changes" button.
fn save_button(ui: &mut egui::Ui, t: &Th, label: &str, enabled: bool) -> egui::Response {
    let font = crate::ui::widgets::semibold(14.0);
    let w = ui.fonts(|f| f.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x) + 32.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    let g = t.c(C::SettingsToggleOn);
    let fill = if !enabled { alpha(g, 0.5) } else if resp.is_pointer_button_down_on() { pill::mix(g, Color32::BLACK, 0.25) } else if resp.hovered() { pill::mix(g, Color32::BLACK, 0.12) } else { g };
    ui.painter().rect_filled(r, 4.0, fill);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, font, if enabled { Color32::WHITE } else { alpha(Color32::WHITE, 0.5) });
    if enabled && resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(n: &str) -> Draft { Draft { name: n.into() } }

    #[test]
    fn the_form_follows_webex_until_something_is_edited() {
        let mut f = Form::default();
        f.sync(draft("Ada Lovelace"));
        assert!(!f.dirty() && !f.can_save());
        f.sync(draft("Ada King")); // renamed elsewhere: taken over
        assert_eq!(f.edit.name, "Ada King");
        f.edit.name = "Ada".into();
        assert!(f.dirty() && f.can_save());
        f.sync(draft("Countess Ada")); // an edit in progress stays
        assert_eq!(f.edit.name, "Ada");
        assert!(f.dirty());
    }

    #[test]
    fn spaces_at_the_ends_are_no_change_and_an_empty_name_cant_be_saved() {
        let mut f = Form::default();
        f.sync(draft("Ada"));
        f.edit.name = "  Ada ".into();
        assert!(!f.dirty(), "only spaces");
        f.edit.name = "   ".into();
        assert!(f.dirty() && !f.can_save(), "empty");
        assert_eq!(f.save(), None);
    }

    #[test]
    fn reset_brings_back_what_webex_has() {
        let mut f = Form::default();
        f.sync(draft("Ada"));
        f.edit.name = "Grace".into();
        f.reset();
        assert!(!f.dirty());
        assert_eq!(f.edit.name, "Ada");
    }

    #[test]
    fn save_sends_the_trimmed_name_once_and_clears_the_bar() {
        let mut f = Form::default();
        f.sync(draft("Ada"));
        f.edit.name = " Grace Hopper ".into();
        assert_eq!(f.save().as_deref(), Some("Grace Hopper"));
        assert!(!f.dirty(), "saved");
        assert_eq!(f.save(), None, "nothing left to send");
        f.sync(draft("Grace Hopper")); // Webex's answer
        assert!(!f.dirty());
        // Webex kept the old name (an organisation that manages names): the form follows it, no bar.
        f.sync(draft("Ada"));
        assert!(!f.dirty());
        assert_eq!(f.edit.name, "Ada");
    }
}
