//! Settings as a layer over the window (`settings_page` variant `frame: overlay`, used by the WebCord layout), and the
//! grouped navigation (`settings_nav` variant `style: groups`).
//!
//! The layer covers everything below the header (the layout leaves the rail out of its settings case) and opens with a
//! 150 ms fade and scale from 104 %. Left the sidebar region in `settings.sidebar.background` with the navigation column
//! (240 wide: padding 12 left, 8 right) at the window's left edge; right the content region in
//! `settings.content.background` with the page column (at most 740 wide, padding 60 top and 40 at the sides) right next to
//! the navigation and the close button beside it (a 36 circle, "ESC" under it). The pair stays left-aligned and uses the
//! width; only on very wide windows (more than [`CENTRE_SLACK`] left over beside it) does it move towards the middle, like
//! Discord's centred settings ([`geometry`]).
//! Navigation: search field on top, category headers (12 bold capitals), rows 32 high 2 apart (radius 4, 16 px text),
//! dividers between groups, then "Sign Out" in the danger colour and the version.
use super::nav::{self, Page, Row};
use super::SUi;
use crate::*;

const NAV_COL: f32 = 240.0;
/// The navigation column's inner padding (left, right) in the layer.
const NAV_PAD: (f32, f32) = (12.0, 8.0);
const COLUMN_MAX: f32 = 740.0;
/// The page column's padding at the sides (the text starts 40 after the navigation).
const COLUMN_PAD: f32 = 40.0;
const TOOLS_W: f32 = 60.0;
/// Room left over beside navigation + page + close button before the pair starts to move towards the middle; up to a
/// 1920 wide window it stays at the left edge.
const CENTRE_SLACK: f32 = 800.0;
const OPEN_SECS: f64 = 0.15;

impl App {
    /// The whole layer in `full` (the area below the header).
    pub(super) fn settings_overlay(&mut self, ctx: &egui::Context, t: &Th, s: &mut SUi, full: Rect, now: f64) {
        let id = egui::Id::new("settings-overlay");
        let k = open_layer(ctx, id, full, now, self.shot.is_none());
        egui::Area::new(id).order(egui::Order::Middle).fixed_pos(full.min).constrain(false).movable(false).default_size(full.size()).show(ctx, |ui| {
            ui.set_clip_rect(full);
            ui.multiply_opacity(k);
            let _ = ui.allocate_rect(full, Sense::hover());
            let g = geometry(full);
            ui.painter().rect_filled(g.side, 0.0, t.c(C::SettingsSidebar));
            ui.painter().rect_filled(g.content, 0.0, t.c(C::SettingsContent));
            let (col, content) = (g.nav, g.content);
            self.settings_nav_groups(ui, t, s, col, true);
            self.settings_overlay_content(ui, t, s, content, now);
        });
    }

