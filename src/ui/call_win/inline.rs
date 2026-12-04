//! The call inside its conversation (a layout's `conversation` variant `call: inline`, WebCord): a stage above the messages
//! with the call's tiles and a round control bar, resizable at its bottom edge (double-click: back to the default height),
//! a "pop out" button to the call window (closing that window brings the call back here) and a full-screen button that
//! gives the stage the whole conversation. Where the stage's parts go comes from the layout (`surfaces.call_inline`, contract
//! `call_stage@1`); the tiles and the controls are drawn here, hard-coded like every call surface's (a layout chooses the
//! arrangement, not the tile renderer). Every control dispatches the same action as the call window's button (action bus:
//! `call.mute`, `call.video`, `call.share`, `call.hang_up`, `call.popout`), so it does exactly what that button does.
//! Signalling and media are untouched: this only places the call UI.
use super::*;
use crate::app::bus::Origin;
use crate::cloud::locus::controls::{Member, Roster};

/// The stage's default height: this share of the conversation below its header.
const DEFAULT_SHARE: f32 = 0.55;
/// The smallest stage, and what the messages and the composer keep at least below it.
const MIN_H: f32 = 220.0;
const MIN_REST: f32 = 180.0;
/// The drag handle along the stage's bottom edge.
const HANDLE_H: f32 = 6.0;
/// The control bar's band, and the band of the top buttons (status, pop out, full screen).
const CONTROLS_H: f32 = 72.0;
const TOP_H: f32 = 44.0;
const TILE_GAP: f32 = 8.0;
const TILE_RADIUS: f32 = 8.0;
/// Round control buttons and the microphone's split button (toggle + chevron to the device menu).
const BTN: f32 = 48.0;
const BTN_GAP: f32 = 16.0;
const MIC_W: f32 = 76.0;

/// The inline call's own state (per call; the height stays for the next one).
#[derive(Default)]
pub(crate) struct Inline {
    /// Shown in the call window instead (`call.popout`) until that window is closed.
    pub popped: bool,
    /// The stage has the whole conversation (its full-screen button).
    pub full: bool,
    /// The height the person dragged the stage to (None: the default share).
    h: Option<f32>,
    /// The tile with the green ring, when the call says who speaks (the offline samples).
    pub(crate) speaker: Option<String>,
}

impl Inline {
    /// The call ended: next time it starts inline again.
    pub(crate) fn call_gone(&mut self) { self.popped = false; self.full = false; self.speaker = None; }
}

/// The stage's height in a conversation with `room` points below its header: the dragged height, else the default share,
/// never below `MIN_H` (unless the room is smaller) and always leaving `MIN_REST` for the messages.
pub(crate) fn stage_height(dragged: Option<f32>, room: f32) -> f32 {
    let max = (room - MIN_REST).max(MIN_H.min(room)).max(0.0);
    dragged.unwrap_or(room * DEFAULT_SHARE).clamp(MIN_H.min(max), max)
}

/// The tiles' rects for `n` tiles in `area`: 16:9 tiles as large as fit, rows centred, `gap` apart.
pub(crate) fn grid_rects(n: usize, area: Rect, gap: f32) -> Vec<Rect> {
    if n == 0 || area.width() <= 0.0 || area.height() <= 0.0 { return vec![]; }
    let mut best = (1, Vec2::ZERO);
    for cols in 1..=n {
        let rows = n.div_ceil(cols);
        let w = (area.width() - gap * (cols - 1) as f32) / cols as f32;
        let h = (area.height() - gap * (rows - 1) as f32) / rows as f32;
        if w <= 0.0 || h <= 0.0 { continue; }
        let s = if w / h > 16.0 / 9.0 { Vec2::new(h * 16.0 / 9.0, h) } else { Vec2::new(w, w * 9.0 / 16.0) };
        if s.x > best.1.x { best = (cols, s); }
    }
    let (cols, s) = best;
    let rows = n.div_ceil(cols);
    let top = area.center().y - (rows as f32 * s.y + (rows - 1) as f32 * gap) / 2.0;
    (0..n).map(|i| {
        let (row, col) = (i / cols, i % cols);
        let in_row = if row + 1 == rows { n - row * cols } else { cols };
        let left = area.center().x - (in_row as f32 * s.x + (in_row - 1) as f32 * gap) / 2.0;
        Rect::from_min_size(pos2(left + col as f32 * (s.x + gap), top + row as f32 * (s.y + gap)), s)
    }).collect()
}

