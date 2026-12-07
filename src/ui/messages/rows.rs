//! One row of the list: seen-by, notices, grouping, day lines, measuring and drawing a message.
use super::*;
use crate::ui::widgets::tr;
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

/// A measured message body, reused while nothing it depends on changed (see `App::measure_cached`).
/// `_atlas`: the font atlas its text points into, pinned so that a later atlas does not get the same address (`widgets::font_atlas`).
struct RowEntry { used: u64, content: Rc<Content>, _atlas: std::sync::Weak<egui::mutex::Mutex<egui::epaint::TextureAtlas>> }
thread_local! {
    /// Measured rows by content key (UI thread only). Entries unused for a while are dropped once the map grows.
    static ROWS: RefCell<std::collections::HashMap<u64, RowEntry>> = RefCell::new(std::collections::HashMap::new());
}
/// Entries kept at most before unused ones are swept, and how many passes "unused" means.
/// A measured row holds its laid-out text (galleys), tens of KB for a long message; the 4096 rows kept after browsing through
/// many spaces were most of the heap. Rows of chats no longer shown (and of other window widths) go after 60 passes.
const ROW_CACHE_SWEEP: usize = 256;
const ROW_CACHE_IDLE_PASSES: u64 = 60;
/// Measured rows cached (the `WEBOX_PROBE=1` report).
pub(crate) fn row_cache_len() -> usize { ROWS.with(|r| r.borrow().len()) }

thread_local! {
    /// Height of a message header line by (sender name, pixels per point): the height of the name's galley.
    static HDR_H: RefCell<std::collections::HashMap<(String, u32), f32>> = RefCell::new(std::collections::HashMap::new());
}
/// The height of a header line with this sender name (the name's galley height; laid out once per name and scale).
fn header_height(ui: &egui::Ui, who: &str) -> f32 {
    let k = (who.to_string(), ui.ctx().pixels_per_point().to_bits());
    if let Some(h) = HDR_H.with(|m| m.borrow().get(&k).copied()) { return h; }
    let h = ui.painter().layout_no_wrap(who.to_string(), FontId::proportional(SECOND), Color32::WHITE).size().y;
    HDR_H.with(|m| { let mut m = m.borrow_mut(); if m.len() > 2048 { m.clear(); } m.insert(k, h); });
    h
}

thread_local! {
    /// `html::reply_ref` by the message HTML itself (a pure function of it): `quote_thumb` runs for every row each frame, and
    /// tokenizing the whole HTML of each quoting reply there grew with the list. Keyed by the text, not a hash: a crafted
    /// message must not be able to collide with another and show its quote or jump target.
    static REPLY_REFS: RefCell<std::collections::HashMap<String, Option<QuoteRef>>> = RefCell::new(std::collections::HashMap::new());
}
fn reply_ref_cached(html: &str) -> Option<QuoteRef> {
    if let Some(q) = REPLY_REFS.with(|m| m.borrow().get(html).cloned()) { return q; }
    let q = html::reply_ref(html);
    REPLY_REFS.with(|m| { let mut m = m.borrow_mut(); if m.len() > 1024 { m.clear(); } m.insert(html.to_string(), q.clone()); });
    q
}

impl App {
    /// "Seen by": who has seen the conversation's newest message (whoever wrote it). The banner is always the list's last row,
    /// at the very end of the conversation. The readers come from `seen_keys`; the offline sample has no marks and shows the chat
    /// partner when my message is the newest one.
    pub(super) fn seen_by(&self, id: &str, msgs: &[Message]) -> Option<Vec<Person>> {
        // The read-receipt avatars are off when the account has `ucf-disable-shrunken-heads`.
        if self.feature("ucf-disable-shrunken-heads").and_then(|v| v.as_bool()) == Some(true) { return None; }
        let marks = self.read_marks(id);
        if self.client.is_none() && marks.is_empty() {
            if let Some(mine) = msgs.iter().rposition(|m| m.mine).filter(|&i| !msgs[i + 1..].iter().any(|m| !m.mine && !m.email.is_empty())) {
                if mine + 1 != msgs.len() || !msgs[mine].parent.is_empty() { return None; }
                let space = self.spaces.iter().find(|s| s.id == id)?;
                if !space.direct { return None; }
                return self.direct_person(space).map(|p| vec![p]);
            }
        }
        let readers: Vec<Person> = seen_keys(msgs, marks).into_iter().map(|(email, pid, name)| {
            let known = self.people.iter().find(|p| (!email.is_empty() && p.email.eq_ignore_ascii_case(&email)) || (!pid.is_empty() && p.id == pid));
            known.cloned().unwrap_or_else(|| Person { id: pid.clone(), name: if !name.is_empty() { name.clone() } else if email.is_empty() { pid.clone() } else { email.clone() }, email: email.clone(), status: String::new() })
        }).collect();
        (!readers.is_empty()).then_some(readers)
    }