    /// The page column and the close button.
    fn settings_overlay_content(&mut self, ui: &mut egui::Ui, t: &Th, s: &mut SUi, content: Rect, now: f64) {
        let outer_w = (COLUMN_MAX + 2.0 * COLUMN_PAD).min(content.width() - TOOLS_W).max(240.0);
        let col = Rect::from_min_size(content.min, Vec2::new(outer_w, content.height()));
        // Close button: 36 circle, X 18, "ESC" 13 under it.
        let cr = Rect::from_min_size(pos2(col.right(), content.top() + 60.0), Vec2::splat(36.0));
        let resp = ui.interact(cr, egui::Id::new("settings-close"), Sense::click());
        let hot = resp.hovered();
        if hot { ui.painter().circle_filled(cr.center(), 18.0, t.c(C::SettingsNavHover)); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        ui.painter().circle_stroke(cr.center(), 17.0, Stroke::new(2.0_f32, if hot { t.text1 } else { t.text2 }));
        self.icons.paint(ui, "cancel-bold", Rect::from_center_size(cr.center(), Vec2::splat(14.0)), if hot { t.text1 } else { t.text2 });
        ui.painter().text(pos2(cr.center().x, cr.bottom() + 14.0), egui::Align2::CENTER_CENTER, tr("ESC"), semibold(13.0), if hot { t.text1 } else { t.text2 });
        if resp.clicked() { ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("settings-close-now"), true)); }
        // The column scrolls as a whole, title included.
        let body = Rect::from_min_max(pos2(col.left() + COLUMN_PAD, content.top()), pos2(col.right() - 20.0, content.bottom()));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        bui.set_clip_rect(body);
        bui.spacing_mut().item_spacing.y = 0.0;
        let page = s.page;
        let w = (outer_w - 2.0 * COLUMN_PAD).max(160.0);
        crate::ui::widgets::vscroll().id_salt(("settings-overlay-scroll", page as usize)).auto_shrink([false, false]).show(&mut bui, |ui| {
            ui.set_width(w);
            ui.add_space(60.0);
            ui.label(RichText::new(nav::title(page)).font(F::Banner.semibold()).color(t.text1));
            ui.add_space(20.0);
            if page == Page::Video {
                let (r, _) = ui.allocate_exact_size(super::video_page::PREVIEW, Sense::hover());
                self.video_preview(ui, t, now, r);
                ui.add_space(super::video_page::PINNED_GAP);
            }
            self.settings_page_body(ui, t, now, page);
            ui.add_space(80.0);
        });
    }

    /// The grouped navigation in column `col`: search, then the groups (scrolling), then Sign Out and the version. `overlay`
    /// gives the reference padding (60 top); inside a navigation card it starts under the search field.
    pub(super) fn settings_nav_groups(&mut self, ui: &mut egui::Ui, t: &Th, s: &mut SUi, col: Rect, overlay: bool) {
        let (pad_l, pad_r) = if overlay { NAV_PAD } else { (8.0, 8.0) };
        let x0 = col.left() + pad_l;
        let iw = col.width() - pad_l - pad_r;
        let sf = Rect::from_min_size(pos2(x0, col.top() + if overlay { 20.0 } else { 12.0 }), Vec2::new(iw, 28.0));
        let top = col.top() + if overlay { 60.0 } else { 52.0 };
        let list = Rect::from_min_max(pos2(x0, top), pos2(col.right() - pad_r + 4.0, col.bottom()));
        let mut lui = ui.new_child(egui::UiBuilder::new().max_rect(list).layout(egui::Layout::top_down(egui::Align::Min)));
        lui.set_clip_rect(list);
        lui.spacing_mut().item_spacing.y = 0.0;
        let mut edit_profile = false;
        let mut sign = false;
        // `icons: leading`: a monochrome icon in front of every row, in the label's colour.
        let icons = self.layout.variant(crate::ui::layout::Component::SettingsNav, "icons") == "leading";
        crate::ui::widgets::vscroll().id_salt("settings-nav-groups").auto_shrink([false, false]).show(&mut lui, |ui| {
            ui.set_width(iw);
            for (gi, (header, rows)) in nav::GROUPS.iter().enumerate() {
                if gi > 0 { nav_divider(ui, t); }
                let (hr, _) = ui.allocate_exact_size(Vec2::new(iw, 28.0), Sense::hover());
                let g = super::pill::caps_galley(ui, t, &crate::trq!(*header), iw - 20.0);
                ui.painter().galley(pos2(hr.left() + 10.0, hr.center().y - g.size().y / 2.0), g, t.text2);
                for row in *rows {
                    match *row {
                        Row::EditProfile => {
                            let label = crate::tr!("ApplicationMenuController", "Edit profile");
                            if nav_row(ui, &mut self.icons, t, &label, icons.then_some("user-regular"), false, 0.0, None, iw).clicked() { edit_profile = true; }
                        }
                        Row::Page(p) => {
                            self.nav_page_row(ui, t, s, p, 0.0, iw, icons);
                            if s.open.contains(&p) { for c in nav::children(p) { self.nav_page_row(ui, t, s, c, 14.0, iw, icons); } }
                        }
                    }
                }
            }
            nav_divider(ui, t);
            let signed_in = self.client.is_some();
            let label = if signed_in { tr("Sign Out") } else { tr("Sign In") };
            let sign_icon = icons.then_some(if signed_in { "sign-out-regular" } else { "sign-in-regular" });
            if nav_row(ui, &mut self.icons, t, label, sign_icon, false, 0.0, signed_in.then(|| t.c(C::Danger)), iw).clicked() { sign = true; }
            nav_divider(ui, t);
            // The version block: small and dimmed.
            let dim = alpha(t.text2, 0.8);
            for line in [format!("{} {}", crate::app_name!(), env!("CARGO_PKG_VERSION")), format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)] {
                let (r, _) = ui.allocate_exact_size(Vec2::new(iw, 16.0), Sense::hover());
                ui.painter().text(pos2(r.left() + 10.0, r.center().y), egui::Align2::LEFT_CENTER, line, FontId::proportional(12.0), dim);
            }
            ui.add_space(if overlay { 60.0 } else { 12.0 });
        });
        if edit_profile { crate::ui::menu::menu_open(ui.ctx(), crate::ui::app_dialogs::EDIT_PROFILE); }
        if sign {
            if self.client.is_some() { self.sc.sign_out_ask = true; } else { self.need_login = true; self.login_error.clear(); }
        }
        self.settings_search(ui, t, s, sf, ui.ctx().input(|i| i.time));
    }

    /// One page row (`indent` for a sub-page); a click selects the page and opens or closes its sub-pages.
    fn nav_page_row(&mut self, ui: &mut egui::Ui, t: &Th, s: &mut SUi, p: Page, indent: f32, iw: f32, icons: bool) {
        let icon = icons.then(|| nav::row_icon(p)).filter(|i| !i.is_empty());
        if nav_row(ui, &mut self.icons, t, nav::title(p), icon, s.page == p, indent, None, iw).clicked() {
            s.page = p;
            if nav::has_children(p) { if let Some(i) = s.open.iter().position(|x| *x == p) { s.open.remove(i); } else { s.open.push(p); } }
        }
    }
}