/// `arrangement: speaker`: the first tile large, the others in a row of small ones below it.
pub(crate) fn speaker_rects(n: usize, area: Rect, gap: f32) -> Vec<Rect> {
    if n <= 1 { return grid_rects(n, area, gap); }
    let strip_h = (area.height() * 0.26).clamp(60.0, 140.0);
    let main = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - strip_h - gap));
    let mut v = grid_rects(1, main, gap);
    let strip = Rect::from_min_max(pos2(area.left(), area.bottom() - strip_h), area.max);
    let w = strip_h * 16.0 / 9.0;
    let total = (n - 1) as f32 * w + (n - 2) as f32 * gap;
    let k = if total > strip.width() { strip.width() / total } else { 1.0 };
    let (w, h) = (w * k, strip_h * k);
    let left = strip.center().x - ((n - 1) as f32 * w + (n - 2) as f32 * gap * k) / 2.0;
    v.extend((0..n - 1).map(|i| Rect::from_min_size(pos2(left + i as f32 * (w + gap * k), strip.center().y - h / 2.0), Vec2::new(w, h))));
    v
}

/// One tile: a person (with their camera picture when it comes), or the screen someone shares.
struct Tile { key: String, name: String, email: String, me: bool, muted: bool, share: bool }

/// Who gets a tile: the share first (while the other side shares), then everyone in a group call (the roster's joined
/// people), else the other side and us.
fn tiles(roster: &Roster, peer: (&str, &str), me: (&str, &str), my_muted: bool, peer_muted: bool, share: Option<&str>) -> Vec<Tile> {
    let mut v = vec![];
    if let Some(who) = share { v.push(Tile { key: "share".into(), name: who.into(), email: String::new(), me: false, muted: false, share: true }); }
    let person = |m: &Member| Tile { key: m.id.clone(), name: if m.me { me.0.to_string() } else { m.name.clone() }, email: m.email.clone(), me: m.me, muted: if m.me { my_muted } else { m.muted }, share: false };
    if roster.group && roster.members.iter().any(|m| m.joined() && !m.me) {
        v.extend(roster.members.iter().filter(|m| m.joined()).map(person));
        // We are in the call even before the roster lists us.
        if !roster.members.iter().any(|m| m.me) { v.push(Tile { key: "me".into(), name: me.0.into(), email: me.1.into(), me: true, muted: my_muted, share: false }); }
    } else {
        v.push(Tile { key: "peer".into(), name: peer.0.into(), email: peer.1.into(), me: false, muted: peer_muted, share: false });
        v.push(Tile { key: "me".into(), name: me.0.into(), email: me.1.into(), me: true, muted: my_muted, share: false });
    }
    v
}

impl App {
    /// The active layout shows a conversation's call inside it (`conversation` variant `call: inline`).
    pub(crate) fn call_inline_layout(&self) -> bool { self.layout.chooses(crate::ui::layout::Component::Conversation, "call", "inline") }

    /// The conversation the call on screen belongs to: the 1:1 space with the other side, or the space whose meeting it is.
    pub(crate) fn call_space(&self) -> Option<&str> {
        let c = self.call.cur.as_ref()?;
        space_of_call(&self.spaces, &c.email, self.call.space.as_deref())
    }

    /// The call can show inside its conversation: the layout asks for that, the call isn't ringing here, and it has one.
    pub(crate) fn call_inline_possible(&self) -> bool {
        inline_possible(self.call_inline_layout(), self.call.cur.as_ref().map(|c| &c.state), self.call_space().is_some())
    }

