//! The message composer (bottom of the chat): toolbar, text box, send pill, emoji `:name` autocomplete, `@mention` popup,
//! emoticon replacement, markdown legend + formatting, edit overlay, attachment chips, drafts. Pure text logic lives in
//! `composer_text.rs`, the popups in `emoji_autocomplete.rs` / `mention_popup.rs`.
//!
//! The action bar has the "M" markdown button and no rich-text toolbar by default; the rich-text toolbar (Bold, Italic,
//! Underline, Strikethrough, Heading 1-3, Link, More) is only shown when the settings key
//! `composer_rich_toolbar` is true. egui's TextEdit has no rich text: the formatting commands insert markdown (or `<u>`,
//! `<sub>`, `<sup>`) markers in both modes. Mentions are stored beside the text (`St::mentions`) and drawn in the mention colour.
use crate::*;
use super::composer_text::{self as ct, Format, Mention};
use super::{emoji_autocomplete as eac, mention_popup as mp};

/// A staged file: every chip is a file on disk (pasted images / captures are written to the staging folder first), see
/// ui/attach/.
#[derive(Clone, Default)]
pub(crate) struct Chip { pub name: String, pub size: u64, pub path: PathBuf, pub image: bool }

#[derive(Clone, Default)]
struct St {
    space: String, loaded: bool,
    mentions: Vec<Mention>,
    md: bool, legend: bool, legend_anchor: Option<Rect>, rich: bool,
    chips: Vec<Chip>,
    /// Inner width of the staging area at the last frame (the flow's rows depend on it); 0 = not drawn yet.
    chips_w: f32,
    emoji_q: Option<(usize, String)>, emoji_sel: usize, emoji_cancel: Option<usize>,
    ment_q: Option<(usize, String)>, ment_sel: usize, ment_cancel: Option<usize>, ment_dir: Option<bool>,
    rows: usize, confirm_all: bool, was_focused: bool,
    /// The edited message the field was last focused for (`edit_focus_due`).
    edit_focused: Option<String>,
    /// The message being edited in the previous frame.
    edit_prev: Option<String>,
}

/// No extra row inside the composer while editing: the 56 pt title sits above the input box (ui/edit_overlay.rs).
const EDIT_HDR: f32 = 0.0;
// Text row top below the composer line (pt), and the space under the text row: placeholder glyphs 65.6 pt below the line and
// 22.4 pt above the bottom, composer 99.2 pt in total. The text box draws its glyphs 5 pt below the box top.
// Standard density: 60.6 and 13.6 (99.2 - 60.6 - 25, one text row).
fn base_top() -> f32 { crate::ui::theme::density::m().composer_text_top }
fn bottom_pad() -> f32 { crate::ui::theme::density::m().composer_bottom_pad }
const LINE_H: f32 = 20.0;
const CID: &str = "composer-edit";
const PIC_W: f32 = 22.0; // an emoji picture in the box: 20 px + 2 px air

/// Height of the staging area for the composer state (one row until its width is known).
fn chips_height(st: &St) -> f32 { super::attach::staging_height(st.chips.len(), if st.chips_w > 0.0 { st.chips_w } else { f32::INFINITY }) }

fn st_get(ctx: &egui::Context) -> St { ctx.data(|d| d.get_temp::<St>(egui::Id::new("composer-st"))).unwrap_or_default() }
fn st_put(ctx: &egui::Context, st: St) { ctx.data_mut(|d| d.insert_temp(egui::Id::new("composer-st"), st)); }

/// Layout: (text row top offset from the composer line, text row height, total composer height).
/// Rows the text box shows: the text's own rows up to 6, but at least the height the user dragged the box to (`composer_rows`,
/// which may exceed 6); text beyond that scrolls.
fn eff_rows(rows: usize, user: usize) -> usize { rows.min(6).max(user).max(1) }
/// The user's dragged box height in rows (0 = automatic).
fn user_rows(settings: &serde_json::Value) -> usize { settings["composer_rows"].as_u64().unwrap_or(0) as usize }

