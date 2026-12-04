//! The read-only notice of a closed conversation: "This conversation is closed" over "This space is no longer active because
//! communication between certain groups is prohibited by policy." with "Check for updates" at the right. It replaces the composer.
//!
//! Layout (pt): 96 high, background a vertical #121212 -> #0F0F0F, title (#F7F7F7) centred on the card, paragraph
//! (#B2B2B2, 22.4 pt line pitch), link "Check for updates" semibold #64B4FA (= button-hyperlink-text) with a pop-out glyph,
//! 23 pt from the card's right edge, vertically centred on the paragraph.
//! "Check for updates" is an app update check; the link opens the update check dialog (ui/update_dialog.rs).
//! In the boxed composer look (WebCord, Discord) both notices are the composer's own empty box instead, the text muted inside.
use crate::*;

/// Height of the notice (pt).
pub(crate) const CLOSED_BAR_H: f32 = 96.0;

/// Height of the notice's place: the Webex strip, or in the boxed composer look (`conversation` variant `composer: box`,
/// WebCord and Discord) the composer's empty one-line box.
pub(crate) fn notice_h() -> f32 { if crate::ui::look::get().composer_box { super::composer::BOX_IDLE_H } else { CLOSED_BAR_H } }

/// What the boxed look draws in the composer's box: one muted line centred (`title`), the explanation as a second smaller
/// line under it when it fits on one line, else as the box's tooltip, and an optional small link at the right.
pub(crate) struct BoxNotice<'a> { pub title: &'a str, pub detail: &'a str, pub link: Option<&'a str> }

/// Layout of [`BoxNotice`] in the box: the title's rect, the detail's rect (`None`: it goes into the tooltip) and the
/// link's rect (text and glyph).
pub(crate) struct BoxLayout { pub title: Rect, pub detail: Option<Rect>, pub link: Option<Rect> }

const BOX_TITLE: f32 = 16.0;
const BOX_DETAIL: f32 = 12.0;
const BOX_LINK: f32 = 13.0;
const BOX_PAD: f32 = 16.0;

/// Places the notice's text in the box `b` (proportional title and detail, semibold link). Everything stays inside `b`.
pub(crate) fn box_layout(fonts: &egui::text::Fonts, n: &BoxNotice, b: Rect) -> BoxLayout {
    let w = |s: &str, f: FontId| fonts.layout_no_wrap(s.to_string(), f, Color32::WHITE).size();
    let inner = b.shrink2(Vec2::new(BOX_PAD, 0.0));
    // The link: text and a 12 pt pop-out glyph 4 after it, at the right edge, vertically centred.
    let link = n.link.map(|l| {
        let s = w(l, crate::semibold(BOX_LINK));
        let lw = (s.x + 4.0 + 12.0).min(inner.width() / 2.0);
        Rect::from_min_max(pos2(inner.right() - lw, b.center().y - s.y / 2.0), pos2(inner.right(), b.center().y + s.y / 2.0))
    });
    // The text: centred on the box, pushed left of the link when it would run into it.
    let room = Rect::from_min_max(inner.min, pos2(link.map_or(inner.right(), |l| l.left() - BOX_PAD), inner.bottom()));
    let centre = |sz: Vec2, y: f32| {
        let tw = sz.x.min(room.width());
        let x = (b.center().x - tw / 2.0).clamp(room.left(), (room.right() - tw).max(room.left()));
        Rect::from_min_size(pos2(x, y - sz.y / 2.0), Vec2::new(tw, sz.y))
    };
    let ts = w(n.title, FontId::proportional(BOX_TITLE));
    let ds = (!n.detail.is_empty()).then(|| w(n.detail, FontId::proportional(BOX_DETAIL)));
    match ds {
        Some(ds) if ds.x <= room.width() && ts.y + ds.y + 2.0 <= b.height() - 8.0 => {
            let top = b.center().y - (ts.y + 2.0 + ds.y) / 2.0;
            BoxLayout { title: centre(ts, top + ts.y / 2.0), detail: Some(centre(ds, top + ts.y + 2.0 + ds.y / 2.0)), link }
        }
        _ => BoxLayout { title: centre(ts, b.center().y), detail: None, link },
    }
}