    /// The conversation that shows the call inside it now (not popped out to the call window).
    pub(crate) fn inline_call_space(&self) -> Option<&str> {
        if !self.call_inline_possible() || self.call.win.inline.popped { return None; }
        self.call_space()
    }

    /// `call.state`: incoming, connecting, ringing, connected, reconnecting or ended.
    pub(crate) fn call_state_id(&self) -> Option<&'static str> {
        self.call.cur.as_ref().map(|c| state_id(&c.state, c.ended_at.is_some(), self.call.reconnecting))
    }

    /// The share button (call window, inline stage, `call.share`): the picker, or our share stops; the offline sample only
    /// flips its made-up share.
    pub(crate) fn call_share_pressed(&mut self, now: f64) {
        if self.call.sample { self.call.sharing = !self.call.sharing; } else { self.share_button(now); }
    }

    /// `call.popout`: an inline call moves to the call window (closing that window brings it back).
    pub(crate) fn call_popout(&mut self) {
        let w = &mut self.call.win.inline;
        w.popped = true; w.full = false;
    }

    /// Screenshot runs: `WEBOX_SHOT_CALL_IN=<space id>` makes the made-up call (`WEBOX_SHOT_CALL`) that conversation's call,
    /// named after it; `WEBOX_SHOT_CALL_PEOPLE=1` gives it made-up people (a group call), `WEBOX_SHOT_CALL_VIDEO=1` made-up
    /// pictures. Display only: nothing is called, sent or saved.
    pub(crate) fn shot_inline_call(&mut self) {
        let Ok(id) = std::env::var("WEBOX_SHOT_CALL_IN") else { return };
        let Some(s) = self.spaces.iter().find(|s| s.id == id).cloned() else { return };
        let email = if s.direct { self.direct_person(&s).map(|p| p.email).unwrap_or_default() } else { String::new() };
        if let Some(c) = &mut self.call.cur { c.name = s.title; c.email = email; }
        self.call.space = Some(id);
        self.call.win.inline.speaker = Some("peer".into());
        if std::env::var_os("WEBOX_SHOT_CALL_PEOPLE").is_some() {
            self.call.roster = sample_group(&self.me.name, &self.me.email);
            self.call.win.inline.speaker = Some("p2".into());
        }
        if std::env::var_os("WEBOX_SHOT_CALL_VIDEO").is_some() { self.call.video.wanted = true; super::super::call::video::show_sample(); }
    }

    /// Draws the inline call at the top of `room` (the conversation below its header) and returns the height it takes, its
    /// drag handle included (all of `room` in full screen).
    pub(crate) fn inline_call_stage(&mut self, ui: &mut egui::Ui, t: &Th, room: Rect, now: f64) -> f32 {
        let ctx = ui.ctx().clone();
        let Some(v) = self.call_view_now(&ctx, now) else { return 0.0 };
        let full = self.call.win.inline.full;
        let h = if full { room.height() } else { stage_height(self.call.win.inline.h, room.height()) };
        let stage = Rect::from_min_size(room.min, Vec2::new(room.width(), if full { h } else { h - HANDLE_H }));
        ui.painter().rect_filled(stage, 0.0, t.win);
        let connected = v.state == CallState::Connected && !v.ended;
        // The layout's arrangement of the stage (`surfaces.call_inline`): the stage's rect and variants, a participants panel.
        let cp = self.call_place(crate::ui::layout::Surface::Inline, stage, connected && self.call.win.roster.open);
        if let Some(r) = cp.roster { self.roster_panel(ui, &ctx, t, r, now); }
        let s = cp.stage;
        let (top_band, bar_band) = if cp.controls_top {
            (Rect::from_min_size(s.min, Vec2::new(s.width(), TOP_H + CONTROLS_H)), Rect::from_min_size(s.min + Vec2::new(0.0, TOP_H), Vec2::new(s.width(), CONTROLS_H)))
        } else {
            (Rect::from_min_size(s.min, Vec2::new(s.width(), TOP_H)), Rect::from_min_max(pos2(s.left(), s.bottom() - CONTROLS_H), s.max))
        };
        let tiles_area = if cp.controls_top { Rect::from_min_max(pos2(s.left(), top_band.bottom()), s.max) } else { Rect::from_min_max(pos2(s.left(), top_band.bottom()), pos2(s.right(), bar_band.top())) }
            .shrink2(Vec2::new(16.0, 4.0));
        self.inline_tiles(ui, t, &v, tiles_area, cp.grid);
        self.inline_top(ui, t, &v, Rect::from_min_size(s.min, Vec2::new(s.width(), TOP_H)), full);
        if !v.ended { self.inline_controls(ui, t, bar_band, connected, now); }
        if !full { self.inline_handle(ui, t, Rect::from_min_max(pos2(room.left(), stage.bottom()), pos2(room.right(), stage.bottom() + HANDLE_H)), room.height()); }
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
        h
    }

    fn inline_tiles(&mut self, ui: &mut egui::Ui, t: &Th, v: &CallView, area: Rect, grid: bool) {
        let ctx = ui.ctx().clone();
        let share = (v.state == CallState::Connected && !v.ended).then(|| self.call.remote_share.clone()).flatten().map(|n| if n.is_empty() { v.name.clone() } else { n });
        let (my_id, my_name, my_email) = (self.me.id.clone(), self.me.name.clone(), self.me.email.clone());
        let list = tiles(&self.call.roster, (&v.name, &v.email), (&my_name, &my_email), self.call.muted, self.call.mute.peer_muted, share.as_deref());
        let rects = if grid { grid_rects(list.len(), area, TILE_GAP) } else { speaker_rects(list.len(), area, TILE_GAP) };
        let one_peer = !self.call.roster.group || list.iter().filter(|x| !x.me && !x.share).count() == 1;
        for (tile, r) in list.iter().zip(rects) {
            ui.painter().rect_filled(r, TILE_RADIUS, t.win_b);
            ui.painter().rect_filled(r, TILE_RADIUS, t.pill);
            // The picture: a received share fitted (aspect kept), else the person's camera cropped to the tile.
            // The share zooms like the call window's (share_zoom.rs); its zoom group shows over it while the pointer is on it
            // or it is zoomed.
            let mut share_drawn = false;
            if tile.share {
                if let Some((id, s)) = self.remote_share_picture(&ctx) {
                    share_drawn = true;
                    self.share_picture(ui, r, id, s, TILE_RADIUS, true);
                    if self.share_zoom_active() && r.width() > 220.0 && r.height() > 120.0 {
                        let c = super::share_zoom::CONTROLS;
                        self.share_zoom_controls(ui, t, Rect::from_min_size(pos2(r.right() - 8.0 - c.x, r.top() + 8.0), c), true);
                    }
                }
            }
            let pic = if tile.share { None }
                else if tile.me && self.call.video.wanted && !self.call.video_ui.hidden { self.self_view_picture(&ctx).map(|(id, s)| (id, r, super::super::call::video::mirror_uv(fill_uv(s, r.size()), self.self_view_mirrored()))) }
                else if !tile.me && one_peer && v.state == CallState::Connected && !v.ended { self.remote_video_picture(&ctx).map(|(id, s)| (id, r, fill_uv(s, r.size()))) }
                else { None };
            match pic {
                Some((id, at, uv)) => { egui::Image::new(egui::load::SizedTexture::new(id, at.size())).uv(uv).corner_radius(TILE_RADIUS).paint_at(ui, at); }
                None if share_drawn => {}
                None if tile.share => { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, tr("Loading share…"), F::Body.font(), t.text2); }
                None => {
                    let d = (r.height() * 0.4).clamp(32.0, 96.0);
                    let photo = if tile.me { self.photo_for(&ctx, &my_id, &my_email) } else if tile.key == "peer" { v.photo } else { self.photo_for(&ctx, "", &tile.email) };
                    let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(r.center(), Vec2::splat(d))));
                    avatar_photo(&mut c, &mut self.icons, t, &tile.name, d, false, None, None, photo);
                }
            }
            // The name (and a muted microphone) at the bottom left; the ring around whoever speaks.
            let label = if tile.share { crate::trq!("%1 is sharing the screen", tile.name).to_string() } else { tile.name.clone() };
            let g = ui.painter().layout_no_wrap(label, F::Secondary.semibold(), Color32::WHITE);
            let mic = if tile.muted { 20.0 } else { 0.0 };
            let tag = Rect::from_min_size(pos2(r.left() + 8.0, r.bottom() - 8.0 - 24.0), Vec2::new((g.size().x + 16.0 + mic).min(r.width() - 16.0).max(0.0), 24.0));
            ui.painter().rect_filled(tag, 6.0, Color32::from_black_alpha(150));
            ui.painter().with_clip_rect(Rect::from_min_max(tag.min, pos2(tag.right() - 8.0 - mic, tag.bottom()))).galley(pos2(tag.left() + 8.0, tag.center().y - g.size().y / 2.0), g, Color32::WHITE);
            if tile.muted { self.icons.paint(ui, "microphone-muted-regular", Rect::from_center_size(pos2(tag.right() - 14.0, tag.center().y), Vec2::splat(14.0)), t.badge); }
            if self.call.win.inline.speaker.as_deref() == Some(tile.key.as_str()) && live(v) {
                ui.painter().rect_stroke(r, TILE_RADIUS, Stroke::new(2.0_f32, t.green), egui::StrokeKind::Inside);
            }
            ui.interact(r, ui.id().with(("inline-tile", &tile.key)), Sense::hover()).on_hover_text(&tile.name);
        }
    }

    /// The top band: the call's name at the left (its state until it is connected; no timer, like the voice panel), "pop out"
    /// and full screen at the right.
    fn inline_top(&mut self, ui: &mut egui::Ui, t: &Th, v: &CallView, band: Rect, full: bool) {
        let ctx = ui.ctx().clone();
        let y = band.center().y;
        let calm = v.state == CallState::Connected && !v.reconnecting && !v.ended;
        let text = if calm { v.name.clone() } else { v.status() };
        crate::ui::chrome::fit_text(ui.painter(), band.left() + 16.0, y, &text, F::Body.semibold(), if calm { t.text1 } else { t.text2 }, band.width() - 120.0);
        let fs = ghost_at(ui, &mut self.icons, t, "inline-full", pos2(band.right() - 16.0 - 16.0, y), 32.0, if full { "fullscreen-exit-regular" } else { "fullscreen-regular" }, t.text1)
            .on_hover_text(if full { tr("Exit full screen") } else { tr("Full screen") });
        if fs.clicked() { self.call.win.inline.full = !full; }
        if !v.ended && ghost_at(ui, &mut self.icons, t, "inline-popout", pos2(band.right() - 16.0 - 16.0 - 40.0, y), 32.0, "pop-out-regular", t.text1).on_hover_text(tr("Pop out")).clicked() {
            let _ = self.dispatch(Act::CallPopout, Origin::Ui, &ctx);
        }
    }

    /// The round control bar, centred: camera, share (once connected), the microphone with its device menu, hang up.
    fn inline_controls(&mut self, ui: &mut egui::Ui, t: &Th, band: Rect, connected: bool, now: f64) {
        let ctx = ui.ctx().clone();
        let n_round = if connected { 3.0 } else { 2.0 };
        let total = n_round * BTN + MIC_W + n_round * BTN_GAP;
        let y = band.center().y;
        let mut x = band.center().x - total / 2.0;
        let mut acts = vec![];
        let von = self.call.video.wanted;
        if round_at(ui, &mut self.icons, "inline-video", pos2(x + BTN / 2.0, y), BTN, if von { "camera-regular" } else { "camera-muted-regular" }, if von { t.selected } else { t.badge }, Color32::WHITE, t.focus)
            .on_hover_text(super::super::call::video::video_tip(von)).clicked() { acts.push(Act::CallVideo); }
        x += BTN + BTN_GAP;
        if connected {
            let (sharing, pending) = (self.call.sharing, self.call.share_pending);
            let tip = if sharing { tr("Stop sharing") } else if pending { tr("Starting share… (click to cancel)") } else { tr("Share content") };
            if round_at(ui, &mut self.icons, "inline-share", pos2(x + BTN / 2.0, y), BTN, "share-screen-regular", if sharing { t.green } else if pending { t.accent } else { t.selected }, Color32::WHITE, t.focus)
                .on_hover_text(tip).clicked() { acts.push(Act::CallShare); }
            x += BTN + BTN_GAP;
        }
        // The microphone: mute on the left, the chevron opens the audio devices (the call window's device menu).
        let muted = self.call.muted;
        let mic = Rect::from_min_size(pos2(x, y - BTN / 2.0), Vec2::new(MIC_W, BTN));
        let split = mic.left() + BTN;
        let (lr, rr) = (Rect::from_min_max(mic.min, pos2(split, mic.bottom())), Rect::from_min_max(pos2(split, mic.top()), mic.max));
        let left = ui.interact(lr, ui.id().with("inline-mute"), Sense::click());
        let right = ui.interact(rr, ui.id().with("inline-devices"), Sense::click());
        let open = ["call-devices", "call-mic", "call-spk"].iter().any(|k| crate::ui::menu::menu_is_open(&ctx, k));
        let base = if muted { t.badge } else { t.selected };
        let shade = |r: &egui::Response, c: Color32| if r.is_pointer_button_down_on() { c.gamma_multiply(0.7) } else if r.hovered() { c.gamma_multiply(0.85) } else { c };
        let r2 = (BTN / 2.0) as u8;
        ui.painter().rect_filled(lr, egui::CornerRadius { nw: r2, sw: r2, ne: 0, se: 0 }, shade(&left, base));
        ui.painter().rect_filled(rr, egui::CornerRadius { nw: 0, sw: 0, ne: r2, se: r2 }, shade(&right, if open { t.accent } else { base }));
        ui.painter().line_segment([pos2(split, mic.top() + 12.0), pos2(split, mic.bottom() - 12.0)], Stroke::new(1.0_f32, Color32::from_white_alpha(70)));
        self.icons.paint(ui, if muted { "microphone-muted-regular" } else { "microphone-regular" }, Rect::from_center_size(lr.center() + Vec2::new(2.0, 0.0), Vec2::splat(24.0)), Color32::WHITE);
        self.icons.paint(ui, if open { "arrow-up-filled" } else { "arrow-down-filled" }, Rect::from_center_size(rr.center() - Vec2::new(2.0, 0.0), Vec2::splat(12.0)), Color32::WHITE);
        for resp in [&left, &right] {
            if resp.has_focus() { ui.painter().rect_stroke(resp.rect.expand(1.5), 4.0, Stroke::new(2.0_f32, t.focus), egui::StrokeKind::Inside); }
            if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
        }
        if left.on_hover_text(self.mute_tip()).clicked() { acts.push(Act::CallMute); }
        if right.on_hover_text(tr("Audio devices")).clicked() { crate::ui::menu::menu_toggle(&ctx, "call-devices"); }
        x += MIC_W + BTN_GAP;
        if round_at(ui, &mut self.icons, "inline-hang", pos2(x + BTN / 2.0, y), BTN, "handset-down-slash-regular", t.badge, Color32::WHITE, t.focus)
            .on_hover_text(tr("Hang up")).clicked() { acts.push(Act::CallHangUp); }
        for a in acts { let _ = self.dispatch(a, Origin::Ui, &ctx); }
        self.device_menu(&ctx, t, now, rr);
    }

    /// The drag handle under the stage: drag to resize (the messages give or take the room), double-click for the default.
    fn inline_handle(&mut self, ui: &mut egui::Ui, t: &Th, r: Rect, room: f32) {
        let resp = ui.interact(r, ui.id().with("inline-handle"), Sense::click_and_drag());
        let on = resp.hovered() || resp.dragged();
        ui.painter().rect_filled(r, 0.0, if on { t.accent } else { t.sep });
        if on { ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical); }
        if resp.dragged() {
            let cur = stage_height(self.call.win.inline.h, room);
            self.call.win.inline.h = Some(stage_height(Some(cur + resp.drag_delta().y), room));
        }
        if resp.double_clicked() { self.call.win.inline.h = None; }
        resp.on_hover_text(tr("Drag to resize, double-click to reset"));
    }
}