    /// A system line (call log, joins / leaves, renames, ...): centred secondary text, no avatar, no box, the time at
    /// the end ("Jonas Weber was unavailable. 16:11"); height = text + the info-row padding.
    pub(super) fn notice_row(&self, ui: &mut egui::Ui, c: &Mc, m: &Message) {
        let w = ui.available_width();
        // The info row's time is stamped like a message header: "HH:MM" today / yesterday, else
        // "15.12.2025, 15:08" ("You deleted your message. 15.12.2025, 15:08").
        let (today, yesterday) = day_ref(self.client.is_some());
        let when = header_time(&m.date, &m.time, &today, &yesterday);
        let mut job = egui::text::LayoutJob::simple(format!("{} {when}", m.notice).trim().to_string(), FontId::proportional(SECOND), c.day, (w - 20.0).max(40.0));
        job.halign = egui::Align::Center;
        let g = ui.fonts(|f| f.layout_job(job));
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, g.size().y + day_pad()), Sense::hover());
        record_row(ui.ctx(), &m.id, r);
        self.info_row_select(ui, m, r);
        // With halign Center the galley is centred on its origin x.
        ui.painter().galley(pos2(r.center().x - g.rect.center().x, r.top() + day_pad() / 2.0), g, c.day);
    }

    /// A run of `n` kept deleted messages a plugin folds (`Message::collapsed`), starting with `first`: "1 deleted message" /
    /// "N deleted messages" like a collapsed join/leave row (link colour, arrow); a click unfolds or folds them again.
    /// Whether they are unfolded.
    pub(super) fn fold_row(&mut self, ui: &mut egui::Ui, c: &Mc, space: &str, first: &str, n: usize) -> bool {
        let w = ui.available_width();
        let label = if n == 1 { tr("1 deleted message").to_string() } else { crate::trq!("%1 deleted messages", n) };
        let g = ui.painter().layout(label, FontId::proportional(SECOND), c.accent, (w - 60.0).max(40.0));
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, g.size().y + day_pad()), Sense::click());
        let key = fold_key(space, first);
        let mut open = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        if resp.clicked() { open = !open; ui.ctx().data_mut(|d| d.insert_temp(key, open)); }
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        let tw = g.size().x + 12.0 + 12.0;
        let x0 = r.center().x - tw / 2.0;
        let ty = r.top() + day_pad() / 2.0;
        let gh = g.size().y;
        ui.painter().galley(pos2(x0, ty), g, c.accent);
        self.icons.paint(ui, if open { "arrow-up_12" } else { "arrow-down_12" }, Rect::from_center_size(pos2(x0 + tw - 6.0, ty + gh / 2.0), Vec2::splat(12.0)), c.accent);
        open
    }

    /// A collapsed join/leave row: the info row in the link colour (`text-hyperlink`) with arrow-down_12 / arrow-up_12 12 pt from
    /// the right of the text; a click opens a popover (428 wide) listing the people; leaving the row closes it.
    pub(super) fn group_row(&mut self, ui: &mut egui::Ui, c: &Mc, m: &Message) {
        let w = ui.available_width();
        let (today, yesterday) = day_ref(self.client.is_some());
        let when = header_time(&m.date, &m.time, &today, &yesterday);
        let g = ui.painter().layout(format!("{} {when}", m.notice).trim().to_string(), FontId::proportional(SECOND), c.accent, (w - 60.0).max(40.0));
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, g.size().y + day_pad()), Sense::click());
        record_row(ui.ctx(), &m.id, r);
        self.info_row_select(ui, m, r);
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        let open = self.group_popover(ui, c, m, &resp, pos2(r.center().x - 214.0, r.bottom()));
        let tw = g.size().x + 12.0 + 12.0; // text + 12 pt gap + 12 pt arrow
        let x0 = r.center().x - tw / 2.0;
        let ty = r.top() + day_pad() / 2.0;
        let gh = g.size().y;
        ui.painter().galley(pos2(x0, ty), g, c.accent);
        self.icons.paint(ui, if open { "arrow-up_12" } else { "arrow-down_12" }, Rect::from_center_size(pos2(x0 + tw - 6.0, ty + gh / 2.0), Vec2::splat(12.0)), c.accent);
    }

    /// The popover of a collapsed join/leave row (`resp`: the row) listing its people, its top left at `at`: a click on the row
    /// opens or closes it, leaving the row closes it. Whether it is open.
    pub(super) fn group_popover(&self, ui: &egui::Ui, c: &Mc, m: &Message, resp: &egui::Response, at: egui::Pos2) -> bool {
        let key = Id::new(("group-row-open", &m.id));
        let mut open = ui.ctx().data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
        if resp.clicked() { open = !open; }
        if !resp.hovered() { open = false; } // leaving the row closes the popover
        ui.ctx().data_mut(|d| d.insert_temp(key, open));
        if open {
            crate::ui::scroll_route::scroll_passthrough(ui.ctx(), egui::LayerId::new(egui::Order::Foreground, key.with("pop")));
            egui::Area::new(key.with("pop")).order(egui::Order::Foreground).fixed_pos(at)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(428.0);
                        for p in &m.group {
                            let name = if p.name.is_empty() { p.email.clone() } else { p.name.clone() };
                            ui.label(egui::RichText::new(name).font(FontId::proportional(SECOND)).color(c.body));
                        }
                    });
                });
        }
        open
    }

    /// An info row (notice, join/leave) as a row of the selection: it can be pressed / dragged over like a message and is copied
    /// with its text only (no name, not grouped).
    pub(super) fn info_row_select(&self, ui: &egui::Ui, m: &Message, r: Rect) {
        if super::super::widgets::hover_ok(ui, r) { record_pointer_row(ui.ctx(), &m.id, ui.input(|i| i.pointer.primary_pressed())); }
        let esc = m.notice.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        record_copy(ui.ctx(), CopyRow { id: m.id.clone(), stamp: copy_stamp(&m.date, &m.time), body: esc.into(), ..Default::default() });
    }

    /// Day separator: secondary label centred, 1 px lines of the same colour from x=75 to the label and from the label to the
    /// right edge minus 75; the label has 10 pt side padding.
    pub(super) fn day_line(&self, ui: &mut egui::Ui, _t: &Th, label: &str, col: Color32) {
        let w = ui.available_width();
        let g = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(SECOND), col);
        let (r, _) = ui.allocate_exact_size(Vec2::new(w, g.size().y + day_pad()), Sense::hover());
        let (cx, cy) = (r.center().x, r.center().y);
        let (l, rr) = (cx - g.size().x / 2.0 - 10.0, cx + g.size().x / 2.0 + 10.0);
        ui.painter().galley(pos2(cx - g.size().x / 2.0, cy - g.size().y / 2.0), g, col);
        ui.painter().hline(r.left() + 75.0..=l, cy.round() + 0.5, Stroke::new(1.0_f32, col));
        ui.painter().hline(rr..=r.right() - 75.0, cy.round() + 0.5, Stroke::new(1.0_f32, col));
    }

    /// Measures the body of a message: text (links / mentions), file chips and image heights.
    /// `thumb`: the picture a reply quotes (`quote_thumb`), drawn small in the quote instead of its summary line.
    pub(super) fn measure(&mut self, ui: &egui::Ui, c: &Mc, m: &Message, shown: &str, wrap: f32, thumb: Option<&Attachment>) -> Content {
        let mut files = Vec::new();
        let mut text = Vec::new();
        let same = shown == m.text; // a plugin that rewrote the text also disables the rich text
        let shown = normalize_breaks(shown);
        for line in shown.split('\n') {
            match line.trim_start().strip_prefix('📎') { Some(n) => files.push(n.trim().to_string()), None => text.push(line) }
        }
        let body = text.join("\n");
        let body = body.trim_matches('\n');
        let sys = emoji_text::ensure_font(ui.ctx());
        // The message's rich text (object.content) is drawn; fall back to the plain text when there is none / it fails.
        let line = self.reply_lines();
        let rich = if same && !m.html.trim().is_empty() { html::html_job_opts(&m.html, c, &self.me.id, wrap, sys, thumb.is_some(), line) } else { None };
        // WEBOX_DUMP_MSG=<text>: the raw HTML of each message containing <text>, once, on stderr (rendering bug reports).
        static DUMP: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        if let Some(q) = DUMP.get_or_init(|| std::env::var("WEBOX_DUMP_MSG").ok()) {
            static SEEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
            if m.html.contains(q.as_str()) && !SEEN.lock().unwrap().contains(&m.id) { SEEN.lock().unwrap().push(m.id.clone()); eprintln!("DUMP {} {:?}", m.id, m.html); }
        }
        let mut thumb_at = None;
        let mut reply_line = false;
        let (galley, links, emojis, quotes, jump) = if let Some(p) = rich {
            thumb_at = p.thumb_at;
            let skipped = p.reply_skipped.then(|| reply_ref_cached(&m.html)).flatten();
            reply_line = skipped.is_some();
            let p = html::Parsed { reply_quote: p.reply_quote.or(skipped), ..p };
            // Quoted rows (wrapped ones too) are shifted right by their nesting depth after layout, so lay out that much narrower.
            let mut job = p.job;
            text::mark_spans(&mut job, &m.current, c);
            if self.cozy_messages() { cozy_lines(&mut job); }
            job.wrap.max_width -= text::quote_depth_max(&p.quotes) as f32 * text::QUOTE_INDENT;
            let g = text::indent_quotes(ui.fonts(|f| f.layout_job(job)), &p.quotes);
            (Some(g), p.links, p.runs, p.quotes, p.reply_quote)
        } else if body.trim().is_empty() { (None, Vec::new(), Vec::new(), Vec::new(), None) } else {
            let (mut job, links, emojis) = body_job(body, c, &self.me.name, wrap, sys);
            text::mark_spans(&mut job, &m.current, c);
            if self.cozy_messages() { cozy_lines(&mut job); }
            (Some(ui.fonts(|f| f.layout_job(job))), links, emojis, Vec::new(), None)
        };
        let mut h = 0.0;
        // Earlier texts (`message.edited`) above everything else of the body: a plain one struck through in the secondary grey,
        // a plugin's diff with its added / removed parts in green / red.
        let font = FontId::proportional(SECOND * super::super::widgets::msg_scale());
        let history: Vec<Arc<Galley>> = m.history.iter().map(|old| ui.fonts(|f| f.layout_job(text::spans_job(old, font.clone(), c.head, c.added, c.danger, wrap)))).collect();
        for g in &history { h += g.size().y + HISTORY_GAP; }
        let kept_deleted = m.deleted != 0 && m.deleted != crate::extras::plugins::kept::STYLE_PLAIN;
        let tag = if kept_deleted { Some((tr("(deleted)"), c.danger)) } else if m.deleted == 0 && (!m.history.is_empty() || m.edit_tag) { Some((tr("(edited)"), c.head)) } else { None };
        let tag = tag.map(|(s, col)| ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(SECOND), col));
        if let Some(g) = &tag { h += g.size().y; }
        let mut first = true;
        let (files, file_atts, videos) = split_files(m, files);
        h += self.attachments_height(ui, c, m, &videos, files.len(), wrap, &mut first);
        let attach = !m.images.is_empty() || !videos.is_empty() || !files.is_empty() || !m.previews.is_empty();
        if attach { h += ATTACH_BOTTOM; } // bottom padding of the attachments column
        if let Some(g) = &galley { if attach { h += CAPTION_GAP; } h += g.size().y; }
        if !m.reactions.is_empty() { let (gap, rh) = self.reactions_metrics(); h += gap + rh; } // spacer + reactions row
        let thumb = thumb.zip(thumb_at).map(|(a, i)| (a.clone(), i));
        Content { text: galley, links, emojis, quotes, jump, thumb, files, file_atts, videos, history, tag, h, reply_line, copy_body: body_html(m).into() }
    }

    /// The picture a reply quotes, when its quote names a shared file ("Shared a file: <name>") and the quoted message (found like
    /// "Go to message" does) is loaded in this space with a picture of that name.
    pub(super) fn quote_thumb(&self, space: &str, m: &Message) -> Option<Attachment> {
        if !m.html.contains("<blockquote") || !m.html.contains("Shared ") { return None; }
        let q = reply_ref_cached(&m.html)?;
        let name = q.shared.as_ref()?.name()?.to_string();
        let msgs = self.messages.get(space)?;
        let tg = jump_target(msgs, &m.id, &q)?;
        msgs.iter().find(|x| x.id == tg)?.images.iter().find(|a| a.name.trim() == name).cloned()
    }

    /// `measure`, reused across frames: the key covers everything `measure` reads (message id, text, rich text, the plugin's
    /// rewrite, wrap width, theme, message font scale, pixels per point, emoji font, my id / name for mentions, image sizes as
    /// decoded, link-card texts, whether there are reactions), so a reused row is exactly what a fresh `measure` returns.
    /// Without it, re-parsing every message's HTML and laying out every row each frame would grow with the list's length.
    pub(super) fn measure_cached(&mut self, ui: &egui::Ui, c: &Mc, m: &Message, shown: &str, wrap: f32, thumb: Option<&Attachment>) -> Rc<Content> {
        let ctx = ui.ctx().clone();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        // A message stamped on arrival (`Message.rev`, a hash of its content) and shown as it is (no plugin rewrite): its
        // revision stands for the text, rich text, link cards and reactions, so they needn't be hashed again every frame.
        if m.rev != 0 && std::ptr::eq(shown, m.text.as_str()) {
            (1u8, &m.id, m.rev).hash(&mut h);
        } else {
            (0u8, &m.id, shown, &m.text, &m.html, m.deleted, &m.history, &m.current, m.edit_tag).hash(&mut h);
            for p in &m.previews { (&p.title, &p.description, &p.site).hash(&mut h); }
            m.reactions.is_empty().hash(&mut h);
        }
        thumb.map(|a| &a.key).hash(&mut h);
        (wrap.to_bits(), c.body, c.white, c.accent, c.head, c.danger, crate::ui::theme::density::get(), self.cozy_messages(), self.reply_lines(), self.reaction_pills()).hash(&mut h); // density: the attachment gap; cozy: the line height
        (&self.me.id, &self.me.name, emoji_text::ensure_font(&ctx), super::super::widgets::msg_scale().to_bits(), ctx.pixels_per_point().to_bits()).hash(&mut h);
        // after egui rebuilt its font atlas the kept galleys point at the old glyph places: lay the text out again
        let atlas = super::super::widgets::font_atlas(&ctx);
        (std::sync::Arc::as_ptr(&atlas) as *const ()).hash(&mut h);
        for a in &m.images { (&a.key, a.width, a.height, self.photos.image_size(&ctx, &a.key)).hash(&mut h); }
        // a video card's height follows its poster once the first frame is decoded
        for a in m.files.iter().chain(&m.images).filter(|a| is_video(a)) { self.video_known_size(&ctx, a).hash(&mut h); }
        let key = h.finish();
        let pass = ctx.cumulative_pass_nr();
        let hit = ROWS.with(|r| r.borrow_mut().get_mut(&key).map(|e| { e.used = pass; e.content.clone() }));
        if let Some(c) = hit { return c; }
        let content = Rc::new(self.measure(ui, c, m, shown, wrap, thumb));
        ROWS.with(|r| {
            let mut r = r.borrow_mut();
            if r.len() >= ROW_CACHE_SWEEP { r.retain(|_, e| pass.saturating_sub(e.used) < ROW_CACHE_IDLE_PASSES); }
            r.insert(key, RowEntry { used: pass, content: content.clone(), _atlas: std::sync::Arc::downgrade(&atlas) });
        });
        content
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn message_row(&mut self, ui: &mut egui::Ui, t: &Th, c: &Mc, id: &str, m: &Message, head: bool, in_thread: bool, indent: f32, force: bool) {
        // Unique per row and frame-stable (the n-th row of the list): ids built from the message id alone clash when the same
        // message / reaction / file shows up twice, which egui reports as "First use of widget ID".
        let seq = next_seq(ui.ctx());
        // An external chat's (ui/external.rs): only the actions its plugin does, and no other plugin sees its text.
        let external = cloud::is_external(id);
        // A plugin may rewrite what is shown; without one the message's own text is used as is (no copy per row and frame).
        let rewritten = (!external && self.plugins.rewrites_messages()).then(|| self.plugins.on_message(&m.author, &m.text));
        let shown: &str = rewritten.as_deref().unwrap_or(m.text.as_str());
        let width = ui.available_width();
        let cozy = self.cozy_messages();
        // Cozy: `box_left + RADIUS` is the text's x, the box (the hover fill) runs from the row's left.
        let box_left = if cozy { indent + COZY_TEXT_X - RADIUS } else { indent + BOX_LEFT };
        let box_w = if cozy { (width - SB_W - COZY_RIGHT - box_left - RADIUS).max(120.0) + 2.0 * RADIUS } else { (width - RIGHT_MARGIN - box_left + GRID_X).max(120.0) };
        let wrap = box_w - 2.0 * RADIUS;
        let thumb = self.quote_thumb(id, m);
        let ct = self.measure_cached(ui, c, m, shown, wrap, thumb.as_ref());
        let who = author_line(m, cozy, &self.me.name);
        // The header line's height is that of the name's galley; the galleys themselves are laid out only for rows on screen.
        let hdr_h = if !head { 0.0 } else if cozy { COZY_LINE } else { header_height(ui, &who) };
        let (top_pad, bottom_pad, gap) = if cozy { (COZY_PAD + if head { COZY_GROUP_GAP } else { 0.0 }, COZY_PAD, if head { COZY_GROUP_GAP } else { 0.0 }) } else { (top_pad(), bottom_pad(), 0.0) };
        // `replies: line`: the quote as one line above the header.
        let reply_h = if head && cozy && ct.reply_line { COZY_LINE } else { 0.0 };
        let content_h = ct.h + reply_h + if head { hdr_h + if cozy { 0.0 } else { header_to_body() } } else { 0.0 };
        let row_h = top_pad + content_h + bottom_pad;
        let row_h = if cozy && head { row_h.max(gap + reply_h + COZY_HEAD_MIN) } else { row_h };
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
        { let top0 = ui.ctx().data(|d| d.get_temp::<f32>(Id::new("msg-top0"))).unwrap_or(0.0); ui.ctx().data_mut(|d| { d.get_temp_mut_or_insert_with(Id::new("msg-rowpos"), std::collections::HashMap::<String, f32>::new).insert(m.id.clone(), row.top() - top0); }); }
        record_row(ui.ctx(), &m.id, row);
        let origin = row.min;
        let boxr = if cozy { Rect::from_min_max(pos2(origin.x + indent, row.top() + gap), pos2(origin.x + width - SB_W, row.bottom())) }
            else { Rect::from_min_max(origin + Vec2::new(box_left, 0.0), pos2(origin.x + box_left + box_w, row.bottom())).shrink2(Vec2::new(0.0, 0.5)) };
        let box_radius = if cozy { egui::CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 } } else { egui::CornerRadius::same(RADIUS as u8) };
        // Hover: the row, its toolbar, or an open menu of it.
        let bar_key = Id::new(("msg-bar", id, &m.id));
        let (k_more, k_ctx) = (format!("msg-more-{}", m.id), ctx_menu::ctx_key(&m.id));
        let menu_open = [&k_more, &k_ctx, &ctx_menu::remind_key(&k_more), &ctx_menu::remind_key(&k_ctx), &ctx_menu::react_key(&k_more), &ctx_menu::react_key(&k_ctx)].iter().any(|k| menu::menu_is_open(ui.ctx(), k)) || react_picker_for(ui.ctx(), &m.id);
        let prev_bar: Option<Rect> = ui.ctx().data(|d| d.get_temp(bar_key));
        // Layer-aware: nothing on top of the row (image viewer, dialog, menu, ...) may be hovering it; the row's own toolbar (its own
        // layer, above the row) keeps it hovered.
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let bar_layer = toolbar_layer(id, &m.id, seq);
        let inside = super::super::widgets::hover_ok(ui, row);
        let on_bar = pointer.is_some_and(|p| prev_bar.is_some_and(|b| b.contains(p)) && ui.ctx().layer_id_at(p) == Some(bar_layer));
        let overlay = ui.ctx().data(|d| d.get_temp::<String>(Id::new("lightbox"))).is_some(); // the screenshot-only forced hover obeys overlays too
        let hovered = (force && !overlay) || inside || on_bar || menu_open;
        if !hovered { ui.ctx().data_mut(|d| d.remove::<Rect>(bar_key)); }
        // Multi-selection (multisel.rs): the row under the pointer / pressed, and the row as "copy selected messages" reads it.
        if inside { record_pointer_row(ui.ctx(), &m.id, ui.input(|i| i.pointer.primary_pressed())); }
        record_copy(ui.ctx(), CopyRow { id: m.id.clone(), name: if head { who.clone() } else { String::new() }, stamp: copy_stamp(&m.date, &m.time), grouped: !head, body: ct.copy_body.clone() });
        let picked = msel(ui.ctx(), id).highlighted(&m.id);

        let vis = ui.is_rect_visible(row.expand(40.0));
        let mut text_at: Option<(Rect, usize)> = None; // the text's rect and length, for the double click on the row
        if vis {
            let (today_s, yest_s) = day_ref(self.client.is_some());
            let hdr = head.then(|| {
                // Cozy: the name 16 semibold in the primary text, the time and "Edited" 12 semibold.
                let semi = |pt: f32| FontId::new(pt, egui::FontFamily::Name("semibold".into()));
                let (name_font, meta_font) = if cozy { (semi(16.0), semi(12.0)) } else { (FontId::proportional(SECOND), FontId::proportional(SECOND)) };
                let mk = |s: &str, f: &FontId| ui.painter().layout_no_wrap(s.to_string(), f.clone(), c.head);
                (mk(&who, &name_font), mk(&header_time(&m.date, &m.time, &today_s, &yest_s), &meta_font), m.edited.then(|| mk(tr("Edited"), &meta_font)))
            });
            let p = ui.painter().clone();
            if in_thread && indent > 0.0 {
                p.rect_filled(Rect::from_min_max(pos2(origin.x + GRID_X + REPLY_LEFT, row.top() + 4.0), pos2(origin.x + GRID_X + REPLY_LEFT + REPLY_BAR, row.bottom())), 0.0, c.bar);
            }
            // Multi-selection (checked) wins over hovered.
            let hover_bg = if cozy { t.hover } else { c.hover_bg };
            if picked { p.rect_filled(boxr, box_radius, c.checked); } else if hovered { p.rect_filled(boxr, box_radius, hover_bg); }
            // A deleted message kept by a plugin in the overlay style: a red wash over the whole box.
            if m.deleted == crate::extras::plugins::kept::STYLE_OVERLAY { p.rect_filled(boxr, box_radius, wa(c.danger, 0.15)); }
            // "Go to message": the target flashes for a moment
            if let Some((fid, t0)) = ui.ctx().data(|d| d.get_temp::<(String, f64)>(Id::new("msg-flash"))) {
                if fid == m.id { let k = ((ui.input(|i| i.time) - t0) / 1.8) as f32; if k < 1.0 { p.rect_filled(boxr, box_radius, wa(c.accent, 0.28 * (1.0 - k))); ui.ctx().request_repaint(); } }
            }
            // Avatar: own messages carry the blue chat bubble in a ring, others the profile picture.
            if head {
                let (av, ar) = if cozy { (COZY_AVATAR, Rect::from_min_size(origin + Vec2::new(indent + COZY_AVATAR_X, gap + COZY_PAD + reply_h), Vec2::splat(COZY_AVATAR))) }
                    else { (AVATAR, Rect::from_min_size(origin + Vec2::new(indent + GRID_X + AVATAR_LEFT, avatar_top()), Vec2::splat(AVATAR))) };
                if m.mine && cozy {
                    // Cozy rows show my own picture too.
                    let ph = self.photo_for(ui.ctx(), &self.me.id.clone(), &self.me.email.clone());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ar));
                    avatar_photo(&mut child, &mut self.icons, t, &self.me.name.clone(), av, false, None, None, ph);
                } else if m.mine {
                    let rc = pos2(ar.center().x.round(), ar.center().y.round()); // pixel-aligned so the 1 pt ring stays crisp
                    p.circle_stroke(rc, AVATAR / 2.0 - 0.5, Stroke::new(1.0_f32, c.ring));
                    // "chat-filled" is the speech bubble (an icon-font glyph, drawable since the icon loader gives such glyphs their em box),
                    // drawn at 19.8 pt so the bubble itself is ~16 pt.
                    self.icons.paint(ui, "chat-filled", Rect::from_center_size(ar.center() + Vec2::new(0.0, 0.3), Vec2::splat(19.8)), c.bubble);
                } else {
                    // Chat-app themes (presence "dots": WebCord, Discord) show presence in lists and profiles, not on message avatars.
                    // ponytail: keyed on the dots style; a separate theme value when a theme wants dots in lists and in the chat.
                    let st = if external || crate::ui::look::get().presence_dots { None } else { self.people.iter().find(|q| q.email == m.email).map(|q| q.status.clone()) };
                    let (pid, pem) = self.people.iter().find(|q| !external && (q.email == m.email || q.name == m.author)).map(|q| (q.id.clone(), q.email.clone())).unwrap_or((String::new(), m.email.clone()));
                    let ph = self.photo_for(ui.ctx(), &pid, &pem);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(ar));
                    avatar_photo(&mut child, &mut self.icons, t, &m.author, av, false, None, st.as_deref(), ph);
                }
            }
            let tx = origin.x + box_left + RADIUS;
            let mut y = row.top() + top_pad;
            if let (true, Some(q)) = (reply_h > 0.0, ct.jump.clone()) {
                let r = Rect::from_min_size(pos2(tx, y), Vec2::new((origin.x + width - SB_W - COZY_RIGHT - tx).max(0.0), reply_h));
                self.reply_line(ui, t, c, id, m, &q, r, origin.x + indent + COZY_AVATAR_X + COZY_AVATAR / 2.0, y + reply_h + COZY_PAD, seq);
                y += reply_h;
            }
            if let Some((name, time, edited)) = hdr {
                let mut x = tx;
                // Cozy: each part centred on the 22 pt line, 4 apart, the name in the primary text.
                let (hgap, name_col) = if cozy { (4.0, t.text1) } else { (HEADER_GAP, c.head) };
                let at = |g: &Galley| if cozy { y + (hdr_h - g.size().y) / 2.0 } else { y };
                p.galley(pos2(x, at(&name)), name.clone(), name_col);
                x += name.size().x + hgap;
                p.galley(pos2(x, at(&time)), time.clone(), c.head);
                x += time.size().x + hgap;
                if let Some(e) = edited {
                    let hy = at(&e);
                    p.galley(pos2(x, hy), e.clone(), c.head);
                    self.edit_tag_click(ui, id, m, Rect::from_min_size(pos2(x, hy), e.size()), (seq, 0));
                    x += e.size().x + hgap;
                }
                if self.flags.contains(&(id.to_string(), m.id.clone())) { self.icons.paint(ui, "flag-active_12", Rect::from_min_size(pos2(x, y + (hdr_h - 14.0) / 2.0), Vec2::splat(14.0)), c.accent); }
                y += hdr_h + if cozy { 0.0 } else { header_to_body() };
            }
            for g in &ct.history { p.galley(pos2(tx, y), g.clone(), c.head); y += g.size().y + HISTORY_GAP; }
            let n_attach = self.draw_attachments(ui, t, c, m, &ct, pos2(tx, y), wrap, &mut y);
            if let Some(g) = &ct.text { text_at = Some((Rect::from_min_size(pos2(tx, y + if n_attach > 0 { CAPTION_GAP } else { 0.0 }), g.size()), g.job.text.chars().count())); }
            if let Some(g) = &ct.text {
                if n_attach > 0 { y += CAPTION_GAP; }
                let tr_ = Rect::from_min_size(pos2(tx, y), g.size());
                let origin = tr_.min + Vec2::new(0.0, TEXT_SHIFT);
                let ctx = ui.ctx().clone();
                // Selectable read-only text: drag selects inside one message, double click a word, triple click the paragraph, Ctrl+C
                // copies, right click offers copy / select all.
                let resp = ui.interact(tr_, Id::new(("msg-text", id, &m.id, seq)), Sense::click_and_drag());
                let k_sel = Id::new("msg-sel");
                let total = g.job.text.chars().count();
                let char_at = |pp: egui::Pos2| g.cursor_from_pos(pp - origin).ccursor.index.min(total);
                let link_here = resp.hover_pos().and_then(|pp| link_at(g, &ct.links, pp - origin));
                if resp.hovered() {
                    ctx.set_cursor_icon(if link_here.is_some() { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Text });
                    if ui.input(|i| i.pointer.primary_pressed()) { ctx.data_mut(|d| d.insert_temp(Id::new("msg-sel-consumed"), true)); }
                }
                // A web link shows where it really goes: its text may name another address (<a href="https://evil">https://bank</a>).
                if let Some(u) = link_here.as_deref().and_then(link_hint) {
                    let _ = resp.clone().on_hover_text_at_pointer(u.to_string());
                }
                let set_sel = |a: usize, b: usize| ctx.data_mut(|d| d.insert_temp(k_sel, (m.id.clone(), a, b)));
                if resp.drag_started() {
                    if let Some(pp) = ui.input(|i| i.pointer.press_origin()) { let a = char_at(pp); set_sel(a, a); }
                } else if resp.dragged() {
                    if let (Some(pp), Some((sid, a, _))) = (resp.interact_pointer_pos(), ctx.data(|d| d.get_temp::<(String, usize, usize)>(k_sel))) {
                        if sid == m.id { set_sel(a, char_at(pp)); }
                    }
                } else if resp.triple_clicked() {
                    if let Some(pp) = resp.interact_pointer_pos() { let (a, b) = paragraph_range(&g.job.text, char_at(pp)); set_sel(a, b); }
                } else if resp.double_clicked() {
                    if let Some(pp) = resp.interact_pointer_pos() { let (a, b) = word_range(&g.job.text, char_at(pp)); set_sel(a, b); }
                } else if resp.clicked() {
                    // Only web links are opened; a plain click just clears the selection.
                    if let Some(u) = resp.interact_pointer_pos().and_then(|pp| link_at(g, &ct.links, pp - origin)) {
                        if external { open_web(&u) }
                        else if u == html::JUMP { if let Some(q) = &ct.jump { ctx.data_mut(|d| d.insert_temp(Id::new("msg-jump"), (m.id.clone(), q.clone()))); } }
                        else if let Some(r) = u.strip_prefix(html::MENTION) { self.mention_open(&ctx, r); }
                        else { open_web(&u); }
                    }
                    ctx.data_mut(|d| d.remove::<(String, usize, usize)>(k_sel));
                }
                let my_sel = ctx.data(|d| d.get_temp::<(String, usize, usize)>(k_sel)).filter(|s| s.0 == m.id).map(|s| (s.1.min(s.2), s.1.max(s.2)));
                if let Some((a, b)) = my_sel.filter(|(a, b)| a != b) {
                    for r in sel_rects(g, a, b) { p.rect_filled(r.translate(origin.to_vec2()), 0.0, c.select); } // text-highlight
                }
                // A deleted message kept in the text style is drawn in the danger red (links and mentions too).
                if m.deleted == crate::extras::plugins::kept::STYLE_TEXT { p.galley_with_override_text_color(origin, g.clone(), c.danger); } else { p.galley(origin, g.clone(), c.body); }
                // Block quotes: a bar at the left of their lines (separator-primary).
                for &(qa, qb) in &ct.quotes {
                    let rows = sel_rects(g, qa, qb);
                    if let (Some(f), Some(l)) = (rows.first(), rows.last()) {
                        let x = origin.x + (text::quote_depth(&ct.quotes, qa, qb) - 1) as f32 * text::QUOTE_INDENT; // one bar per nesting level
                        p.rect_filled(Rect::from_min_max(pos2(x, origin.y + f.top()), pos2(x + 2.4, origin.y + l.bottom())), 1.2, wa(c.body, 0.6)); // light-grey quote bar
                    }
                }
                // Emoji: the colour pictures (or a box) on the placeholders the layout reserved (emoji_text.rs).
                let rects = emoji_text::placeholder_rects(g, &ct.emojis.iter().map(|r| r.char_idx).collect::<Vec<_>>());
                for (run, r) in ct.emojis.iter().zip(rects) {
                    let Some(r) = r else { continue };
                    let rect = Rect::from_center_size(origin + r.center().to_vec2() + Vec2::new(0.0, 0.5), Vec2::splat(run.size));
                    if !run.picture.as_ref().is_some_and(|name| self.icons.emoji(ui, name, rect)) {
                        p.rect_stroke(rect.shrink(2.5), 3.0, Stroke::new(1.0_f32, c.head), StrokeKind::Inside); // never somebody else's glyph
                        if let Some(k) = run.keycap { p.text(rect.center(), Align2::CENTER_CENTER, k, FontId::proportional(BODY - 4.0), c.body); }
                    }
                }
                // The quoted picture: a small thumbnail on the line the layout kept free; a click jumps to the original.
                if let Some((a, idx)) = &ct.thumb {
                    if let Some(Some(r)) = emoji_text::placeholder_rects(g, &[*idx]).first() {
                        let now = ui.input(|i| i.time);
                        let tex = self.image_frame(&ctx, &a.key, now);
                        let [sw, sh] = tex.map(|t| t.1).or_else(|| self.photos.image_size(&ctx, &a.key)).unwrap_or([a.width as usize, a.height as usize]);
                        let th = (r.height() - 8.0).max(16.0);
                        let tw = if sw > 0 && sh > 0 { (th * sw as f32 / sh as f32).clamp(th * 0.5, th * 3.0) } else { th };
                        let tr_ = Rect::from_min_size(origin + Vec2::new(r.left(), r.top() + 4.0), Vec2::new(tw, th));
                        match tex {
                            Some((tid, _)) => round_image(&p, tr_, 6.0, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tid, Color32::WHITE),
                            None => { p.rect_filled(tr_, 6.0, c.tile); }
                        }
                        let tresp = ui.interact(tr_, Id::new(("quote-thumb", &m.id, seq)), Sense::click());
                        if tresp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                        if tresp.clicked() { if let Some(q) = &ct.jump { ctx.data_mut(|d| d.insert_temp(Id::new("msg-jump"), (m.id.clone(), q.clone()))); } }
                    }
                }
                let selected = my_sel.filter(|(a, b)| a != b).map(|(a, b)| selected_text(&g.job.text, &ct.emojis, &ct.links, a, b));
                if let Some(t) = &selected {
                    // Ctrl+C (egui reports it as Event::Copy) copies the selection as plain text, emoji as characters.
                    if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) && ctx.memory(|mm| mm.focused().is_none()) { ctx.copy_text(t.clone()); }
                }
                // Right click on the text: the row's menu (ctx_menu.rs) gets the text entries, and the link ones on a web link.
                if resp.secondary_clicked() {
                    let link = resp.interact_pointer_pos().and_then(|pp| link_at(g, &ct.links, pp - origin)).filter(|l| l != html::JUMP && !l.starts_with(html::MENTION));
                    ctx_menu::note_hit(&ctx, &m.id, ctx_menu::Hit::Text { link });
                }
                y += g.size().y;
            }
            if let Some(g) = &ct.tag {
                p.galley(pos2(tx, y), g.clone(), c.head);
                if m.deleted == 0 { self.edit_tag_click(ui, id, m, Rect::from_min_size(pos2(tx, y), g.size()), (seq, 1)); }
                y += g.size().y;
            }
            if !m.reactions.is_empty() { let gap = self.reactions_metrics().0; self.reactions_row(ui, t, c, pos2(tx, y + gap), m); }
        }
        // Double click on the row outside the text (the box's empty part, the header): selects the whole text, like in an
        // editor. On the text itself a double click stays a word, a triple click the paragraph.
        if let Some((tr_, total)) = text_at {
            let dbl = ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
            if dbl && ui.input(|i| i.pointer.interact_pos()).is_some_and(|pp| row.contains(pp) && !tr_.contains(pp)) && crate::ui::widgets::hover_ok(ui, row) {
                ui.ctx().data_mut(|d| d.insert_temp(Id::new("msg-sel"), (m.id.clone(), 0usize, total)));
            }
        }
        // Right click anywhere on the row: the message menu, with the actions of the part under the pointer on top.
        self.row_context_menu(ui, t, id, m, &ct, row);
        // A closed (read-only) chat has no reply / react / edit toolbar (ui/closed.rs).
        // Nor has a deleted message a plugin keeps: it is gone on the service.
        // An external chat's: the actions its plugin does (`chats::Can`), if any.
        let acts = |s: &Self| !external || { let c = s.plugins.chat_can(id); c.react || c.reply || (m.mine && (c.edit || c.delete)) };
        if hovered && !self.space_closed(id) && m.deleted == 0 && acts(self) { self.message_toolbar(ui, t, c, id, m, boxr, head, bar_key, ui.clip_rect().top()); }
        // Cozy rows: a grouped message shows its time in the gutter while hovered (the header has it for the first one).
        if hovered && !head && vis && cozy && !m.time.is_empty() {
            let font = FontId::new(11.0, egui::FontFamily::Name("semibold".into()));
            ui.painter().text(pos2(origin.x + indent + COZY_TIME_RIGHT, row.top() + top_pad + COZY_LINE / 2.0), egui::Align2::RIGHT_CENTER, &m.time, font, c.head);
        }
    }

    /// Whether the layout asks for cozy message rows (`conversation` variant `messages: cozy`, Night Chat).
    pub(crate) fn cozy_messages(&self) -> bool { self.layout.variant(crate::ui::layout::Component::Conversation, "messages") == "cozy" }

    /// Whether reactions are pills (`conversation` variant `reactions: pills`, Night Chat).
    pub(crate) fn reaction_pills(&self) -> bool { self.layout.variant(crate::ui::layout::Component::Conversation, "reactions") == "pills" }

    /// The space above the reactions row and its height: 2 + 22 for chips, 4 + 24 for pills.
    pub(super) fn reactions_metrics(&self) -> (f32, f32) { if self.reaction_pills() { (4.0, PILL_H) } else { (2.0, REACT_H) } }

    /// Whether a reply's quote shows as one line above the message (`conversation` variant `replies: line`, with cozy rows).
    pub(crate) fn reply_lines(&self) -> bool { self.cozy_messages() && self.layout.variant(crate::ui::layout::Component::Conversation, "replies") == "line" }

    /// The reply line above a cozy message (`replies: line`) in `r` (one 22 pt line): a spine from the avatar's top curving
    /// to the text column, the quoted author's 16 pt picture and name, and what they wrote (or the summary of what they
    /// shared), cut to the line. A click goes to the quoted message.
    #[allow(clippy::too_many_arguments)]
    fn reply_line(&mut self, ui: &mut egui::Ui, t: &Th, c: &Mc, space: &str, m: &Message, q: &QuoteRef, r: Rect, spine_x: f32, avatar_top: f32, seq: u32) {
        let p = ui.painter().clone();
        let cy = r.center().y;
        let spine = Stroke::new(2.0_f32, crate::alpha(t.text2, 0.45));
        let k = 6.0;
        let pts: Vec<egui::Pos2> = std::iter::once(pos2(spine_x, avatar_top - 4.0))
            .chain((0..=8).map(|i| { let a = std::f32::consts::FRAC_PI_2 * i as f32 / 8.0; pos2(spine_x + k - k * a.cos(), cy + k - k * a.sin()) }))
            .chain(std::iter::once(pos2(r.left() - 4.0, cy))).collect();
        p.add(egui::Shape::line(pts, spine));
        let mut x = r.left();
        let (pid, pem) = quote_author_keys(&q.author, &self.me, &self.people, self.messages.get(space).map_or(&[][..], |v| v.as_slice()));
        let photo = self.photo_for(ui.ctx(), &pid, &pem);
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, cy - 8.0), Vec2::splat(16.0))));
        avatar_photo(&mut child, &mut self.icons, t, &q.author, 16.0, false, None, None, photo);
        x += 16.0 + 4.0;
        let name_font = FontId::new(14.0, egui::FontFamily::Name("semibold".into()));
        let name = super::super::chrome::fit_text(&p, x, cy, &q.author, name_font, t.text1, (r.right() - x).max(0.0));
        x = name.right() + 4.0;
        let what = match &q.shared { Some(s) if q.text.is_empty() => s.label(), _ => q.text.clone() };
        if x < r.right() { super::super::chrome::fit_text(&p, x, cy, &what, FontId::proportional(14.0), c.head, r.right() - x); }
        let resp = ui.interact(Rect::from_min_max(pos2(r.left(), r.top()), pos2(r.right(), r.bottom())), Id::new(("reply-line", &m.id, seq)), Sense::click());
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if resp.clicked() { ui.ctx().data_mut(|d| d.insert_temp(Id::new("msg-jump"), (m.id.clone(), q.clone()))); }
    }

    /// "(edited)" / the header's "Edited" of message `m` at `r`: while a plugin listens to `message.edit_tag_clicked` it
    /// is a button (e.g. the plugin's edit history dialog). `salt`: the row's sequence number and which of the two it is.
    fn edit_tag_click(&mut self, ui: &egui::Ui, space: &str, m: &Message, r: Rect, salt: (u32, u8)) {
        // Never for an external chat: its text goes to no plugin but the one that provides it.
        if m.deleted != 0 || cloud::is_external(space) || !self.plugins.subscribed("message.edit_tag_clicked") { return; }
        let resp = ui.interact(r, Id::new(("msg-edit-tag", space, &m.id, salt)), Sense::click());
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if resp.clicked() {
            let p = json!({ "space": space, "id": m.id, "text": m.text, "mine": m.mine, "published_ms": m.published_ms });
            self.plugins.emit("message.edit_tag_clicked", &p.to_string());
        }
    }
}