/// The layer's regions in `full`: the sidebar (from the left edge to the navigation column's right), the navigation column
/// and the content region (the rest).
pub(super) struct Geometry { pub side: Rect, pub nav: Rect, pub content: Rect }

/// Where the navigation and the page go: the navigation column at the left edge and the page right after it, so a normal
/// window's width goes to the page. Only the width beyond navigation + page + close button + [`CENTRE_SLACK`] shifts the
/// pair to the right (one to one) until it sits in the middle, so very wide windows get Discord's centred look without an
/// empty band on ordinary ones.
pub(super) fn geometry(full: Rect) -> Geometry {
    let pair = NAV_COL + COLUMN_MAX + 2.0 * COLUMN_PAD + TOOLS_W;
    let spare = (full.width() - pair).max(0.0);
    let shift = (spare - CENTRE_SLACK).clamp(0.0, spare / 2.0).round();
    let nav = Rect::from_min_size(pos2(full.left() + shift, full.top()), Vec2::new(NAV_COL, full.height()));
    Geometry { side: Rect::from_min_max(full.min, nav.right_bottom()), nav, content: Rect::from_min_max(nav.right_top(), full.max) }
}

/// The opening of the layer `id` over `full`: it fades in and settles from a slight zoom (`animate` false: at once, for
/// screenshot runs, which must not depend on timing). Sets the layer's zoom and gives the opacity 0..1.
/// The opening starts when the layer was not drawn in the previous pass (Settings was closed), not after a pause in the
/// clock: egui repaints only on input, so a clock gap restarted the fade and zoom on the first pointer move after every
/// still moment and the whole page pulsed.
fn open_layer(ctx: &egui::Context, id: egui::Id, full: Rect, now: f64, animate: bool) -> f32 {
    let pass = ctx.cumulative_pass_nr();
    let shown = ctx.data(|d| d.get_temp::<u64>(id.with("pass"))).is_some_and(|p| p + 1 >= pass);
    let opened: f64 = if shown { ctx.data(|d| d.get_temp(id.with("opened"))).unwrap_or(now) } else { now };
    ctx.data_mut(|d| { d.insert_temp(id.with("pass"), pass); d.insert_temp(id.with("opened"), opened); });
    let k = if animate { ((now - opened) / OPEN_SECS).clamp(0.0, 1.0) as f32 } else { 1.0 };
    let k = 1.0 - (1.0 - k) * (1.0 - k); // ease out
    if k < 1.0 { ctx.request_repaint(); }
    let layer = egui::LayerId::new(egui::Order::Middle, id);
    let scale = 1.0 + 0.04 * (1.0 - k);
    let c = full.center().to_vec2();
    ctx.set_transform_layer(layer, egui::emath::TSTransform::from_translation(c) * egui::emath::TSTransform::from_scaling(scale) * egui::emath::TSTransform::from_translation(-c));
    k
}

