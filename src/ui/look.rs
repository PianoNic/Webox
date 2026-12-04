//! Look switches that the active layout and theme package choose, for drawing code without the app at hand (list rows,
//! avatars, the composer's metrics). They are set when the layout or the theme package changes (`App::set_layout`), never
//! per frame, and live per thread like the theme values (the UI runs on one thread).
use eframe::egui;
use std::cell::Cell;

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct Look {
    /// `space_list` variant `style: flat`: flat rows across the list's width (density `ListRow::FLAT`), a 1 pt border with a
    /// rounded top-left corner, a thin scroll bar.
    pub flat_list: bool,
    /// `conversation` variant `composer: box`: the composer as a rounded box with its buttons inline.
    pub composer_box: bool,
    /// A theme package with `"presence": "dots"`: presence as plain coloured dots with a cut-out ring.
    pub presence_dots: bool,
    /// A theme package with `"dialog": "footer"`: dialogs with a strong backdrop, a borderless card, a left-aligned large title,
    /// a footer strip with text-style secondary buttons and square filled primary buttons (ui/menu/dialog.rs, `dialog.*`).
    pub dialog_footer: bool,
    /// `conversation` variant `mentions: compact`: the compact @mention popup over the message box, "@everyone" for @all.
    pub mentions_compact: bool,
    /// A theme package with `"scrollbars": "thin"`: thin bars without track or arrows (ui/autoscroll.rs `thin_bar`, `thin_style`).
    pub scroll_thin: bool,
    /// A theme package with `"popups": "flat"`: flat menus with accent-filled rows, tooltips with an arrow, popovers on the same
    /// surface, and a person's card as a small popout beside what was clicked (ui/menu/flat.rs, `menu.*`, `tooltip.*`).
    pub popups_flat: bool,
}

thread_local! { static LOOK: Cell<Look> = const { Cell::new(Look { flat_list: false, composer_box: false, presence_dots: false, dialog_footer: false, mentions_compact: false, scroll_thin: false, popups_flat: false }) }; }

pub(crate) fn get() -> Look { LOOK.with(Cell::get) }
pub(crate) fn set(l: Look) { LOOK.with(|c| c.set(l)) }

/// Icon buttons of the pill header, the boxed composer and their views (theme values): size, gap, icon size.
pub(crate) fn icon_button() -> (f32, f32, f32) {
    use crate::ui::theme::values::L;
    (L::IconButton.get(), L::IconButtonGap.get(), L::IconButtonIcon.get())
}

/// The thin scroll bar of side lists for the scroll areas `ui` shows next: an 8 pt gutter with a 4 pt thumb
/// (`scroll.thin.handle`, at least 40 long) and no track, shown only while the area is hovered or scrolled.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_scroll_bars_follow_the_theme_switch() {
        use crate::ui::autoscroll::{thin_style, thin_thumb, themed_scroll};
        let own = egui::style::ScrollStyle::solid();
        assert_eq!(themed_scroll(own), own);
        set(Look { scroll_thin: true, ..Look::default() });
        assert_eq!(themed_scroll(own), thin_style());
        assert_eq!((thin_style().bar_width, thin_style().dormant_background_opacity), (8.0, 0.0));
        // The message list's thumb: 8 wide, 4 in from the right edge, at the top / bottom of the 4 pt inset track.
        let track = egui::Rect::from_min_max(egui::pos2(984.0, 100.0), egui::pos2(1000.0, 600.0));
        let (len, top) = thin_thumb(track, 0.0, 500.0, 500.0);
        assert_eq!((len, top.width(), top.right(), top.top()), (246.0, 8.0, 996.0, 104.0));
        let (_, end) = thin_thumb(track, 500.0, 500.0, 500.0);
        assert_eq!(end.bottom(), 596.0);
        set(Look::default());
    }

    #[test]
    fn flat_rows_follow_the_switch() {
        use crate::ui::theme::density::{ListRow, FLAT};
        set(Look { flat_list: true, ..Look::default() });
        assert_eq!(ListRow::current(false), FLAT);
        assert_eq!((FLAT.h, FLAT.pitch, FLAT.avatar, FLAT.text_x), (42.0, 44.0, 32.0, 52.0));
        // The presence dot on a 32 pt avatar: 10 pt at (22, 22) in a 16 pt cut-out.
        let g = crate::ui::widgets::BadgeGeom::dots(32.0);
        assert_eq!((g.cx * 32.0 - g.d * 16.0, g.d * 32.0, g.d * 16.0 + g.ring), (22.0, 10.0, 8.0));
        set(Look::default());
        assert_ne!(ListRow::current(false), FLAT);
    }
}
