//! External chats in the window: their rows in the space list, and the open one (extras/plugins/chats.rs holds the data).
//!
//! While one is open `App::selected` is None, so nothing made for Webex spaces (composer, drafts, calls, files, GIFs, reactions,
//! threads, forwarding, shortcuts) can act on it. The message list is the ordinary one without its message actions; the message
//! box is one of its own, whose text goes to the chat's plugin (`Plugins::chat_send`) and nowhere else.
use crate::*;

#[derive(Default)]
pub(crate) struct Ext {
    /// The open external chat.
    pub open: Option<String>,
    /// (chat, newest message) last reported as read.
    read: (String, String),
}

/// Height of the line above the message box (where the chat comes from, the plugin's status) and of the box's text rows.
const LINE_H: f32 = 22.0;
const ROW_H: f32 = 22.0;
const ROWS_MAX: usize = 6;

impl App {
    pub(crate) fn open_external(&mut self, id: String) {
        if self.plugins.chat_info(&id).is_none() { return; }
        (self.selected, self.new_space) = (None, None);
        self.tab = Tab::Messaging;
        self.plugins.chat_opened(&id);
        self.ext.open = Some(id);
    }

    /// The external chat on screen; none once a space is open or its plugin took it away.
    pub(crate) fn external_open(&mut self) -> Option<String> {
        if self.selected.is_some() || self.ext.open.as_ref().is_some_and(|id| self.plugins.chat_info(id).is_none()) { self.ext.open = None; }
        self.ext.open.clone()
    }

    /// The external chats in the space list: a section of their own, each row with where it comes from. Nothing without any.
    pub(crate) fn external_rows(&mut self, ui: &mut egui::Ui, t: &Th) {
        if self.tab != Tab::Messaging || self.team_sel.is_some() { return; }
        let q = self.search.to_lowercase();
        let rows: Vec<_> = self.plugins.chat_rows().into_iter().filter(|r| {
            let tab = match self.list_tab { ListTab::All => true, ListTab::Direct => r.direct, ListTab::Spaces => !r.direct, ListTab::Public => false };
            let f = match self.filter { Filter::None => true, Filter::Unread | Filter::Notifications => r.unread, _ => false };
            tab && f && (q.is_empty() || r.title.to_lowercase().contains(&q))
        }).collect();
        if rows.is_empty() || !self.section(ui, t, "external", "External chats", false) { return; }
        ui.add_space(3.0);
        for r in rows {
            let pitch = crate::ui::theme::density::ListRow::current(self.compact_view()).pitch;
            let place = Rect::from_min_size(ui.cursor().min, Vec2::new(ui.available_width(), pitch));
            if !ui.is_rect_visible(place) { ui.allocate_exact_size(place.size(), Sense::hover()); continue; }
            self.row_salt = r.id.clone();
            let open = self.ext.open.as_ref() == Some(&r.id);
            let resp = self.row(ui, t, &r.title, &r.label, t.text2, open, r.unread, !r.direct, None, None, None);
            self.row_salt.clear();
            if resp.clicked() { self.open_external(r.id); }
        }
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

        let mut draft = self.plugins.chat_draft(id);
        let rows = draft.matches('\n').count().saturating_add(1).min(ROWS_MAX);
        let box_h = LINE_H + rows as f32 * ROW_H + 20.0;
        let strip = Rect::from_min_max(pos2(full.left(), full.bottom() - box_h), full.max);
        // Messages.
        let body = Rect::from_min_max(pos2(full.left(), head.bottom()), pos2(full.right(), strip.top()));
        let mut b = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(egui::Layout::top_down(egui::Align::Min)));
        if info.loaded {
            let msgs = self.plugins.chat_messages(id);
            if let Some(last) = msgs.last().filter(|_| self.window_active() && self.settings["read_receipts"] != false) {
                if self.ext.read.0 != id || self.ext.read.1 != last.id {
                    self.ext.read = (id.to_string(), last.id.clone());
                    self.plugins.chat_read(id, &last.id);
                }
            }
            self.message_list(&mut b, t, id, &msgs);
        } else { self.list_loading_view(&mut b, id, super::messages::ListLoad::Loading); }

        // Message box.
        ui.painter().rect_filled(strip, 0.0, t.composer);
        let (line, error) = if info.sending { (crate::trq!("Sending…").into_owned(), false) } else { info.status.clone() };
        let col = if error { t.c(C::Danger) } else { t.text2 };
        super::chrome::fit_text(ui.painter(), strip.left() + 21.0, strip.top() + LINE_H / 2.0 + 2.0, &line, F::Secondary.font(), col, strip.width() - 42.0);
        let send = Rect::from_center_size(pos2(strip.right() - 32.0, strip.bottom() - 10.0 - ROW_H / 2.0), Vec2::splat(28.0));
        let field = Rect::from_min_max(pos2(strip.left() + 21.0, strip.top() + LINE_H + 8.0), pos2(send.left() - 12.0, strip.bottom() - 10.0));
        let fid = egui::Id::new(("external-edit", id));
        let enter = ui.memory(|m| m.has_focus(fid)) && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, Key::Enter)); // Shift+Enter: a new line
        let hint = crate::trq!("Write a message to %1 (%2)", &info.title, &info.label);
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
        if can && (go || enter) {
            if self.plugins.chat_send(id, draft.trim()) { draft.clear(); ui.memory_mut(|m| m.request_focus(fid)); }
            else { let now = ui.input(|i| i.time); self.toast(tr("The message could not be sent."), now); }
        }
        if !draft.is_empty() { self.plugins.chat_set_draft(id, draft); }
    }
}
