//! The flat look of tooltips and popovers, for theme packages with `"popups": "flat"` (ui/look.rs, [`super::flat`]); the
//! menus' rows are drawn by `menu_impl`.
//!
//! Tooltips: egui's own tooltips (every `on_hover_text`) take `tooltip.background` with `tooltip.radius` corners, no border,
//! a soft shadow, and get a small arrow pointing at the widget they belong to. Popovers (the shortcut search, the pickers'
//! frames, the share picker, the contacts page's card) use [`popover_frame`]: the `menu.background` surface with
//! `menu.radius` corners.
use super::*;

fn radius_u8(x: f32) -> u8 { x.round().clamp(0.0, 255.0) as u8 }

/// egui's popup style in the flat look: the tooltip surface, no border, small corners, the padding of Discord's tooltips.
pub(crate) fn tooltip_style(s: &mut egui::Style, t: &Th) {
    let v = &mut s.visuals;
    v.window_fill = t.c(C::TooltipBackground);
    v.window_stroke = Stroke::NONE;
    v.menu_corner_radius = egui::CornerRadius::same(radius_u8(L::TooltipRadius.get()));
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 12, spread: 0, color: Color32::from_black_alpha(if t.light { 30 } else { 60 }) };
    s.spacing.menu_margin = egui::Margin::symmetric(12, 8);
}

/// The arrow of a tooltip at `tip` for a widget at `target`: a triangle (base, base, point) on the tooltip's edge that faces
/// the widget, under the widget's centre as far as the tooltip's corners allow. None when they overlap.
pub(crate) fn arrow(tip: Rect, target: Rect) -> Option<[egui::Pos2; 3]> {
    const H: f32 = 5.0; // half the base
    const D: f32 = 3.5; // the height: egui leaves 4 between a tooltip and its widget
    let inset = L::TooltipRadius.get() + H + 1.0;
    let cx = target.center().x.clamp(tip.left() + inset, (tip.right() - inset).max(tip.left() + inset));
    let cy = target.center().y.clamp(tip.top() + inset, (tip.bottom() - inset).max(tip.top() + inset));
    if tip.top() >= target.bottom() - 0.5 { return Some([pos2(cx - H, tip.top()), pos2(cx + H, tip.top()), pos2(cx, tip.top() - D)]) }
    if tip.bottom() <= target.top() + 0.5 { return Some([pos2(cx - H, tip.bottom()), pos2(cx + H, tip.bottom()), pos2(cx, tip.bottom() + D)]) }
    if tip.left() >= target.right() - 0.5 { return Some([pos2(tip.left(), cy - H), pos2(tip.left(), cy + H), pos2(tip.left() - D, cy)]) }
    if tip.right() <= target.left() + 0.5 { return Some([pos2(tip.right(), cy - H), pos2(tip.right(), cy + H), pos2(tip.right() + D, cy)]) }
    None
}

/// Draws the arrows of this frame's tooltips (call after everything else): for each widget under the pointer whose tooltip
/// is showing, a triangle in the tooltip's colour from the tooltip towards the widget.
pub(crate) fn tooltip_arrows(ctx: &egui::Context, t: &Th) {
    if !flat() { return }
    let hovered: Vec<egui::Id> = ctx.interaction_snapshot(|s| s.contains_pointer.iter().copied().collect());
    for w in hovered {
        let tid = egui::Id::new(w).with(0usize); // egui's id of a widget's first tooltip (`tooltip_id(widget, 0)`)
        let layer = egui::LayerId::new(egui::Order::Tooltip, tid);
        let Some(tip) = ctx.memory(|m| m.areas().visible_layer_ids().contains(&layer).then(|| m.area_rect(tid)).flatten()) else { continue };
        let Some(target) = ctx.read_response(w).map(|r| r.rect) else { continue };
        if let Some(pts) = arrow(tip, target) {
            ctx.layer_painter(layer).add(egui::Shape::convex_polygon(pts.to_vec(), t.c(C::TooltipBackground), Stroke::NONE));
        }
    }
}

/// Paints a popover's body `body` in the flat look (shadow, `menu.background`, `menu.border`, `menu.radius`, no caret) and
/// returns true; false outside the flat look, where the caller paints its own balloon.
pub(crate) fn paint_surface(p: &egui::Painter, t: &Th, body: Rect) -> bool {
    if !flat() { return false }
    let r = L::MenuRadius.get();
    p.add(egui::Shadow { offset: [0, 8], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 61 }) }.as_shape(body, r));
    p.rect_filled(body, r, t.c(C::MenuBackground));
    p.rect_stroke(body, r, Stroke::new(1.0_f32, t.c(C::MenuBorder)), egui::StrokeKind::Inside);
    true
}

