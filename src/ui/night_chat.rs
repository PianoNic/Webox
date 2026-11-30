//! Night Chat (docs/data-api.md §9): the first theme on the theming engine, shipped in the tree as data until theme
//! packages exist. It is a layout (`layout/night_chat.json`: a server bar of teams and favourite spaces, a resizable space
//! list with DM rows and the self panel, the conversation with the header as a bar and cozy rows) plus its own dark palette, sizes,
//! flat cards and the compact density. Chosen in Settings > Appearance > Layout (`ui_layout` = "night-chat"); high contrast keeps its own
//! colours (theming engine decision 6) but the layout still applies.
use eframe::egui::{self, Color32};

/// The layout file.
pub(crate) const LAYOUT: &str = include_str!("layout/night_chat.json");
/// The settings key and its value.
pub(crate) const KEY: &str = "ui_layout";
pub(crate) const ID: &str = "night-chat";

/// Whether Night Chat is chosen.
pub(crate) fn active(settings: &serde_json::Value) -> bool { settings.get(KEY).and_then(|v| v.as_str()) == Some(ID) }

const fn rgb(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

/// Night Chat's palette over a dark theme: neutral dark greys, its own indigo accent. The surfaces from dark to light: the
/// server bar, the space list and the window (#121214), the conversation and the side column (#1a1a1e), the self panel
/// (#202024), the composer (#222327); hovers, selections and borders are a neutral grey (#97979f) at 12 / 20 / 12 %.
pub(crate) fn recolour(t: &mut crate::Th) {
    let grey = |a: f32| crate::alpha(rgb(0x97979F), a);
    let (lowest, lower, low, highest) = (rgb(0x121214), rgb(0x1A1A1E), rgb(0x202024), rgb(0x2C2D32));
    t.win = lowest; t.win_b = lowest; t.top = lowest;
    t.card = lowest; t.card_b = lowest;
    t.conv = lower; t.conv_b = lower; t.composer = rgb(0x222327);
    t.text1 = rgb(0xEFEFF1); t.text2 = rgb(0x96979E);
    t.accent = rgb(0x6E7BF2); t.unread = t.accent; t.focus = t.accent; t.link = rgb(0x8C97F5);
    t.selected = grey(0.20); t.hover = grey(0.12); t.pill = grey(0.12); t.rail_sel = grey(0.20); t.tab_on = grey(0.20);
    t.search = low; t.toast_bg = highest; t.sep = grey(0.12); t.outline = grey(0.12);
    t.green = rgb(0x45A366); t.badge = rgb(0xE5484D);
    t.banner_a = lower; t.banner_b = lower;
}

/// Night Chat's sizes (pt), shared by its views.
pub(crate) mod size {
    /// The space list card (its 1 pt left border included): default, narrowest, widest; with the 72 pt server bar 375, 264
    /// and 432.
    pub const LIST: f32 = 303.0;
    pub const LIST_MIN: f32 = 192.0;
    pub const LIST_MAX: f32 = 360.0;
    /// The space list card's top-left corner.
    pub const LIST_CORNER: f32 = 12.0;
    /// The self panel: 56 inside its 1 pt border, 8 from the list's sides and bottom.
    pub const PANEL: f32 = 58.0;
    pub const INSET: f32 = 8.0;
    /// Icon buttons (chat header, self panel, composer): 32 square with a 20 icon, 8 apart, corner 8.
    pub const BUTTON: f32 = 32.0;
    pub const BUTTON_ICON: f32 = 20.0;
    pub const BUTTON_GAP: f32 = 8.0;
}

/// Presence dots: online, idle, do not disturb.
pub(crate) const ONLINE: Color32 = rgb(0x45A366);
pub(crate) const IDLE: Color32 = rgb(0xFFC04E);
pub(crate) const DND: Color32 = rgb(0xDA3E44);
/// The self panel's fill and its border (#97979f at 4 % over it).
pub(crate) const PANEL_FILL: Color32 = rgb(0x202024);
pub(crate) const BORDER_MUTED: Color32 = rgb(0x252529);
/// A button's hover fill (#97979f at 16 %).
pub(crate) fn button_hover() -> Color32 { crate::alpha(rgb(0x97979F), 0.16) }

/// The thin scroll bar of the side lists for the scroll areas `ui` shows next: an 8 pt gutter with a 4 pt thumb (#5f606a,
/// at least 40 long) and no track, shown only while the area is hovered or scrolled.
pub(crate) fn thin_scroll(ui: &mut egui::Ui) {
    let s = &mut ui.spacing_mut().scroll;
    *s = egui::style::ScrollStyle::thin();
    s.floating = true;
    s.bar_width = 4.0; s.floating_width = 4.0; s.floating_allocated_width = 0.0;
    s.bar_inner_margin = 2.0; s.bar_outer_margin = 2.0; s.handle_min_length = 40.0;
    s.dormant_background_opacity = 0.0; s.active_background_opacity = 0.0; s.interact_background_opacity = 0.0;
    s.dormant_handle_opacity = 0.0; s.active_handle_opacity = 1.0; s.interact_handle_opacity = 1.0;
    s.foreground_color = false;
    let w = &mut ui.visuals_mut().widgets;
    let thumb = crate::ui::theme::values::C::ScrollThinHandle.fixed();
    for v in [&mut w.inactive, &mut w.hovered, &mut w.active] { v.bg_fill = thumb; v.corner_radius = egui::CornerRadius::same(2); }
}

thread_local! { static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

/// Whether Night Chat is the active layout, for drawing code without the app at hand (avatars, list rows, the composer's
/// metrics). Set with the theme values when the layout switches; per thread like them (the UI runs on one thread).
pub(crate) fn on() -> bool { ON.with(|c| c.get()) }

/// The theme values Night Chat sets beyond colours (cleared again when it is switched off).
pub(crate) fn apply_values(on: bool) {
    use crate::ui::theme::values::{reset, set, Value};
    reset();
    ON.with(|c| c.set(on));
    // Flat cards: the space list draws its own rounded corner and border (ui/messaging.rs).
    if on { set("card.radius", Value::Px(0.0)); }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_layout_loads() {
        let (l, _) = crate::ui::layout::load(super::LAYOUT).expect("Night Chat's layout is valid");
        assert_eq!(l.id, super::ID);
    }

    #[test]
    fn its_sizes_follow_the_layout_switch() {
        use crate::ui::theme::density::{ListRow, NIGHT_CHAT};
        super::apply_values(true);
        assert!(super::on());
        assert_eq!(ListRow::current(false), NIGHT_CHAT);
        assert_eq!((NIGHT_CHAT.h, NIGHT_CHAT.pitch, NIGHT_CHAT.avatar, NIGHT_CHAT.text_x), (42.0, 44.0, 32.0, 52.0));
        // The presence dot on a 32 pt avatar: 10 pt at (22, 22) in a 16 pt cut-out.
        let g = crate::ui::widgets::BadgeGeom::night(32.0);
        assert_eq!((g.cx * 32.0 - g.d * 16.0, g.d * 32.0, g.d * 16.0 + g.ring), (22.0, 10.0, 8.0));
        super::apply_values(false);
        assert!(!super::on());
        assert_ne!(ListRow::current(false), NIGHT_CHAT);
    }

    #[test]
    fn only_the_setting_switches_it_on() {
        assert!(super::active(&serde_json::json!({"ui_layout": "night-chat"})));
        assert!(!super::active(&serde_json::json!({"ui_layout": "webex"})));
        assert!(!super::active(&serde_json::json!({})));
    }
}