fn metrics(edit: bool, rich: bool, chips_h: f32, rows: usize) -> (f32, f32, f32) {
    let mut top = base_top() + if edit { EDIT_HDR } else { 0.0 };
    if rich { top += 30.0; }
    top += chips_h; // the staging area (68 .. 92), 0 without files
    let h = 25.0 + (rows.max(1) - 1) as f32 * LINE_H; // callers pass the effective rows (`eff_rows`)
    (top, h, top + h + bottom_pad())
}

/// The boxed composer (`conversation` variant `composer: box`, Night Chat): a box with corner 8, 8 pt from the conversation's sides and bottom, at least 56
/// high: the text row's 22 pt line 17 below its top and above its bottom, the attach button at the left and the other tools
/// at the right as 32 pt buttons 8 apart, centred on the first line. The reply line, rich-text toolbar and staged files stack
/// above the text inside the box.
const BOX_MARGIN: f32 = 8.0;
const BOX_MIN_H: f32 = 56.0;
const BOX_TEXT_PAD: f32 = 15.5; // the 25 pt text box's top; its glyph line is 17 below the box top
const BOX_REPLY_H: f32 = 22.0;
const BOX_RICH_H: f32 = 36.0;
/// Whether the composer has Night Chat's look (not while editing: the edit overlay keeps its own).
fn boxed(edit: bool) -> bool { crate::ui::look::get().composer_box && !edit }
/// Height of the composer's place at the bottom of the conversation while it shows an empty one-line box: the box and its
/// bottom margin (the read-only notice of a closed or announcement space takes this place in the boxed look).
pub(crate) const BOX_IDLE_H: f32 = BOX_MIN_H + BOX_MARGIN;
/// The empty one-line box in the composer's place `area` (its full width, at least [`BOX_IDLE_H`] high), and how it is
/// painted: corner 8, the composer colour, a faint outline.
pub(crate) fn idle_box(area: Rect) -> Rect {
    Rect::from_min_max(pos2(area.left() + BOX_MARGIN, area.bottom() - BOX_IDLE_H), pos2(area.right() - BOX_MARGIN, area.bottom() - BOX_MARGIN))
}
pub(crate) fn paint_box(p: &egui::Painter, t: &Th, r: Rect) { p.rect(r, 8.0, t.composer, Stroke::new(1.0_f32, crate::alpha(hex(0x97979F), 0.04)), egui::StrokeKind::Inside); }
/// Night Chat's stack above the text: the reply line, the rich-text toolbar, the staged files.
fn box_above(reply: bool, rich: bool, chips_h: f32) -> f32 { (if reply { BOX_REPLY_H } else { 0.0 }) + (if rich { BOX_RICH_H } else { 0.0 }) + chips_h }
/// `metrics` for Night Chat: (the text row's top below the box top, its height, the box height plus its bottom margin).
fn box_metrics(reply: bool, rich: bool, chips_h: f32, rows: usize) -> (f32, f32, f32) {
    let above = box_above(reply, rich, chips_h);
    let h = 25.0 + (rows.max(1) - 1) as f32 * LINE_H;
    (above + BOX_TEXT_PAD, h, above + (2.0 * BOX_TEXT_PAD + h).max(BOX_MIN_H) + BOX_MARGIN)
}

fn set_sel(ctx: &egui::Context, a: usize, b: usize) {
    let cid = egui::Id::new(CID);
    let mut state = egui::TextEdit::load_state(ctx, cid).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(a), egui::text::CCursor::new(b))));
    state.store(ctx, cid);
}
/// An edit just started (menu "Edit message", the hover pencil, Up / Shift+Up): the edit field takes the keyboard in the frame it
/// appears, with the caret after the text (`len` chars), so typing goes on at once. `editing`: the message being edited now;
/// `seen`: the one the field was last focused for (kept in `St`). True once per started edit.
fn edit_focus_due(editing: Option<&str>, seen: Option<&str>) -> bool { editing.is_some() && editing != seen }
fn focus_at_end(ctx: &egui::Context, len: usize) {
    ctx.memory_mut(|m| m.request_focus(egui::Id::new(CID)));
    set_sel(ctx, len, len);
}
fn get_sel(ctx: &egui::Context, len: usize) -> (usize, usize) {
    egui::TextEdit::load_state(ctx, egui::Id::new(CID)).and_then(|s| s.cursor.char_range()).map_or((len, len), |r| (r.secondary.index.min(len), r.primary.index.min(len)))
}