impl App {
    /// Whether the space is in the read-only "closed" state (see `Space::closed`).
    pub(crate) fn space_closed(&self, id: &str) -> bool { self.spaces.iter().any(|s| s.id == id && s.closed) }

    /// The notice in the boxed composer look: the composer's box in its place `r`, the text muted inside. True when the link
    /// was clicked.
    fn box_notice(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, n: &BoxNotice) -> bool {
        let b = super::composer::idle_box(r);
        super::composer::paint_box(ui.painter(), t, b);
        let l = ui.fonts(|f| box_layout(f, n, b));
        let p = ui.painter();
        crate::ui::chrome::fit_text(p, l.title.left(), l.title.center().y, n.title, FontId::proportional(BOX_TITLE), t.text2, l.title.width() + 1.0);
        if let Some(d) = l.detail { crate::ui::chrome::fit_text(p, d.left(), d.center().y, n.detail, FontId::proportional(BOX_DETAIL), t.text2, d.width() + 1.0); }
        let mut clicked = false;
        if let (Some(lr), Some(text)) = (l.link, n.link) {
            let resp = ui.interact(lr, ui.id().with("closed-box-link"), Sense::click());
            let c = if resp.hovered() { t.text1 } else { t.link };
            crate::ui::chrome::fit_text(ui.painter(), lr.left(), lr.center().y, text, crate::semibold(BOX_LINK), c, lr.width() - 16.0 + 1.0);
            self.icons.paint(ui, "pop-out-bold", Rect::from_center_size(pos2(lr.right() - 6.0, lr.center().y), Vec2::splat(12.0)), c);
            if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            clicked = resp.clicked();
        }
        if l.detail.is_none() && !n.detail.is_empty() {
            let text_r = Rect::from_min_max(b.min, pos2(l.link.map_or(b.right(), |x| x.left() - 4.0), b.bottom()));
            let detail = n.detail.to_string();
            ui.interact(text_r, ui.id().with("closed-box-detail"), Sense::hover()).on_hover_ui(move |ui| { ui.set_max_width(320.0); ui.label(detail); });
        }
        clicked
    }

