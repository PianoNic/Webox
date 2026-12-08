//! External chats in the window: their rows in the space list, and the open one (extras/plugins/chats.rs holds the data).
//!
//! While one is open `App::selected` is None, so nothing made for Webex spaces (composer, drafts, calls, files, GIFs, threads,
//! forwarding, shortcuts) can act on it. The message list is the ordinary one; its message actions (reactions, reply, edit,
//! delete) are those the chat's plugin does (`chats::Can`) and go to that plugin only (`App::toggle_reaction`, `start_reply`,
//! `start_edit`, `delete_message` hand an external message to it). The message box is one of its own, whose text goes to the
//! chat's plugin (`Plugins::chat_send`, `chat_reply`, `chat_edit`) and nowhere else.
//!
//! Each plugin's chats are either a space of their own (default; Settings > Plugins > the plugin, "Show in its own space"): an
//! icon in the navigation (the rail, or the server bar) that opens a list of only its chats beside the open one; or listed with
//! the Webex spaces under the plugin's heading.
use crate::extras::plugins::chats::{Row, Source};
use crate::*;
use serde_json::Value;

#[derive(Default)]
pub(crate) struct Ext {
    /// The open external chat.
    pub open: Option<String>,
    /// The plugin whose own space is on screen (its key), instead of the Webex list.
    pub space: Option<String>,
    /// (chat, newest message) last reported as read.
    read: (String, String),
    /// The plugins' icons as textures: key -> (icon id, texture).
    icons: std::collections::HashMap<String, (u64, egui::TextureHandle)>,
    /// My message being edited (full id), and the text in the message box meanwhile (the chat's draft waits).
    edit: Option<String>,
    edit_text: String,
    /// The message the next one answers (full id) and who wrote it.
    reply: Option<(String, String)>,
    /// The message box takes the keyboard on the next frame (after "Edit" or "Reply").
    focus: bool,
    /// Where I last said that I type, and when (egui time).
    typed: Option<(String, f64)>,
}

/// settings.json: plugin key -> whether its chats have a space of their own.
const OWN_KEY: &str = "plugin_chat_spaces";
/// Whether `plugin`'s chats have a space of their own (on unless switched off).
pub(crate) fn own_space(settings: &Value, plugin: &str) -> bool { settings[OWN_KEY][plugin].as_bool().unwrap_or(true) }
pub(crate) fn set_own_space(settings: &mut Value, plugin: &str, on: bool) {
    if !settings[OWN_KEY].is_object() { settings[OWN_KEY] = serde_json::json!({}); }
    settings[OWN_KEY][plugin] = Value::Bool(on);
}
/// The rows a list shows: in a plugin's own space (`space`) only its chats; in the Webex list (None) the chats of the plugins
/// without a space of their own.
pub(crate) fn rows_in(rows: Vec<Row>, space: Option<&str>, own: impl Fn(&str) -> bool) -> Vec<Row> {
    rows.into_iter().filter(|r| match space { Some(k) => r.plugin == k, None => !own(&r.plugin) }).collect()
}
/// Unread chats listed with the Webex spaces (the Messaging / home badge); those in a space of their own badge its icon.
pub(crate) fn mixed_unread(sources: &[Source], own: impl Fn(&str) -> bool) -> usize { sources.iter().filter(|s| !own(&s.key)).map(|s| s.unread).sum() }

/// Height of the line above the message box (where the chat comes from, the plugin's status) and of the box's text rows.
const LINE_H: f32 = 22.0;
const ROW_H: f32 = 22.0;
const ROWS_MAX: usize = 6;
/// A start of my typing is said at most this often (s) while I type.
const TYPING_EVERY: f64 = 5.0;

/// The typing line: "Anna is typing…", "Anna and Ben are typing…", "Several people are typing…".
pub(crate) fn typing_line(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [a] => crate::trq!("%1 is typing…", a),
        [a, b] => crate::trq!("%1 and %2 are typing…", a, b),
        _ => crate::trq!("Several people are typing…").into_owned(),
    }
}