/// `call.state` of a call in `state` (`ended`: it is over and only still on screen; `reconnecting`: its media is down).
pub(crate) fn state_id(state: &CallState, ended: bool, reconnecting: bool) -> &'static str {
    match state {
        _ if ended => "ended",
        CallState::Incoming => "incoming",
        CallState::Dialing | CallState::Connecting => "connecting",
        CallState::Ringing => "ringing",
        CallState::Connected if reconnecting => "reconnecting",
        CallState::Connected => "connected",
        CallState::Ended(_) => "ended",
    }
}

/// The conversation of a call: the direct space with the other side (`email`), else the space it was joined from
/// (`joined`), while that space is still in the list.
pub(crate) fn space_of_call<'a>(spaces: &'a [Space], email: &str, joined: Option<&str>) -> Option<&'a str> {
    let direct = (!email.is_empty()).then(|| spaces.iter().find(|s| s.direct && s.participants.iter().any(|p| p.email.eq_ignore_ascii_case(email)))).flatten();
    direct.or_else(|| joined.and_then(|id| spaces.iter().find(|s| s.id == id))).map(|s| s.id.as_str())
}

/// A call shows inside its conversation when the layout asks for it, a call is on screen that does not ring here (the
/// incoming toast stays as it is), and the call has a conversation.
pub(crate) fn inline_possible(layout_inline: bool, state: Option<&CallState>, has_space: bool) -> bool {
    layout_inline && state.is_some_and(|s| *s != CallState::Incoming) && has_space
}

