//! Night Chat (docs/data-api.md §9): the first theme on the theming engine, shipped in the tree as data until theme
//! packages exist. It is a layout (`layout/night_chat.json`: a server bar of teams and favourite spaces, a resizable space
//! list with one-line rows, the conversation with the header as a bar) plus its own dark palette, card radius and the
//! compact density. Chosen in Settings > Appearance > Layout (`ui_layout` = "night-chat"); high contrast keeps its own
//! colours (theming engine decision 6) but the layout still applies.
use eframe::egui::Color32;

/// The layout file.
pub(crate) const LAYOUT: &str = include_str!("layout/night_chat.json");
/// The settings key and its value.
pub(crate) const KEY: &str = "ui_layout";
pub(crate) const ID: &str = "night-chat";

/// Whether Night Chat is chosen.
pub(crate) fn active(settings: &serde_json::Value) -> bool { settings.get(KEY).and_then(|v| v.as_str()) == Some(ID) }

const fn rgb(v: u32) -> Color32 { Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8) }

/// Night Chat's palette over a dark theme: dark greys, its own indigo accent.
pub(crate) fn recolour(t: &mut crate::Th) {
    let white = |a: f32| crate::alpha(Color32::WHITE, a);
    let (bar, side, content, high) = (rgb(0x121214), rgb(0x18181B), rgb(0x1C1C20), rgb(0x242429));
    t.win = bar; t.win_b = bar; t.top = bar;
    t.card = side; t.card_b = side;
    t.conv = content; t.conv_b = content; t.composer = content;
    t.text1 = rgb(0xE6E7EA); t.text2 = rgb(0x9A9CA5);
    t.accent = rgb(0x6E7BF2); t.unread = t.accent; t.focus = t.accent; t.link = rgb(0x8C97F5);
    t.selected = white(0.10); t.hover = white(0.06); t.pill = white(0.06); t.rail_sel = white(0.10); t.tab_on = white(0.10);
    t.search = high; t.toast_bg = high; t.sep = white(0.08); t.outline = white(0.08);
    t.green = rgb(0x45A366); t.badge = rgb(0xE5484D);
    t.banner_a = content; t.banner_b = content;
}

/// The theme values Night Chat sets beyond colours (cleared again when it is switched off).
pub(crate) fn apply_values(on: bool) {
    use crate::ui::theme::values::{reset, set, Value};
    reset();
    if on { set("card.radius", Value::Px(8.0)); }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_layout_loads() {
        let (l, _) = crate::ui::layout::load(super::LAYOUT).expect("Night Chat's layout is valid");
        assert_eq!(l.id, super::ID);
    }

    #[test]
    fn only_the_setting_switches_it_on() {
        assert!(super::active(&serde_json::json!({"ui_layout": "night-chat"})));
        assert!(!super::active(&serde_json::json!({"ui_layout": "webex"})));
        assert!(!super::active(&serde_json::json!({})));
    }
}