/// A navigation row: 32 high, 2 below it, radius 4, 16 px text at 10 (+ indent); with an icon, a 20 px icon there in the
/// label's colour and the text 8 after it.
#[allow(clippy::too_many_arguments)]
fn nav_row(ui: &mut egui::Ui, ic: &mut icons::Icons, t: &Th, label: &str, icon: Option<&'static str>, sel: bool, indent: f32, color: Option<Color32>, iw: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(iw, 32.0), Sense::click());
    ui.add_space(2.0);
    let hot = resp.hovered();
    if sel { ui.painter().rect_filled(r, 4.0, t.c(C::SettingsNavSelected)); } else if hot { ui.painter().rect_filled(r, 4.0, t.c(C::SettingsNavHover)); }
    if hot { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
    let col = color.unwrap_or(if sel || hot { t.text1 } else { t.text2 });
    let mut x = r.left() + 10.0 + indent;
    if let Some(i) = icon {
        ic.paint(ui, i, Rect::from_min_size(pos2(x, r.center().y - 10.0), Vec2::splat(20.0)), col);
        x += NAV_ICON_STEP;
    }
    crate::ui::chrome::fit_text(ui.painter(), x, r.center().y, label, if sel { F::Title.semibold() } else { F::Title.font() }, col, r.right() - x - 6.0);
    resp
}

/// How far an icon moves a row's text to the right: the 20 px icon and 8 after it.
pub(super) const NAV_ICON_STEP: f32 = 28.0;

/// The divider between navigation groups: 1 px, 8 above and below, inset 10.
fn nav_divider(ui: &mut egui::Ui, t: &Th) {
    ui.add_space(8.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r.shrink2(Vec2::new(10.0, 0.0)), 0.0, t.c(C::SettingsDivider));
    ui.add_space(8.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Pos2;

    const FULL: Rect = Rect { min: pos2(0.0, 40.0), max: pos2(1280.0, 800.0) };

    /// One frame at time `t` with the pointer at `p`; with `open` the layer is drawn and gives its opacity and the on-screen
    /// rect of a row inside it.
    fn frame(ctx: &egui::Context, t: f64, p: Pos2, open: bool) -> Option<(f32, Rect)> {
        let input = egui::RawInput { time: Some(t), screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
            events: vec![egui::Event::PointerMoved(p)], ..Default::default() };
        let id = egui::Id::new("settings-overlay");
        let mut out = None;
        let _ = ctx.run(input, |ctx| {
            if !open { return; }
            let k = open_layer(ctx, id, FULL, t, true);
            egui::Area::new(id).order(egui::Order::Middle).fixed_pos(FULL.min).constrain(false).show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(200.0, 32.0), Sense::click());
                out = Some((k, r));
            });
        });
        let to_global = ctx.layer_transform_to_global(egui::LayerId::new(egui::Order::Middle, id)).unwrap_or_default();
        out.map(|(k, r)| (k, to_global * r))
    }

    #[test]
    fn pointer_moves_after_a_still_moment_leave_the_open_settings_layer_where_it_is() {
        let ctx = egui::Context::default();
        frame(&ctx, 0.0, pos2(10.0, 10.0), true);
        // egui repaints only on input: a second between frames is a still pointer, then a move.
        let frames: Vec<_> = (1..8).map(|i| frame(&ctx, i as f64, pos2(100.0 + 37.0 * i as f32, 300.0), true).unwrap()).collect();
        for (i, f) in frames.iter().enumerate() {
            assert_eq!(f.0, 1.0, "frame {i}: the layer fades in again");
            assert_eq!(f.1, frames[0].1, "frame {i}: the layer zooms again");
        }
    }

    #[test]
    fn the_navigation_starts_at_the_left_edge_and_the_page_follows_it() {
        // (window width, where the navigation column starts): left-aligned up to 1920, then moving towards the middle.
        for (w, left) in [(1000.0, 0.0), (1280.0, 0.0), (1400.0, 0.0), (1920.0, 0.0), (2560.0, 640.0), (3840.0, 1360.0)] {
            let full = Rect::from_min_size(pos2(0.0, 40.0), Vec2::new(w, 760.0));
            let g = geometry(full);
            assert_eq!(g.nav.left(), left, "{w}: navigation column");
            assert_eq!(g.nav.width(), NAV_COL, "{w}");
            assert!((218.0..=240.0).contains(&(NAV_COL - NAV_PAD.0 - NAV_PAD.1 + 20.0)) && (8.0..=16.0).contains(&NAV_PAD.0), "Discord's nav width, a normal padding");
            assert_eq!((g.side.left(), g.side.right()), (0.0, g.nav.right()), "{w}: the sidebar runs from the edge to the navigation");
            assert_eq!((g.content.left(), g.content.right()), (g.nav.right(), w), "{w}: the page region is the rest");
            // The page column (40 in, at most 740 wide) and the close button fit the window.
            let outer = (COLUMN_MAX + 2.0 * COLUMN_PAD).min(g.content.width() - TOOLS_W);
            assert!(g.content.left() + outer + TOOLS_W <= w, "{w}: page column cut");
            if w <= 1400.0 { assert!(outer - 2.0 * COLUMN_PAD >= 600.0, "{w}: the page gets the width ({outer})"); }
            if w >= 1400.0 { assert_eq!(outer, COLUMN_MAX + 2.0 * COLUMN_PAD, "{w}: the full 740 column"); }
            // Very wide: never past the middle.
            let pair = NAV_COL + COLUMN_MAX + 2.0 * COLUMN_PAD + TOOLS_W;
            assert!(g.nav.left() <= ((w - pair) / 2.0).max(0.0).ceil(), "{w}: past the middle");
        }
        let centred = geometry(Rect::from_min_size(pos2(0.0, 40.0), Vec2::new(5000.0, 760.0)));
        let pair = NAV_COL + COLUMN_MAX + 2.0 * COLUMN_PAD + TOOLS_W;
        assert_eq!(centred.nav.left(), ((5000.0 - pair) / 2.0_f32).round(), "centred on a very wide window");
    }

    /// The width a label needs in the app's fonts.
    fn text_w(ctx: &egui::Context, text: &str, font: FontId) -> f32 {
        ctx.fonts(|f| f.layout_no_wrap(text.to_string(), font, Color32::WHITE).size().x)
    }

    #[test]
    fn navigation_labels_and_the_search_hint_fit_in_english_and_german() {
        let ctx = egui::Context::default();
        crate::set_fonts(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let iw = NAV_COL - NAV_PAD.0 - NAV_PAD.1;
        let de = |s: &str| crate::i18n::lookup_any_in("de", s).unwrap_or(s).to_string();
        if crate::assets::cisco_assets::embedded() { assert_ne!(de("Sharing content"), "Sharing content", "the German pack is read"); }
        for lang in ["en", "de"] {
            let tl = |s: &str| if lang == "de" { de(s) } else { s.to_string() };
            // The search hint in the pill field (inset 8 left, 28 for the magnifier at the right).
            let hint = tl(super::super::SEARCH_HINT);
            let room = iw - super::super::SEARCH_TEXT_INSET.0 - super::super::SEARCH_TEXT_INSET.1;
            let need = text_w(&ctx, &hint, FontId::proportional(14.0));
            assert!(need <= room, "{lang}: search hint {hint:?} needs {need}, has {room}");
            // Every top-level row: 10 in, icon 20 + 8, 6 at the end; selected rows are semibold (the wider weight).
            for (p, title, _, _) in nav::NAV.into_iter().filter(|n| n.3 == 0) {
                let label = tl(title);
                let room = iw - 10.0 - NAV_ICON_STEP - 6.0;
                let need = text_w(&ctx, &label, F::Title.semibold());
                assert!(need <= room, "{lang}: {p:?} {label:?} needs {need}, has {room}");
            }
        }
    }

    #[test]
    fn reopening_settings_plays_the_opening_again() {
        let ctx = egui::Context::default();
        frame(&ctx, 0.0, pos2(10.0, 10.0), true);
        assert_eq!(frame(&ctx, 0.5, pos2(10.0, 10.0), true).unwrap().0, 1.0);
        frame(&ctx, 0.6, pos2(10.0, 10.0), false); // Settings closed for a frame
        assert!(frame(&ctx, 0.62, pos2(10.0, 10.0), true).unwrap().0 < 1.0, "opens with the fade");
    }
}