/// Whether I say now that I started typing: text in the box that changed, and no start said in the last 5 s in this chat.
pub(crate) fn typing_due(text: &str, changed: bool, last: Option<&(String, f64)>, space: &str, now: f64) -> bool {
    changed && !text.trim().is_empty() && last.is_none_or(|(s, t)| s != space || now - t >= TYPING_EVERY)
}

impl App {
    pub(crate) fn open_external(&mut self, id: String) {
        if self.plugins.chat_info(&id).is_none() { return; }
        (self.selected, self.new_space, self.team_sel) = (None, None, None);
        self.tab = Tab::Messaging;
        self.ext.space = self.plugins.chat_plugin(&id).filter(|k| own_space(&self.settings, k));
        self.plugins.chat_opened(&id);
        self.ext.open = Some(id);
    }

    /// The plugins whose chats have a space of their own (an icon in the navigation each).
    pub(crate) fn chat_spaces(&self) -> Vec<Source> { self.plugins.chat_sources().into_iter().filter(|s| own_space(&self.settings, &s.key)).collect() }
    /// Whether a chat listed with the Webex spaces is unread.
    pub(crate) fn mixed_chat_unread(&self) -> bool { mixed_unread(&self.plugins.chat_sources(), |k| own_space(&self.settings, k)) > 0 }
    /// The plugin whose own space is on screen.
    pub(crate) fn chat_space(&self) -> Option<String> {
        let k = self.ext.space.as_deref().filter(|_| self.tab == Tab::Messaging && self.team_sel.is_none())?;
        self.chat_spaces().into_iter().find(|s| s.key == k).map(|s| s.key)
    }
    /// Opens `plugin`'s own space: its chat that was open, else its first one.
    pub(crate) fn open_chat_space(&mut self, plugin: &str) {
        (self.tab, self.team_sel, self.new_space) = (Tab::Messaging, None, None);
        self.ext.space = Some(plugin.to_string());
        if self.ext.open.as_ref().is_some_and(|id| self.selected.is_none() && self.plugins.chat_plugin(id).as_deref() == Some(plugin)) { return; }
        (self.selected, self.ext.open) = (None, None);
        if let Some(first) = self.plugins.chat_rows().into_iter().find(|r| r.plugin == plugin) { self.open_external(first.id); }
    }
    /// A plugin's icon as a texture (made once per icon), None without one.
    /// The bool: the icon is a mask (an SVG), to be drawn in the navigation's icon colour.
    pub(crate) fn chat_icon(&mut self, ctx: &egui::Context, s: &Source) -> Option<(egui::TextureId, [usize; 2], bool)> {
        let icon = s.icon.as_ref()?;
        if self.ext.icons.get(&s.key).is_none_or(|t| t.0 != icon.id) {
            let tex = ctx.load_texture(format!("chat-icon-{}", s.key), (*icon.image).clone(), egui::TextureOptions::LINEAR);
            self.ext.icons.insert(s.key.clone(), (icon.id, tex));
        }
        self.ext.icons.get(&s.key).map(|t| (t.1.id(), t.1.size(), icon.mask))
    }

    /// The external chat on screen; none once a space is open or its plugin took it away.
    pub(crate) fn external_open(&mut self) -> Option<String> {
        if self.selected.is_some() || self.ext.open.as_ref().is_some_and(|id| self.plugins.chat_info(id).is_none()) { self.ext.open = None; }
        self.ext.open.clone()
    }

    /// "Edit message" on my message `m` of an external chat: its text goes into the message box until it is sent or Esc.
    pub(crate) fn external_edit(&mut self, m: &Message) {
        if !m.mine || m.deleted != 0 { return; }
        self.ext.edit = Some(m.id.clone());
        self.ext.edit_text = m.text.clone();
        (self.ext.reply, self.ext.focus) = (None, true);
    }