/// Composer formatting keys (from the shortcut table): AddLink Ctrl+K, ToggleBold/Italic/Underline Ctrl+B/I/U, ToggleMarkdown
/// Alt+Shift+M, ToggleNumberList Alt+Shift+O, ToggleBulletList Alt+Shift+U, ToggleCodeBlock Alt+Shift+0, Headings Alt+Shift+1/2/3,
/// ToggleStrikeThrough Alt+K, ToggleInlineCode Alt+Shift+K, Subscript Ctrl+=, Superscript Ctrl+Shift+=, AddGif Ctrl+G.
#[derive(Clone, Copy, PartialEq, Debug)]
enum KeyAct { Fmt(Format), ToggleMarkdown, Gif }
fn local_format_keys(i: &mut egui::InputState) -> Option<KeyAct> {
    let as_ = Modifiers::ALT | Modifiers::SHIFT;
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;
    let table: [(Modifiers, Key, KeyAct); 18] = [
        (Modifiers::COMMAND, Key::B, KeyAct::Fmt(Format::Bold)), (Modifiers::COMMAND, Key::I, KeyAct::Fmt(Format::Italic)),
        (Modifiers::COMMAND, Key::U, KeyAct::Fmt(Format::Underline)), (Modifiers::COMMAND, Key::K, KeyAct::Fmt(Format::Link)),
        (as_, Key::M, KeyAct::ToggleMarkdown), (as_, Key::O, KeyAct::Fmt(Format::NumberList)), (as_, Key::U, KeyAct::Fmt(Format::BulletList)),
        (as_, Key::Num0, KeyAct::Fmt(Format::CodeBlock)), (as_, Key::Num1, KeyAct::Fmt(Format::Heading(1))), (as_, Key::Num2, KeyAct::Fmt(Format::Heading(2))),
        (as_, Key::Num3, KeyAct::Fmt(Format::Heading(3))), (as_, Key::K, KeyAct::Fmt(Format::InlineCode)), (Modifiers::ALT, Key::K, KeyAct::Fmt(Format::Strike)),
        (cs, Key::Equals, KeyAct::Fmt(Format::Sup)), (cs, Key::Plus, KeyAct::Fmt(Format::Sup)), (Modifiers::COMMAND, Key::Equals, KeyAct::Fmt(Format::Sub)),
        (Modifiers::COMMAND, Key::Plus, KeyAct::Fmt(Format::Sup)), (Modifiers::COMMAND, Key::G, KeyAct::Gif),
    ];
    // As `consume_key` (extra Shift / Alt ignored, so the more specific entry comes first), plus: digits by their physical key
    // (Alt+Shift+1 is "!" on DE/CH) and the text an Alt key typed goes too.
    let digit = |k: Key| matches!(k, Key::Num0 | Key::Num1 | Key::Num2 | Key::Num3);
    table.iter().find_map(|&(m, k, a)| {
        let pos = i.events.iter().position(|e| matches!(e, egui::Event::Key { key, physical_key, pressed: true, modifiers, .. }
            if (*key == k || digit(k) && *physical_key == Some(k)) && modifiers.matches_logically(m)))?;
        crate::shortcuts::take_key(&mut i.events, pos);
        Some(a)
    })
}

fn mention_colour(t: &Th) -> Color32 { t.at(tok!("message-bodyText-mention-all-text")) }

fn em_none(items: &[&eac::Item]) -> bool { items.is_empty() }

/// The field's focus filter (egui's `Memory::begin_pass` moves / drops the focus on keys the filter does not match). While the
/// emoji or mention popup is open, Tab picks the row and Esc only closes the popup, so both keep the focus in the field. The
/// arrows always stay in the field (TextEdit's default).
fn focus_filter(popup_open: bool, editing: bool) -> egui::EventFilter {
    egui::EventFilter { tab: popup_open, escape: popup_open || editing, horizontal_arrows: true, vertical_arrows: true }
}

/// The composer's own popup layers (emoji suggestions, mention list): a press on them keeps the field's focus.
const POPUP_LAYERS: [&str; 2] = ["emoji-autocomplete", "mention-popup"];
fn is_popup_layer(l: egui::LayerId) -> bool { l.order == egui::Order::Foreground && POPUP_LAYERS.iter().any(|n| l.id == egui::Id::new(*n)) }
/// A primary/secondary press this frame landed on one of the composer popups (layer hit test uses last frame's areas).
fn popup_pressed(ctx: &egui::Context) -> bool {
    let p = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None });
    p.and_then(|p| ctx.layer_id_at(p)).is_some_and(is_popup_layer)
}