/// The frame of a popover (the shortcut search, a picker's frame, the share picker, a small card): the flat look's surface
/// with its corners and shadow, `pad` inside; None outside the flat look (the caller keeps its own frame).
pub(crate) fn popover_frame(t: &Th, pad: i8) -> Option<egui::Frame> {
    flat().then(|| egui::Frame::default().fill(t.c(C::MenuBackground)).corner_radius(radius_u8(L::MenuRadius.get())).inner_margin(pad)
        .shadow(egui::Shadow { offset: [0, 8], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 61 }) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrow_points_from_the_tooltip_at_the_widget() {
        let target = Rect::from_min_size(pos2(100.0, 100.0), Vec2::new(40.0, 20.0));
        // Below the widget (egui's first choice): the arrow on the top edge, under the widget's centre, pointing up.
        let below = Rect::from_min_size(pos2(100.0, 124.0), Vec2::new(120.0, 30.0));
        let [a, b, p] = arrow(below, target).unwrap();
        assert_eq!((a.y, b.y, p.x), (124.0, 124.0, 120.0));
        assert!(p.y < 124.0 && p.y > target.bottom());
        // Above it: on the bottom edge, pointing down.
        let above = Rect::from_min_size(pos2(100.0, 66.0), Vec2::new(120.0, 30.0));
        let [_, _, p] = arrow(above, target).unwrap();
        assert!(p.y > 96.0 && p.y < 100.0);
        // A wide widget whose centre is beyond the tooltip: the arrow stays inside the tooltip's straight edge.
        let wide = Rect::from_min_size(pos2(100.0, 100.0), Vec2::new(600.0, 20.0));
        let [a, b, _] = arrow(below, wide).unwrap();
        assert!(a.x >= below.left() && b.x <= below.right() - 4.0);
        // To the right of it: on the left edge, pointing left.
        let right = Rect::from_min_size(pos2(144.0, 95.0), Vec2::new(80.0, 30.0));
        let [_, _, p] = arrow(right, target).unwrap();
        assert!(p.x < 144.0 && p.x > 140.0);
        // Overlapping: no arrow.
        assert!(arrow(target, target).is_none());
    }

    #[test]
    fn flat_menus_take_the_theme_rows_and_colours() {
        let t = crate::ui::theme::Th::of(crate::ui::theme::ThemeId::Dark);
        let item = Item::new("a", "A").entry();
        let two = Item::new("b", "B").sub("second line").entry();
        let webex = (entry_h(&item, flat()), pal(&t).bg);
        crate::ui::look::set(crate::ui::look::Look { popups_flat: true, ..Default::default() });
        assert_eq!((entry_h(&item, flat()), entry_h(&two, flat()), entry_h(&Entry::Sep, flat())), (32.0, 44.0, 9.0));
        let p = pal(&t);
        // A subtle hover (not the accent), the text keeps its colour.
        assert_eq!((p.bg, p.hover, p.hover_text, p.danger_hover), (t.c(C::MenuBackground), t.c(C::MenuHover), t.text1, t.c(C::MenuDangerHover)));
        assert_ne!(p.hover, t.accent);
        assert!(p.hover.a() < 80, "a translucent fill");
        crate::ui::look::set(crate::ui::look::Look::default());
        assert_eq!((entry_h(&item, flat()), pal(&t).bg), webex, "the Webex menus are unchanged");
    }

    #[test]
    fn unavailable_rows_are_left_out_with_their_separators() {
        let rows = vec![
            Item::new("add", "Add to contacts").disabled().entry(),
            Entry::Sep,
            Item::new("copy", "Copy").entry(),
            Item::new("win", "Open in new window").disabled().entry(),
            Entry::Sep,
            Entry::Title("Sections".into()),
            Item::new("move", "Move to section").disabled().entry(),
            Entry::Sep,
            Item::new("dev", "Old mic").disabled().radio(true).entry(),
            Entry::Sep,
        ];
        let ids: Vec<String> = available(&rows).iter().map(|e| match e { Entry::Item(i) => i.id.clone(), Entry::Sep => "-".into(), Entry::Title(s) => s.clone(), _ => "?".into() }).collect();
        // No leading separator, the empty section's title and its doubled separator gone, the chosen unplugged device kept.
        assert_eq!(ids, ["copy", "-", "dev"]);
    }

    #[test]
    fn popovers_and_tooltips_keep_webex_frames_outside_the_flat_look() {
        let t = crate::ui::theme::Th::of(crate::ui::theme::ThemeId::Dark);
        assert!(popover_frame(&t, 8).is_none());
        crate::ui::look::set(crate::ui::look::Look { popups_flat: true, ..Default::default() });
        let f = popover_frame(&t, 8).unwrap();
        assert_eq!(f.fill, t.c(C::MenuBackground));
        assert_eq!(f.corner_radius, egui::CornerRadius::same(8));
        let mut s = egui::Style::default();
        tooltip_style(&mut s, &t);
        assert_eq!((s.visuals.window_fill, s.visuals.window_stroke), (t.c(C::TooltipBackground), Stroke::NONE));
        crate::ui::look::set(crate::ui::look::Look::default());
    }
}