    /// "Reply" to `m` of an external chat: the next message answers it.
    pub(crate) fn external_reply(&mut self, m: &Message) {
        let who = if m.mine { tr("You").to_string() } else { m.author.clone() };
        (self.ext.reply, self.ext.edit, self.ext.focus) = (Some((m.id.clone(), who)), None, true);
    }

    /// The external chats in the space list: a section per plugin under its heading, each row with where it comes from. In a
    /// plugin's own space only its chats, in the Webex list those of the plugins without one. Nothing without any.
    pub(crate) fn external_rows(&mut self, ui: &mut egui::Ui, t: &Th) {
        if self.tab != Tab::Messaging || self.team_sel.is_some() { return; }
        let q = self.search.to_lowercase();
        let space = self.chat_space();
        let rows: Vec<_> = rows_in(self.plugins.chat_rows(), space.as_deref(), |k| own_space(&self.settings, k)).into_iter().filter(|r| {
            let tab = match self.list_tab { ListTab::All => true, ListTab::Direct => r.direct, ListTab::Spaces => !r.direct, ListTab::Public => false };
            let f = match self.filter { Filter::None => true, Filter::Unread | Filter::Notifications => r.unread, _ => false };
            tab && f && (q.is_empty() || r.title.to_lowercase().contains(&q))
        }).collect();
        for src in self.plugins.chat_sources() {
            let mine: Vec<&Row> = rows.iter().filter(|r| r.plugin == src.key).collect();
            if mine.is_empty() || !self.section(ui, t, "external", &src.section, false) { continue; }
            ui.add_space(3.0);
            for r in mine { self.external_row(ui, t, r); }
        }
    }

