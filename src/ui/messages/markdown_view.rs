//! Markdown outside the message list (the release notes in the update dialog), drawn like a message body: the markdown
//! becomes HTML through the composer's renderer (cloud/richtext.rs) and is laid out by the message HTML reader, so headings,
//! lists, quotes, code, links and emoji pictures look the same as in a chat. A click on a link opens it in the browser.
use super::*;

/// Draws `md` at the full width of `ui`; text without any markdown is shown as it is.
pub(crate) fn markdown_view(ui: &mut egui::Ui, t: &Th, icons: &mut crate::icons::Icons, md: &str) {
    let html = crate::richtext::render(md, true, &[]).html;
    let c = mc(t);
    if html.trim().is_empty() { ui.label(RichText::new(md).size(BODY).color(c.body)); return; }
    let wrap = ui.available_width();
    let sys = emoji_text::ensure_font(ui.ctx());
    let Some(p) = html::html_job_thumb(&html, &c, "", wrap, sys, false) else { return };
    let mut job = p.job;
    job.wrap.max_width -= text::quote_depth_max(&p.quotes) as f32 * text::QUOTE_INDENT;
    let g = text::indent_quotes(ui.fonts(|f| f.layout_job(job)), &p.quotes);
    let (rect, resp) = ui.allocate_exact_size(g.size(), Sense::click());
    let origin = rect.min;
    let painter = ui.painter_at(rect.expand(4.0));
    painter.galley(origin, g.clone(), c.body);
    for &(qa, qb) in &p.quotes {
        let rows = sel_rects(&g, qa, qb);
        if let (Some(f), Some(l)) = (rows.first(), rows.last()) {
            let x = origin.x + (text::quote_depth(&p.quotes, qa, qb) - 1) as f32 * text::QUOTE_INDENT;
            painter.rect_filled(Rect::from_min_max(pos2(x, origin.y + f.top()), pos2(x + 2.4, origin.y + l.bottom())), 1.2, wa(c.body, 0.6));
        }
    }
    let rects = emoji_text::placeholder_rects(&g, &p.runs.iter().map(|r| r.char_idx).collect::<Vec<_>>());
    for (run, r) in p.runs.iter().zip(rects) {
        let Some(r) = r else { continue };
        let er = Rect::from_center_size(origin + r.center().to_vec2() + Vec2::new(0.0, 0.5), Vec2::splat(run.size));
        if !run.picture.as_ref().is_some_and(|name| icons.emoji(ui, name, er)) {
            painter.rect_stroke(er.shrink(2.5), 3.0, Stroke::new(1.0_f32, c.head), StrokeKind::Inside);
            if let Some(k) = run.keycap { painter.text(er.center(), Align2::CENTER_CENTER, k, FontId::proportional(BODY - 4.0), c.body); }
        }
    }
    let hit = resp.hover_pos().and_then(|pp| link_at(&g, &p.links, pp - origin));
    if let Some(u) = &hit {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        if let Some(h) = link_hint(u) { resp.clone().on_hover_text_at_pointer(h); }
    }
    if resp.clicked() { if let Some(u) = hit { open_web(&u); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release body as release-drafter writes it (.github/release-drafter.yml): headings with emoji, list items with
    /// escaped title characters, the compare link.
    const NOTES: &str = "## What's Changed\n\n### 🚀 Features\n\n- feat: a \\_snake\\_case\\_ title @Hutch79 (#72)\n\n**Full Changelog**: https://github.com/PianoNic/Webox/compare/v0.3.13...v0.3.14";

    #[test]
    fn release_notes_render_as_rich_text() {
        let html = crate::richtext::render(NOTES, true, &[]).html;
        let p = html::html_job_thumb(&html, &mc(&crate::dark()), "", 400.0, false, false).expect("parsed");
        let text = &p.job.text;
        assert!(!text.contains("##") && !text.contains("**"), "markdown marks are gone: {text:?}");
        assert!(text.contains("a _snake_case_ title"), "escapes are dropped: {text:?}");
        assert!(p.links.iter().any(|(_, u)| u.ends_with("compare/v0.3.13...v0.3.14")), "the compare link is clickable");
        assert_eq!(p.runs.len(), 1, "the heading's emoji is a picture");
    }
}
