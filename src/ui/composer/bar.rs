//! The composer's bars: the toolbar row above the text (with Cancel / Update while editing) and the send pill (send | schedule).
use super::*;

/// Composer toolbar: glyph size and the gap between the 28 pt buttons (pitch 30 pt).
const TOOL_GLYPH: f32 = 16.0;
const TOOL_GAP: f32 = 2.0;

/// "Send later" was asked for from the tools (`composer.tool` `later`): its menu opens at the tools.
const LATER: &str = "composer-later";

/// Night Chat's Send and Send later: two 32 pt buttons 8 apart, 6 from the box's right, centred on `line_y`.
pub(super) fn box_send_rect(crect: Rect, line_y: f32) -> Rect {
    let (b_size, b_gap, _) = crate::ui::look::icon_button();
    Rect::from_min_max(pos2(crect.right() - 6.0 - 2.0 * b_size - b_gap, line_y - b_size / 2.0), pos2(crect.right() - 6.0, line_y + b_size / 2.0))
}

impl App {
    /// The toolbar row (part of `composer`, draw.rs). Returns the emoji and GIF button rects (popup anchors) and whether Update was clicked.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn composer_toolbar(&mut self, ui: &mut egui::Ui, t: &Th, crect: Rect, off: f32, st: &mut St, id: &String, ctx: &egui::Context, light: bool, edit: bool, now: f64) -> (Rect, Rect, bool) {
        let cid = egui::Id::new(CID);
        let mut update_hint = false;
        // Toolbar (action bar).
        let tb = Rect::from_min_size(pos2(crect.left() + 25.0, crect.top() + off + crate::ui::theme::density::m().composer_tools_y), Vec2::new(crect.width() - 50.0, 28.0));
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(tb).layout(egui::Layout::left_to_right(egui::Align::Center)));
        // Pitch 30 pt between glyph centres = 28 button + 2, glyphs 16 pt.
        c.spacing_mut().item_spacing.x = TOOL_GAP;
        let md_tip = format!("{} (Alt+Shift+M)", if st.md { tr("Turn off Markdown") } else { tr("Turn on Markdown") });
        // Toolbar icons: attachment, screenshot, markdown, emoji, GIF, mention, and the AI sparkle, in the order and with the
        // buttons chosen in Settings > Customize the interface (the shortcuts work without a button). Send = send-filled, schedule =
        // recents-bold. The AI sparkle is drawn dimmed (#6F6F6F) as a disabled button (no hover, no click): the AI Assistant is out
        // of scope. Bitmoji (needs a Snapchat login) and video clips (Vidcast) are out of scope and not shown.
        use crate::ui::customize::{self as cz, COMPOSER as G};
        // A popup opened by its shortcut while its button is hidden opens at the toolbar's first slot.
        let first = Rect::from_min_size(tb.min, Vec2::splat(28.0));
        let mut emoji_anchor = first;
        let mut gif_anchor = first;
        st.legend_anchor = Some(first);
        for e in cz::visible(self.ui_patch, &G) {
            let (icon, tip): (&'static str, String) = match e.id {
                "attach" => ("attachment_16_em", format!("{} (Ctrl+O)", tr("Attach a file"))), "screenshot" => ("screenshot_16_em", tr("Screen Capture").into()), "markdown" => ("markdown_16_em", md_tip.clone()),
                "emoji" => ("emoticons_16_em", format!("{} (Ctrl+Shift+Space)", tr("Emoji and symbols"))), "gif" => ("gif_16", tr("Add a gif").into()),
                "mention" => ("mention_16_em", tr("@Mentions").into()), _ => ("sparkle-bold", tr("AI Assistant").into()),
            };
            if icon == "sparkle-bold" && id == super::super::new_message::DRAFT_ID { continue; } // no AI button in "New message"
            // The M button keeps the normal icon colour in both states (no accent).
            let tint = if icon == "sparkle-bold" { t.c(C::ComposerIconDim) } else { hex(0xF3F3F3) };
            let tint = if light && icon != "sparkle-bold" { hex(0x121212) } else { tint };
            if icon == "sparkle-bold" { // disabled: drawn, not interactive
                let (r, _) = c.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                self.icons.paint(&mut c, icon, Rect::from_center_size(r.center(), Vec2::splat(TOOL_GLYPH)), tint);
                continue;
            }
            let bresp = self.icons.button(&mut c, icon, 28.0, TOOL_GLYPH, tint, t.hover).on_hover_text(crate::shortcuts::native_hint(&tip));
            if icon == "emoticons_16_em" { emoji_anchor = bresp.rect; }
            if icon == "gif_16" { gif_anchor = bresp.rect; if super::super::gif_picker::gif_picker_open() { c.painter().circle_filled(bresp.rect.center(), 14.0, t.ink_a(0.12)); } }
            if icon == "markdown_16_em" { st.legend_anchor = Some(bresp.rect); }
            if bresp.clicked() {
                match icon {
                    "emoticons_16_em" => self.picker_button(&ctx, true),
                    "gif_16" => self.picker_button(&ctx, false),
                    "mention_16_em" => {
                        let d = self.drafts.entry(id.clone()).or_default();
                        let (_, p) = get_sel(&ctx, d.chars().count());
                        let ins = if p == 0 || d.chars().nth(p - 1).is_some_and(|c| c.is_whitespace()) { "@" } else { " @" };
                        let b = ct::byte_of(d, p);
                        d.insert_str(b, ins);
                        let np = p + ins.chars().count();
                        set_sel(&ctx, np, np);
                        ctx.memory_mut(|m| m.request_focus(cid));
                    }
                    "markdown_16_em" => st.legend = !st.legend,
                    "attachment_16_em" => self.attach_pick(&id, now),
                    "screenshot_16_em" => self.screen_capture_start(&id, true, now),
                    _ => self.toast(crate::trq!("%1 is not available in this version", tip), now),
                }
            }
        }
        if edit {
            // Cancel / Update at the right of the toolbar.
            let (ur, cr) = (Rect::from_center_size(pos2(tb.right() - 52.0, tb.center().y), Vec2::new(104.0, 28.0)), Rect::from_center_size(pos2(tb.right() - 104.0 - 8.0 - 46.0, tb.center().y), Vec2::new(92.0, 28.0)));
            let (ru, rc) = (ui.interact(ur, ui.id().with("edit-update"), Sense::click()), ui.interact(cr, ui.id().with("edit-cancel"), Sense::click()));
            ui.painter().rect_filled(ur, 14.0, if ru.hovered() { t.white_btn.gamma_multiply(0.85) } else { t.white_btn });
            ui.painter().text(ur.center(), egui::Align2::CENTER_CENTER, tr("Update"), F::Label.semibold(), t.white_btn_text);
            ui.painter().rect_stroke(cr, 14.0, Stroke::new(1.0_f32, t.sep), egui::StrokeKind::Inside);
            if rc.hovered() { ui.painter().rect_filled(cr, 14.0, t.hover); }
            ui.painter().text(cr.center(), egui::Align2::CENTER_CENTER, tr("Cancel"), F::Label.semibold(), t.text1);
            if ru.clicked() { update_hint = true; }
            if rc.clicked() { self.composer_escape(st, id); st.emoji_q = None; st.ment_q = None; }
        } else {
            // 16 px like the body text.
            c.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(RichText::new(tr("Shift+Enter for a new line")).color(t.text2).size(16.0)));
        }
        (emoji_anchor, gif_anchor, update_hint)
    }

    /// Night Chat's tools (part of `composer`, draw.rs): the attach "+" at the box's left and the other toolbar buttons at
    /// its right before Send / Send later, 32 pt with 20 pt icons, 8 apart, centred on `line_y`. Returns the emoji and GIF
    /// button rects (popup anchors), false (no Update button here) and the tools' left edge.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn box_composer_tools(&mut self, ui: &mut egui::Ui, t: &Th, crect: Rect, line_y: f32, st: &mut St, id: &String, ctx: &egui::Context, now: f64) -> (Rect, Rect, bool, f32) {
        use crate::ui::customize::{self as cz, COMPOSER as G};
        let (b_size, b_gap, b_icon) = crate::ui::look::icon_button();
        let button = |s: &mut Self, ui: &mut egui::Ui, r: Rect, icon: &'static str, key: &str, on: bool| -> egui::Response {
            let resp = ui.interact(r, ui.id().with(("nc-tool", key)), Sense::click());
            if resp.hovered() || on { ui.painter().rect_filled(r, 8.0, t.selected); }
            s.icons.paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(b_icon)), if resp.hovered() || on { t.text1 } else { t.text2 });
            resp
        };
        let attach = Rect::from_min_size(pos2(crect.left() + 10.0, line_y - b_size / 2.0), Vec2::splat(b_size));
        if button(self, ui, attach, "plus-regular", "attach", false).on_hover_text(crate::shortcuts::native_hint(&format!("{} (Ctrl+O)", tr("Attach a file")))).clicked() { self.attach_pick(id, now); }
        let first = attach;
        let (mut emoji_anchor, mut gif_anchor) = (first, first);
        st.legend_anchor = Some(first);
        let md_tip = format!("{} (Alt+Shift+M)", if st.md { tr("Turn off Markdown") } else { tr("Turn on Markdown") });
        // The layout's view in the `conversation` slot `composer_tools` draws the tools at the right (as wide as it wants),
        // without Send / Send later when the layout sends with Enter only (`send: enter`).
        let right = if self.send_hidden() { crect.right() - 6.0 } else { box_send_rect(crect, line_y).left() - b_gap };
        if let Some(v) = self.layout.slot_view(crate::ui::layout::Component::Conversation, "composer_tools").map(str::to_string) {
            use crate::ui::view::bind::V;
            let has_text = self.drafts.get(id).is_some_and(|d| !d.trim().is_empty());
            let given = crate::ui::view::Given { key: "composer-tools", avatar: None, vals: vec![
                V::Bool(super::super::gif_picker::gif_picker_open() && self.picker_tab() != Some(2)), V::Bool((self.emoji_picker_open(ctx) && !super::super::messages::react_picker_active(ctx)) || self.picker_tab() == Some(2)), V::Bool(has_text)] };
            let w = self.view_size(ui, t, &v, Vec2::new(crect.width() / 2.0, b_size), Some(&given)).map_or(0.0, |s| s.x);
            let r = Rect::from_min_max(pos2(right - w, line_y - b_size / 2.0), pos2(right, line_y + b_size / 2.0));
            self.draw_view(ui, t, &v, r, Some(&given));
            let at = |tool: &'static str| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new((crate::app::bus::TOOL_ANCHOR, tool))));
            emoji_anchor = at("emoji").unwrap_or(r);
            gif_anchor = at("gif").unwrap_or(r);
            st.legend_anchor = Some(at("markdown").or(at("more")).unwrap_or(r));
            // A tool its view asked for (`composer.tool`), or one from the "more" menu.
            let mut tool = ctx.data_mut(|d| d.remove_temp::<&'static str>(egui::Id::new(crate::app::bus::TOOL_PENDING)));
            if tool == Some("more") { super::super::menu::menu_toggle(ctx, "composer-more"); tool = None; }
            if super::super::menu::menu_is_open(ctx, "composer-more") {
                use super::super::menu::{Item, Side, Align};
                let items = vec![Item::new("screenshot", tr("Screen Capture")).icon("screenshot-regular").entry(), Item::new("markdown", md_tip.clone()).icon("markdown-regular").entry(),
                    Item::new("later", tr("Send later")).icon("recents-regular").entry()];
                if let Some(a) = super::super::menu::webex_menu(ctx, &mut self.icons, t, "composer-more", at("more").unwrap_or(r), Side::Above, Align::Right, true, &items) {
                    tool = crate::app::bus::COMPOSER_TOOLS.iter().find(|x| **x == a).copied();
                }
            }
            match tool {
                Some("attach") => self.attach_pick(id, now),
                Some("screenshot") => self.screen_capture_start(id, true, now),
                Some("emoji") => self.picker_button(ctx, true),
                Some("gif") => self.picker_button(ctx, false),
                Some("mention") => self.insert_mention_at_caret(ctx, id),
                Some("markdown") => st.legend = !st.legend,
                Some("later") => ctx.data_mut(|d| d.insert_temp(egui::Id::new(LATER), true)),
                _ => {}
            }
            return (emoji_anchor, gif_anchor, false, r.left());
        }
        // Right to left from Send / Send later; the customised order kept.
        let items: Vec<(&'static str, &'static str, String)> = cz::visible(self.ui_patch, &G).filter_map(|e| Some(match e.id {
            "screenshot" => ("screenshot", "screenshot-regular", tr("Screen Capture").to_string()),
            "markdown" => ("markdown", "markdown-regular", md_tip.clone()),
            "emoji" => ("emoji", "emoji-happy-regular", format!("{} (Ctrl+Shift+Space)", tr("Emoji and symbols"))),
            "gif" => ("gif", "gif-regular", tr("Add a gif").to_string()),
            "mention" => ("mention", "mention-regular", tr("@Mentions").to_string()),
            _ => return None, // attach is the "+", the AI sparkle is not offered
        })).collect();
        let mut x = right;
        for (key, icon, tip) in items.into_iter().rev() {
            let r = Rect::from_min_size(pos2(x - b_size, line_y - b_size / 2.0), Vec2::splat(b_size));
            x -= b_size + b_gap;
            let on = key == "gif" && super::super::gif_picker::gif_picker_open();
            let resp = button(self, ui, r, icon, key, on).on_hover_text(crate::shortcuts::native_hint(&tip));
            match key { "emoji" => emoji_anchor = r, "gif" => gif_anchor = r, "markdown" => st.legend_anchor = Some(r), _ => {} }
            if resp.clicked() {
                match key {
                    "emoji" => self.picker_button(ctx, true),
                    "gif" => self.picker_button(ctx, false),
                    "markdown" => st.legend = !st.legend,
                    "screenshot" => self.screen_capture_start(id, true, now),
                    _ => self.insert_mention_at_caret(ctx, id),
                }
            }
        }
        (emoji_anchor, gif_anchor, false, x + b_gap)
    }

    /// Types "@" at the text cursor (with a space before it unless one is there) and focuses the text: the mention list opens.
    pub(super) fn insert_mention_at_caret(&mut self, ctx: &egui::Context, id: &String) {
        let d = self.drafts.entry(id.clone()).or_default();
        let (_, p) = get_sel(ctx, d.chars().count());
        let ins = if p == 0 || d.chars().nth(p - 1).is_some_and(|c| c.is_whitespace()) { "@" } else { " @" };
        let b = ct::byte_of(d, p);
        d.insert_str(b, ins);
        let np = p + ins.chars().count();
        set_sel(ctx, np, np);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new(CID)));
    }

    /// Whether the layout sends with Enter only, without the Send / Send later buttons (`conversation` variant `send: enter`).
    pub(super) fn send_hidden(&self) -> bool { boxed(false) && self.layout.variant(crate::ui::layout::Component::Conversation, "send") == "enter" }

    /// The send pill / send button (part of `composer`, draw.rs). Returns whether Send was clicked.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn composer_send_buttons(&mut self, ui: &mut egui::Ui, t: &Th, pr: Rect, _light: bool, st: &mut St, id: &String, ctx: &egui::Context, edit: bool) -> bool {
        let mut now_send = false;
        // "New message": one round send button where the schedule half sits, no schedule.
        if id == super::super::new_message::DRAFT_ID {
            let cr = Rect::from_min_max(pos2(pr.center().x, pr.top()), pr.max);
            let s = ui.interact(cr, ui.id().with("send"), Sense::click());
            crate::ui::theme::fx::send_button(cr);
            ui.painter().circle_stroke(cr.center(), pr.height() / 2.0 - 0.5, Stroke::new(1.0_f32, t.c(C::ComposerSendBorder)));
            self.icons.paint(ui, "send-filled", Rect::from_center_size(cr.center(), Vec2::splat(16.0)), if s.hovered() { t.text1 } else { t.c(C::ComposerIconDim) });
            if s.on_hover_text(tr("Send")).clicked() { now_send = true; }
        } else {
        // Sent with Enter only: no buttons; "Send later" opens from the tools.
        if !edit && self.send_hidden() {
            let at = |tool: &'static str| ctx.data(|d| d.get_temp::<Rect>(egui::Id::new((crate::app::bus::TOOL_ANCHOR, tool))));
            let anchor = at("later").or(at("more")).unwrap_or(pr);
            let clicked = ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new(LATER))).unwrap_or(false) && self.drafts.get(id).is_some_and(|d| !d.trim().is_empty());
            self.sched_composer(ctx, t, anchor, clicked, st, id);
            return false;
        }
        // Send pill: send | schedule. Night Chat: two plain 32 pt buttons (box_send_rect).
        let nc = boxed(edit);
        let (sr, cr) = if nc {
            let b = crate::ui::look::icon_button().0;
            (Rect::from_min_size(pr.min, Vec2::splat(b)), Rect::from_min_size(pos2(pr.right() - b, pr.top()), Vec2::splat(b)))
        } else {
            ui.painter().rect_stroke(pr, 13.0, Stroke::new(1.0_f32, t.c(C::ComposerSendBorder)), egui::StrokeKind::Inside);
            ui.painter().vline(pr.center().x, pr.y_range().shrink(6.0), Stroke::new(1.0_f32, t.c(C::ComposerSendBorder)));
            (Rect::from_min_max(pr.min, pos2(pr.center().x, pr.bottom())), Rect::from_min_max(pos2(pr.center().x, pr.top()), pr.max))
        };
        // States: both halves are disabled (dim #6F6F6F) until there is something to send; "Send later" needs text and isn't
        // offered while editing. Enabled glyphs: label-primary.
        let has_text = self.drafts.get(id).is_some_and(|d| !d.trim().is_empty());
        let can_send = has_text || !st.chips.is_empty() || self.gif_staged(&id) || (!edit && self.quote_waiting(&id));
        let can_sched = has_text && !edit;
        let s = ui.interact(sr, ui.id().with("send"), if can_send { Sense::click() } else { Sense::hover() });
        let k = ui.interact(cr, ui.id().with("later"), if can_sched { Sense::click() } else { Sense::hover() });
        let dim = t.c(C::ComposerIconDim);
        let on = |hov: bool| if hov { t.text1 } else { t.text1.gamma_multiply(0.85) };
        if !nc { crate::ui::theme::fx::send_button(sr); }
        if can_send && crate::ui::theme::decor::on(collabhost_plugin_api::deco::SEND_BUTTON) {
            // a soft gradient under the glyph (it stays readable) and a gradient outline round the pill
            crate::ui::theme::decor::fill(ui.painter(), sr.shrink(2.0), 11.0, &crate::ui::theme::decor::stripes(), 0.0, 0.32);
            crate::ui::theme::decor::outline(ui.painter(), pr, 13.0, 1.5, &crate::ui::theme::decor::stripes(), 0.0);
        }
        let glyph = if nc { crate::ui::look::icon_button().2 } else { 16.0 };
        if nc {
            if can_send && s.hovered() { ui.painter().rect_filled(sr, 8.0, t.selected); }
            if can_sched && k.hovered() { ui.painter().rect_filled(cr, 8.0, t.selected); }
        } else {
            if can_send && s.hovered() { ui.painter().rect_filled(sr.shrink(2.0), egui::CornerRadius { nw: 11, sw: 11, ne: 0, se: 0 }, t.hover); }
            if can_sched && k.hovered() { ui.painter().rect_filled(cr.shrink(2.0), egui::CornerRadius { nw: 0, sw: 0, ne: 11, se: 11 }, t.hover); }
        }
        self.icons.paint(ui, "send-filled", Rect::from_center_size(sr.center(), Vec2::splat(glyph)), if can_send { on(s.hovered()) } else { dim });
        self.icons.paint(ui, "recents-bold", Rect::from_center_size(cr.center(), Vec2::splat(glyph)), if can_sched { on(k.hovered()) } else { dim });
        if s.on_hover_text(tr("Send")).clicked() && can_send { now_send = true; }
        let k_clicked = k.on_hover_text(tr("Send later")).clicked() && can_sched;
        self.sched_composer(ctx, t, cr, k_clicked, st, id);
        } // end of the two send variants
        now_send
    }

    /// The "Send later" menu at `anchor` (toggled by `clicked`): the composer's message is kept for the time picked
    /// (ui/schedule_send.rs); emoticons and mentions as when sending.
    fn sched_composer(&mut self, ctx: &egui::Context, t: &Th, anchor: Rect, clicked: bool, st: &mut St, id: &String) {
        let Some(due) = self.sched_menu(ctx, t, anchor, clicked) else { return };
        let now = ctx.input(|i| i.time);
        let mut text = self.drafts.get(id).cloned().unwrap_or_default();
        if self.emoticons_on() { text = ct::parse_emoticons(&text); }
        if !text.trim().is_empty() {
            let refs = ct::live_mentions(&text, &st.mentions).into_iter().map(|m| crate::richtext::MentionRef { id: m.id.clone(), name: m.name.clone(), all: m.all }).collect();
            self.sched_add(id, text.trim().to_string(), refs, due, now);
            self.drafts.insert(id.clone(), String::new());
            st.mentions.clear(); st.emoji_q = None; st.ment_q = None;
            self.save_drafts();
        }
    }
}