    fn external_row(&mut self, ui: &mut egui::Ui, t: &Th, r: &Row) {
        let pitch = crate::ui::theme::density::ListRow::current(self.compact_view()).pitch;
        let place = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), pitch));
        if !ui.is_rect_visible(place) { ui.allocate_exact_size(place.size(), Sense::hover()); return; }
        self.row_salt = r.id.clone();
        let open = self.ext.open.as_ref() == Some(&r.id);
        // The chat's picture when its plugin gave one (`chats.avatar`), else initials.
        let photo = self.photo(ui.ctx(), &r.id);
        let resp = self.row(ui, t, &r.title, &r.label, t.text2, open, r.unread, !r.direct, None, None, photo);
        self.row_salt.clear();
        if resp.clicked() { self.open_external(r.id.clone()); }
    }

    /// The open external chat: its header, messages and message box in the conversation's card.
    pub(crate) fn external_conversation(&mut self, ui: &mut egui::Ui, t: &Th, id: &str) {
        let Some(info) = self.plugins.chat_info(id) else { return };
        let full = ui.max_rect();
        let card = Rect::from_min_max(full.min, pos2(full.max.x + 10.0, full.max.y));
        vgrad(ui.painter(), card, L::CardRadius.get(), t.conv, t.conv_b);
        crate::ui::theme::decor::card(ui.painter(), card, L::CardRadius.get(), false);
        // Header: the title and where the chat comes from.
        let head = Rect::from_min_size(full.min, Vec2::new(full.width(), 49.0));
        ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, t.sep));
        let badge = ui.painter().layout_no_wrap(info.label.clone(), F::Secondary.font(), t.text1);
        let bw = badge.size().x + 16.0;
        let title = super::chrome::fit_text(ui.painter(), head.left() + 21.0, head.center().y, &info.title, F::Title.semibold(), t.text1, (head.width() - bw - 60.0).max(40.0));
        let br = Rect::from_min_size(pos2(title.right() + 10.0, head.center().y - 11.0), Vec2::new(bw, 22.0));
        ui.painter().rect_filled(br, 11.0, t.selected);
        ui.painter().galley(br.center() - badge.size() / 2.0, badge, t.text1);

        // An edit or reply of another chat (or one the plugin cannot do) ends here.
        let mine = |m: &str| m.len() > id.len() && m.starts_with(id) && m.as_bytes()[id.len()] == b'/';
        if self.ext.edit.as_deref().is_some_and(|m| !mine(m) || !info.can.edit) { self.ext.edit = None; }
        if self.ext.reply.as_ref().is_some_and(|(m, _)| !mine(m) || !info.can.reply) { self.ext.reply = None; }
        let editing = self.ext.edit.clone();
        let mut draft = if editing.is_some() { std::mem::take(&mut self.ext.edit_text) } else { self.plugins.chat_draft(id) };
        let before = draft.clone();
        let rows = draft.matches('\n').count().saturating_add(1).min(ROWS_MAX);
        let box_h = LINE_H + rows as f32 * ROW_H + 20.0;
        let strip = Rect::from_min_max(pos2(full.left(), full.bottom() - box_h), full.max);
        // Messages.
        let body = Rect::from_min_max(pos2(full.left(), head.bottom()), pos2(full.right(), strip.top()));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        let msgs = if info.loaded { self.plugins.chat_messages(id) } else { vec![] };
        if info.loaded {
            if let Some(last) = msgs.last().filter(|_| self.window_active() && self.settings["read_receipts"] != false) {
                if self.ext.read.0 != id || self.ext.read.1 != last.id {
                    self.ext.read = (id.to_string(), last.id.clone());
                    self.plugins.chat_read(id, &last.id);
                }
            }
            // Pictures come from the plugin (it fetches them from its service); each is asked for once.
            if info.can.pictures {
                for m in &msgs { for a in &m.images { if self.photos.image_bytes(&a.key).is_none() { self.plugins.chat_want(m, a); } } }
            }
            self.message_list(&mut b, t, id, &msgs);
        } else { self.list_loading_view(&mut b, id, super::messages::ListLoad::Loading); }

        // Message box. The line above it: editing / replying (with a cross that cancels), else sending, the plugin's status
        // or who is typing.
        ui.painter().rect_filled(strip, 0.0, t.composer);
        let banner = match (&editing, &self.ext.reply) {
            (Some(_), _) => Some(crate::trq!("Editing message").into_owned()),
            (None, Some((_, who))) => Some(crate::trq!("Replying to %1", who)),
            _ => None,
        };
        let (line, error) = match &banner {
            Some(b) => (b.clone(), false),
            None if info.sending => (crate::trq!("Sending…").into_owned(), false),
            None if !info.status.1 && !info.typing.is_empty() => (typing_line(&info.typing), false),
            None => info.status.clone(),
        };
        let col = if error { t.c(C::Danger) } else { t.text2 };
        let ly = strip.top() + LINE_H / 2.0 + 2.0;
        let mut cancel = false;
        if banner.is_some() {
            let x = Rect::from_center_size(pos2(strip.right() - 32.0, ly), Vec2::splat(20.0));
            let resp = ui.interact(x, egui::Id::new(("external-cancel", id)), Sense::click());
            if resp.hovered() { ui.painter().circle_filled(x.center(), 10.0, t.hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
            self.icons.paint(ui, "cancel-regular", Rect::from_center_size(x.center(), Vec2::splat(12.0)), t.text2);
            cancel = resp.on_hover_text(tr("Cancel")).clicked();
        }
        super::chrome::fit_text(ui.painter(), strip.left() + 21.0, ly, &line, F::Secondary.font(), col, strip.width() - 74.0);
        let send = Rect::from_center_size(pos2(strip.right() - 32.0, strip.bottom() - 10.0 - ROW_H / 2.0), Vec2::splat(28.0));
        let field = Rect::from_min_max(pos2(strip.left() + 21.0, strip.top() + LINE_H + 8.0), pos2(send.left() - 12.0, strip.bottom() - 10.0));
        let fid = egui::Id::new(("external-edit", id));
        if std::mem::take(&mut self.ext.focus) { ui.memory_mut(|m| m.request_focus(fid)); }
        let focused = ui.memory(|m| m.has_focus(fid));
        let enter = focused && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, Key::Enter)); // Shift+Enter: a new line
        // Esc ends editing or replying; the up arrow in an empty box edits my last message.
        cancel |= focused && banner.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        if focused && draft.is_empty() && editing.is_none() && info.can.edit && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) || i.consume_key(egui::Modifiers::SHIFT, Key::ArrowUp)) {
            if let Some(m) = msgs.iter().rev().find(|m| m.mine && m.deleted == 0 && m.notice.is_empty()) { let m = m.clone(); self.external_edit(&m); return self.plugins.chat_set_draft(id, draft); }
        }
        let hint = match (&editing, &self.ext.reply) {
            (Some(_), _) => tr("Edit message").to_string(),
            (None, Some((_, who))) => crate::trq!("Reply to %1", who),
            _ => crate::trq!("Write a message to %1 (%2)", &info.title, &info.label),
        };
        let mut e = ui.new_child(egui::UiBuilder::new().max_rect(field).layout(egui::Layout::left_to_right(egui::Align::Min)));
        egui::ScrollArea::vertical().id_salt(("external-scroll", id)).max_height(field.height()).auto_shrink([false, true]).show(&mut e, |ui| {
            ui.add(egui::TextEdit::multiline(&mut draft).id(fid).hint_text(RichText::new(hint).color(t.text2)).desired_rows(1).desired_width(field.width() - 12.0)
                .frame(false).margin(Vec2::ZERO).font(F::Title.font()).char_limit(super::composer_text::MAX_CHARS));
        });
        let can = !draft.trim().is_empty();
        let resp = ui.interact(send, egui::Id::new(("external-send", id)), if can { Sense::click() } else { Sense::hover() });
        if can && resp.hovered() { ui.painter().circle_filled(send.center(), 14.0, t.hover); ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        self.icons.paint(ui, "send-filled", Rect::from_center_size(send.center(), Vec2::splat(16.0)), if can { t.text1 } else { t.c(C::ComposerIconDim) });
        let go = resp.on_hover_text(tr("Send")).clicked();
        let now = ui.input(|i| i.time);
        if let Some(msg) = editing {
            // Editing: the new text goes to the plugin; an unchanged or emptied text just ends editing.
            let unchanged = msgs.iter().find(|m| m.id == msg).is_some_and(|m| m.text.trim() == draft.trim());
            if cancel || ((go || enter) && (!can || unchanged)) { self.ext.edit = None; }
            else if can && (go || enter) {
                if self.plugins.chat_edit(&msg, draft.trim()) { self.ext.edit = None; ui.memory_mut(|m| m.request_focus(fid)); }
                else { self.toast(tr("The message could not be changed."), now); }
            }
            if self.ext.edit.is_some() { self.ext.edit_text = draft; }
            return;
        }
        if cancel { self.ext.reply = None; }
        if can && (go || enter) {
            let taken = match self.ext.reply.clone() {
                Some((parent, _)) => self.plugins.chat_reply(&parent, draft.trim()),
                None => self.plugins.chat_send(id, draft.trim()),
            };
            if taken { draft.clear(); self.ext.reply = None; ui.memory_mut(|m| m.request_focus(fid)); }
            else { self.toast(tr("The message could not be sent."), now); }
        }
        // My typing, if the plugin passes it on: a start at most every 5 s while the text changes, a stop once it is empty.
        if info.can.typing {
            if typing_due(&draft, draft != before, self.ext.typed.as_ref(), id, now) {
                if let Some((old, _)) = self.ext.typed.take().filter(|(s, _)| s != id) { self.plugins.chat_typing(&old, false); }
                self.plugins.chat_typing(id, true);
                self.ext.typed = Some((id.to_string(), now));
            } else if draft.trim().is_empty() && self.ext.typed.as_ref().is_some_and(|(s, _)| s == id) {
                self.ext.typed = None;
                self.plugins.chat_typing(id, false);
            }
        }
        if !draft.is_empty() { self.plugins.chat_set_draft(id, draft); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(id: &str, plugin: &str) -> Row { Row { id: id.into(), title: id.into(), direct: true, unread: false, label: String::new(), plugin: plugin.into() } }
    fn src(key: &str, unread: usize) -> Source { Source { key: key.into(), name: key.into(), section: String::new(), icon: None, unread } }

    /// A plugin with a space of its own lists its chats only there; one without lists them with the Webex spaces.
    #[test]
    fn chats_show_in_their_own_space_or_mixed() {
        let rows = || vec![row("t1", "teams"), row("s1", "slack"), row("t2", "teams")];
        let ids = |v: Vec<Row>| v.into_iter().map(|r| r.id).collect::<Vec<_>>();
        let mut settings = json!({});
        set_own_space(&mut settings, "slack", false);
        let own = |k: &str| own_space(&settings, k);
        assert_eq!(ids(rows_in(rows(), None, own)), ["s1"]);
        assert_eq!(ids(rows_in(rows(), Some("teams"), own)), ["t1", "t2"]);
        assert_eq!(ids(rows_in(rows(), Some("slack"), own)), ["s1"]);
        // All mixed: every chat in the Webex list; all apart: none.
        assert_eq!(ids(rows_in(rows(), None, |_| false)), ["t1", "s1", "t2"]);
        assert!(ids(rows_in(rows(), None, |_| true)).is_empty());
    }

    /// The Messaging / home badge counts only the chats listed there; a space of its own badges its icon (`Source::unread`).
    #[test]
    fn unread_badges_follow_where_the_chats_are() {
        let sources = [src("teams", 2), src("slack", 3), src("quiet", 0)];
        let mut settings = json!({});
        assert_eq!(mixed_unread(&sources, |k| own_space(&settings, k)), 0);
        set_own_space(&mut settings, "slack", false);
        assert_eq!(mixed_unread(&sources, |k| own_space(&settings, k)), 3);
        set_own_space(&mut settings, "teams", false);
        assert_eq!(mixed_unread(&sources, |k| own_space(&settings, k)), 5);
    }

    /// On by default, saved per plugin in settings.json and read back from it.
    #[test]
    fn the_choice_is_saved_per_plugin() {
        let dir = std::env::temp_dir().join(format!("webox-chat-spaces-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut settings = json!({ "plugin_chat_spaces": "broken" });
        assert!(own_space(&settings, "teams"));
        set_own_space(&mut settings, "teams", false);
        set_own_space(&mut settings, "slack", true);
        crate::system::save_settings(&dir, &settings);
        let back = crate::system::load_settings(&dir);
        assert!(!own_space(&back, "teams") && own_space(&back, "slack") && own_space(&back, "other"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn typing_is_said_at_most_every_five_seconds_and_only_with_text() {
        let s = |t: f64| Some(("c1".to_string(), t));
        assert!(typing_due("h", true, None, "c1", 0.0));
        assert!(!typing_due("h", false, None, "c1", 0.0), "nothing changed");
        assert!(!typing_due("  ", true, None, "c1", 0.0), "no text");
        assert!(!typing_due("hi", true, s(10.0).as_ref(), "c1", 14.0));
        assert!(typing_due("hi", true, s(10.0).as_ref(), "c1", 15.0));
        assert!(typing_due("hi", true, s(10.0).as_ref(), "c2", 11.0), "another chat");
    }

    #[test]
    fn the_typing_line_names_one_or_two_people() {
        assert_eq!(typing_line(&[]), "");
        // In the active language (other tests switch it): checked by the names, not by a word of the language.
        let (one, two, many) = (typing_line(&["Anna".into()]), typing_line(&["Anna".into(), "Ben".into()]), typing_line(&["Ann".into(), "Bea".into(), "Cy".into()]));
        assert!(one.starts_with("Anna ") && two.starts_with("Anna ") && two.contains(" Ben ") && !many.contains("Ann") && !many.is_empty());
    }
}