    /// Paints the notice into `r` (the card's bottom strip, full card width).
    pub(crate) fn closed_notice(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect) {
        if crate::ui::look::get().composer_box {
            let (title, detail, link) = (crate::trq!("This conversation is closed"), crate::trq!("This space is no longer active because communication between certain groups is prohibited by policy."), crate::trq!("Check for updates"));
            if self.box_notice(ui, t, r, &BoxNotice { title: &title, detail: &detail, link: Some(&link) }) { super::menu::menu_open(ui.ctx(), super::app_dialogs::UPDATES); }
            return;
        }
        let light = super::menu::light(t);
        // Dark: a vertical gradient. Light: the theme's own composer background.
        if light { ui.painter().rect_filled(r, 0.0, t.composer); } else { vgrad(ui.painter(), r, 0.0, hex(0x121212), hex(0x0F0F0F)); }
        // text-primary / text-secondary (dark #F7F7F7 / #B2B2B2; light #121212 / #545454).
        let (c_title, c_text, c_link) = (t.text1, t.text2, t.link);
        let body = F::Title.font();
        // Title: one line, centred on the card.
        let g = ui.painter().layout_no_wrap(crate::trq!("This conversation is closed").into_owned(), body.clone(), c_title);
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top() + 16.0), g, c_title);
        // Link at the right: text + launch glyph, 23 from the right edge.
        let lg = ui.painter().layout_no_wrap(crate::trq!("Check for updates").into_owned(), F::Title.semibold(), c_link);
        // Launch glyph 12 wide, its right edge 23.2 from the card edge, 11.2 after the text; the svg's glyph fills ~3/4 of its box,
        // hence a 16 box.
        let glyph_c = r.right() - 23.2 - 6.0;
        let link_left = glyph_c - 6.0 - 11.2 - lg.size().x;
        // Paragraph: centred in the room left of the link, wrapped.
        let (pl, pr) = (r.left() + 24.0, link_left - 33.0);
        let mut job = egui::text::LayoutJob::simple(crate::trq!("This space is no longer active because communication between certain groups is prohibited by policy.").into_owned(), body, c_text, (pr - pl).max(80.0));
        job.halign = egui::Align::Center;
        let pg = ui.painter().layout_job(job);
        let ptop = r.top() + 46.0;
        let pmid = ptop + pg.size().y / 2.0;
        ui.painter().galley(pos2((pl + pr) / 2.0, ptop), pg, c_text);
        // The link opens the update check (ui/app_dialogs.rs: "up to date"; Webox has no updater).
        let link_r = Rect::from_min_max(pos2(link_left, pmid - lg.size().y / 2.0), pos2(glyph_c + 8.0, pmid + lg.size().y / 2.0));
        let lresp = ui.interact(link_r, ui.id().with("closed-check-updates"), Sense::click());
        if lresp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if lresp.clicked() { super::menu::menu_open(ui.ctx(), super::app_dialogs::UPDATES); }
        ui.painter().galley(pos2(link_left, pmid - lg.size().y / 2.0), lg, c_link);
        // Pop-out icon right of the link.
        self.icons.paint(ui, "pop-out-bold", Rect::from_center_size(pos2(glyph_c, pmid), Vec2::splat(16.0)), c_link);
    }

    /// The announcement notice: "This is an announcement space" over "Only moderators can post content ..." (both
    /// text-primary, 16 px, centred, the body word-wrapped). Placed like the closed notice.
    pub(crate) fn announcement_notice(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect) {
        if crate::ui::look::get().composer_box {
            let (title, detail) = (tr!("ConversationRenderer", "This is an announcement space"), tr!("ConversationRenderer", "Only moderators can post content, start calls, schedule meetings, or use whiteboards in this space."));
            self.box_notice(ui, t, r, &BoxNotice { title: &title, detail: &detail, link: None });
            return;
        }
        let light = super::menu::light(t);
        if light { ui.painter().rect_filled(r, 0.0, t.composer); } else { vgrad(ui.painter(), r, 0.0, hex(0x121212), hex(0x0F0F0F)); }
        let c = t.text1;
        let body = F::Title.font();
        let g = ui.painter().layout_no_wrap(tr!("ConversationRenderer", "This is an announcement space").into_owned(), body.clone(), c);
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.top() + 16.0), g, c);
        let mut job = egui::text::LayoutJob::simple(tr!("ConversationRenderer", "Only moderators can post content, start calls, schedule meetings, or use whiteboards in this space.").into_owned(), body, c, (r.width() - 48.0).max(80.0));
        job.halign = egui::Align::Center;
        let pg = ui.painter().layout_job(job);
        ui.painter().galley(pos2(r.center().x, r.top() + 46.0), pg, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(width: f32, link: bool) -> (Rect, BoxLayout) {
        let ctx = egui::Context::default();
        crate::set_fonts(&ctx); // the semibold family of the link
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let area = Rect::from_min_size(pos2(300.0, 500.0), Vec2::new(width, crate::ui::composer::BOX_IDLE_H));
        let b = crate::ui::composer::idle_box(area);
        let n = BoxNotice { title: "This conversation is closed",
            detail: "This space is no longer active because communication between certain groups is prohibited by policy.", link: link.then_some("Check for updates") };
        (b, ctx.fonts(|f| box_layout(f, &n, b)))
    }

    #[test]
    fn the_boxed_notice_is_the_composer_box_with_everything_inside() {
        for link in [true, false] { for w in [240.0, 480.0, 700.0, 1000.0, 1600.0] {
            let (b, l) = layout(w, link);
            assert_eq!(b.height(), 56.0);
            assert!(b.contains_rect(l.title), "{w}: title {:?} outside {b:?}", l.title);
            if let Some(d) = l.detail { assert!(b.contains_rect(d) && d.top() >= l.title.bottom(), "{w}: detail {d:?}"); }
            if let Some(k) = l.link {
                assert!(b.contains_rect(k), "{w}: link {k:?}");
                assert!(l.title.right() <= k.left() && l.detail.is_none_or(|d| d.right() <= k.left()), "{w}: the text runs into the link");
            }
            assert_eq!(l.link.is_some(), link);
        } }
    }

    #[test]
    fn the_explanation_is_a_second_line_only_when_it_fits() {
        assert!(layout(1600.0, true).1.detail.is_some(), "wide: two lines");
        let (b, l) = layout(480.0, true);
        assert!(l.detail.is_none(), "narrow: the explanation goes into the tooltip");
        assert!((l.title.center().y - b.center().y).abs() < 0.5, "one line centred");
    }
}