/// The name in a message's header: Webex writes "You" over my own messages; chat-app rows (cozy, WebCord and Discord) my own
/// display name like anyone else's (the message's author name when the account's is not known yet).
pub(super) fn author_line(m: &Message, cozy: bool, my_name: &str) -> String {
    match (m.mine, cozy) {
        (false, _) => m.author.clone(),
        (true, false) => tr("You").to_string(),
        (true, true) => [my_name, m.author.as_str()].into_iter().find(|n| !n.trim().is_empty()).map_or_else(|| tr("You").to_string(), str::to_string),
    }
}

/// Whether the fold of kept deleted messages starting with `first` is open (`App::fold_row`).
/// Cozy rows' text lines: 22 pt for the 16 pt body, the same ratio for other sizes.
fn cozy_lines(job: &mut egui::text::LayoutJob) {
    for s in &mut job.sections { s.format.line_height = Some((s.format.font_id.size * COZY_LINE / BODY).round()); }
}

/// Cozy rows (`conversation` variant `messages: cozy`, Night Chat): a 40 pt avatar 16 in, the text at 72, 22 pt lines (the
/// header line too), 2 pt above and below each message and 17 more before a new group's first one, at least 44 pt for it;
/// the hover fill runs the whole width with rounded right corners (4); a grouped message shows its time (11 pt) on hover,
/// right-aligned at 56.
pub(super) const COZY_AVATAR: f32 = 40.0;
pub(super) const COZY_AVATAR_X: f32 = 16.0;
pub(super) const COZY_TEXT_X: f32 = 72.0;
pub(super) const COZY_LINE: f32 = 22.0;
pub(super) const COZY_PAD: f32 = 2.0;
pub(super) const COZY_GROUP_GAP: f32 = 17.0;
const COZY_HEAD_MIN: f32 = 44.0;
pub(super) const COZY_RIGHT: f32 = 16.0;
const COZY_TIME_RIGHT: f32 = 56.0;

pub(super) fn fold_key(space: &str, first: &str) -> Id { Id::new(("msg-fold", space, first)) }

/// The runs of folded kept deleted messages among the top-level rows `roots`: (index of the first, length). A run is a stretch
/// of consecutive such messages of one day without replies (`has_replies`).
pub(super) fn fold_runs(roots: &[&Message], has_replies: impl Fn(&str) -> bool) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let folds = |m: &Message| m.deleted != 0 && m.collapsed && m.notice.is_empty() && !has_replies(&m.id);
    for (i, m) in roots.iter().enumerate() {
        if !folds(m) { continue; }
        match out.last_mut() {
            Some((a, n)) if *a + *n == i && roots[*a].date == m.date => *n += 1,
            _ => out.push((i, 1)),
        }
    }
    out
}