/// Where the char ranges `(start, end)` of a laid-out text ended up: x of the first glyph .. x of the glyph after the range, and the row, relative to the galley.
fn cluster_rects(g: &egui::Galley, ranges: &[(usize, usize)]) -> Vec<Option<Rect>> {
    let mut out = vec![None; ranges.len()];
    let mut off = 0usize;
    for row in &g.rows {
        let n = row.glyphs.len();
        for (k, &(a, b)) in ranges.iter().enumerate() {
            if a >= off && a < off + n {
                let x0 = row.glyphs[a - off].pos.x;
                let x1 = if b < off + n { row.glyphs[b - off].pos.x } else { row.rect.right() };
                out[k] = Some(Rect::from_min_max(pos2(x0, row.rect.top()), pos2(x1.max(x0), row.rect.bottom())));
            }
        }
        off += n + usize::from(row.ends_with_newline);
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::*;
    #[test]
    fn popup_keeps_esc_and_tab_in_the_field() {
        let key = |k| egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        let open = super::focus_filter(true, false);
        let closed = super::focus_filter(false, false);
        // Matches = the field keeps the key (egui does not move / drop the focus).
        assert!(open.matches(&key(egui::Key::Escape)) && open.matches(&key(egui::Key::Tab)));
        assert!(!closed.matches(&key(egui::Key::Escape)), "no popup: Esc goes on (edit / reply cancel, then focus)");
        assert!(!closed.matches(&key(egui::Key::Tab)), "no popup: Tab moves the focus as usual");
        // Editing: Esc stays in the field and cancels the edit; Tab still moves the focus.
        let editing = super::focus_filter(false, true);
        assert!(editing.matches(&key(egui::Key::Escape)) && !editing.matches(&key(egui::Key::Tab)));
        for f in [open, closed] { assert!(f.matches(&key(egui::Key::ArrowLeft)) && f.matches(&key(egui::Key::ArrowUp))); }
    }

    /// Starting an edit focuses the edit field once, with the caret after the text: the next frame's TextEdit has the keyboard
    /// and typing appends (no click needed). Another edit focuses again; leaving edit mode doesn't.
    #[test]
    fn starting_an_edit_focuses_the_field_at_the_end() {
        use super::{edit_focus_due as due, CID};
        assert!(due(Some("a"), None) && due(Some("b"), Some("a")));
        assert!(!due(Some("a"), Some("a")) && !due(None, Some("a")) && !due(None, None));
        let ctx = egui::Context::default();
        let mut text = String::from("héllo");
        let mut frame = |first: bool, typed: Option<&str>| {
            let mut input = egui::RawInput::default();
            if let Some(t) = typed { input.events.push(egui::Event::Text(t.into())); }
            let mut out = None;
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if first { super::focus_at_end(ui.ctx(), text.chars().count()); }
                    out = Some(egui::TextEdit::multiline(&mut text).id(egui::Id::new(CID)).show(ui));
                });
            });
            let o = out.unwrap();
            (o.response.has_focus(), o.state.cursor.char_range().map(|r| r.primary.index))
        };
        assert_eq!(frame(true, None), (true, Some(5)), "focused in the frame it appears, caret at the end");
        frame(false, Some("!"));
        assert_eq!(text, "héllo!", "typing goes on at the end without a click");
    }
}

mod draw;
mod restore; // first frame / space switch
mod bar; // toolbar row + send pill
mod actions;

#[cfg(test)]
mod resize_tests {
    use super::eff_rows;
    #[test]
    fn dragged_height_is_a_minimum_and_may_exceed_six_rows() {
        assert_eq!(eff_rows(1, 0), 1);
        assert_eq!(eff_rows(9, 0), 6, "automatic growth stops at 6 rows, then the text scrolls");
        assert_eq!(eff_rows(2, 10), 10, "the dragged height holds even for short text");
        assert_eq!(eff_rows(30, 10), 10, "longer text scrolls inside the dragged height");
    }
}