/// What closing the call window does: an ended call's window just goes, a popped-out inline call goes back into its
/// conversation, any other call ends (the call window's behaviour without an inline layout).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Close { Dismiss, PopIn, HangUp }
pub(crate) fn on_close(ended: bool, pop_in: bool) -> Close {
    if ended { Close::Dismiss } else if pop_in { Close::PopIn } else { Close::HangUp }
}

/// The speaker ring only means something on a live call.
fn live(v: &CallView) -> bool { v.state == CallState::Connected && !v.ended }

/// `WEBOX_SHOT_CALL_PEOPLE`: a made-up group call (us and two others, one of them muted).
fn sample_group(me: &str, my_email: &str) -> Roster {
    let m = |id: &str, name: &str, email: &str, muted: bool, me: bool| Member { id: id.into(), name: name.into(), email: email.into(), state: "JOINED".into(), muted, me, ..Default::default() };
    Roster { members: vec![m("me", me, my_email, false, true), m("p1", "Mara Lind", "mara@example.com", true, false), m("p2", "Lina Roth", "lina@example.com", false, false)], me_host: true, group: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stage_keeps_room_for_the_messages_and_a_minimum_height() {
        assert_eq!(stage_height(None, 800.0), 440.0, "55 % of the room by default");
        assert_eq!(stage_height(Some(10.0), 800.0), MIN_H);
        assert_eq!(stage_height(Some(790.0), 800.0), 800.0 - MIN_REST);
        // A small conversation: the minimum, never more than the room.
        assert_eq!(stage_height(None, 300.0), MIN_H);
        assert!(stage_height(None, 150.0) <= 150.0);
    }

    #[test]
    fn the_call_shows_inline_only_where_the_layout_asks_and_never_while_it_rings() {
        let (conn, inc, ring) = (CallState::Connected, CallState::Incoming, CallState::Ringing);
        assert!(inline_possible(true, Some(&conn), true) && inline_possible(true, Some(&ring), true));
        assert!(!inline_possible(false, Some(&conn), true), "the Webex layout: the call window");
        assert!(!inline_possible(true, Some(&inc), true), "the incoming toast stays as it is");
        assert!(!inline_possible(true, Some(&conn), false), "a call without a conversation keeps its window");
        assert!(!inline_possible(true, None, true));
    }

    #[test]
    fn closing_the_call_window_ends_the_call_unless_it_came_from_the_conversation() {
        assert_eq!(on_close(false, false), Close::HangUp, "unchanged without an inline layout");
        assert_eq!(on_close(false, true), Close::PopIn);
        assert_eq!(on_close(true, true), Close::Dismiss);
        assert_eq!(on_close(true, false), Close::Dismiss);
    }

    #[test]
    fn the_call_state_and_its_conversation() {
        assert_eq!(state_id(&CallState::Dialing, false, false), "connecting");
        assert_eq!(state_id(&CallState::Connecting, false, false), "connecting");
        assert_eq!(state_id(&CallState::Ringing, false, false), "ringing");
        assert_eq!(state_id(&CallState::Incoming, false, false), "incoming");
        assert_eq!(state_id(&CallState::Connected, false, false), "connected");
        assert_eq!(state_id(&CallState::Connected, false, true), "reconnecting");
        assert_eq!(state_id(&CallState::Connected, true, false), "ended");
        assert_eq!(state_id(&CallState::Ended("left".into()), true, false), "ended");
        let p = |e: &str| Person { email: e.into(), ..Default::default() };
        let spaces = vec![
            Space { id: "d1".into(), direct: true, participants: vec![p("me@x"), p("Anna@X")], ..Default::default() },
            Space { id: "g1".into(), participants: vec![p("anna@x")], ..Default::default() },
        ];
        assert_eq!(space_of_call(&spaces, "anna@x", None), Some("d1"), "a 1:1 call: the direct space, address case ignored");
        assert_eq!(space_of_call(&spaces, "", Some("g1")), Some("g1"), "a space meeting: the space it was joined from");
        assert_eq!(space_of_call(&spaces, "bob@x", Some("gone")), None, "no conversation for it");
        assert_eq!(space_of_call(&spaces, "bob@x", None), None);
    }

    #[test]
    fn tiles_are_16_by_9_centred_and_never_overlap() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1000.0, 400.0));
        for n in 1..=7 {
            let r = grid_rects(n, area, 8.0);
            assert_eq!(r.len(), n);
            for (i, a) in r.iter().enumerate() {
                assert!(area.expand(0.5).contains_rect(*a), "{n}: {a:?}");
                assert!((a.width() / a.height() - 16.0 / 9.0).abs() < 0.01);
                for b in &r[i + 1..] { assert!(!a.shrink(0.5).intersects(b.shrink(0.5)), "{n}: {a:?} {b:?}"); }
            }
        }
        // Two tiles side by side, centred.
        let r = grid_rects(2, area, 8.0);
        assert!((r[0].top() - r[1].top()).abs() < 0.01 && ((r[0].left() - area.left()) - (area.right() - r[1].right())).abs() < 0.01);
        let s = speaker_rects(3, area, 8.0);
        assert!(s[0].width() > s[1].width() && s[1].top() > s[0].bottom());
    }

    #[test]
    fn a_one_to_one_call_shows_the_other_side_and_us_a_group_everyone_joined() {
        let none = Roster::default();
        let t = tiles(&none, ("Jonas", "j@x"), ("Me", "me@x"), true, false, None);
        assert_eq!(t.iter().map(|x| (x.key.as_str(), x.muted)).collect::<Vec<_>>(), [("peer", false), ("me", true)]);
        let g = sample_group("Me", "me@x");
        let mut g2 = g.clone();
        g2.members.push(Member { id: "p9".into(), name: "Ringing".into(), state: "NOTIFIED".into(), ..Default::default() });
        let t = tiles(&g2, ("Space", ""), ("Me", "me@x"), false, false, Some("Mara"));
        assert_eq!(t.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["share", "me", "p1", "p2"], "the share first; nobody who isn't in the call");
        assert!(t[2].muted && !t[1].muted);
    }
}
