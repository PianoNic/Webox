//! Call UI: the in-call card (avatar, name, status / timer, mute, device menu, hang-up), the incoming-call toast
//! (320 pt wide: avatar, caller, round answer / decline buttons), ringing sounds, the audio device pickers (in the call card
//! and in Settings > Audio) and the session's call history.
//! Signalling and media live in `cloud/locus/` / `cloud/media.rs`.
//! Strings: "Connecting...", "Accept", "Decline", "Connected", "Ringing...", "Microphone" / "Speaker" come from the
//! language pack; the rest is Webox's own wording (assets/i18n/webox).
use crate::media::audio::{self, Choice, Dev};
use crate::cloud::locus::{CallEvent, CallReq, CallState};
use crate::media::sounds::{self, Prefs};
use super::menu::{menu_is_open, menu_close, menu_open, menu_toggle, toast_frame, webex_menu, Align, Entry, Item, Side};
use crate::*;

/// Minimum pause before the level meter tries to open a microphone again after a failed open.
const MIC_RETRY_SECS: f64 = 5.0;

/// The state the call cues compare with: connected (and since when), my mute, reconnecting, the others who are in the call.
#[derive(Default)]
struct Cues { connected: Option<std::time::Instant>, muted: bool, reconnecting: bool, people: HashSet<String> }

pub(crate) struct Shown { pub state: CallState, pub name: String, pub email: String, pub since: f64, pub confirmed: bool, pub ended_at: Option<f64> }

/// A device being opened in the background (`audio::Engine::open_*_async`): its name once open, or why it failed.
type Opening = std::sync::mpsc::Receiver<Result<String, String>>;

#[derive(Default)]
pub(crate) struct CallUi {
    pub cur: Option<Shown>, pub history: Vec<(String, bool, &'static str)>,
    choice: Option<Choice>, pub(crate) muted: bool, pub(crate) open_menu: bool,
    /// Our screen share runs (the cloud thread says so), or a pick went to it and the answer is pending.
    pub(crate) sharing: bool, pub(crate) share_pending: bool,
    /// The other side shares (their name): the call window shows it as the stage. Its texture and the picture number
    /// it holds (a new picture is uploaded once, never per frame).
    pub(crate) remote_share: Option<String>, share_tex: Option<egui::TextureHandle>, share_seq: u64,
    /// The zoom of the received share (`call_win/share_zoom.rs`): kept while it goes on, fitted again for the next one.
    pub(crate) share_zoom: super::call_win::ZoomUi,
    /// Mute as Locus has it: the other side's microphone, ours (muted by others, unmute allowed, asked to unmute).
    pub(crate) mute: cloud::locus::MuteInfo,
    /// Everyone in the call (the participants panel, `call_win/roster.rs`), as Locus has them.
    pub(crate) roster: cloud::locus::controls::Roster,
    /// Camera video in the call (ours and the other side's), as the cloud thread reports it (`Resp::CallVideo`). The
    /// pictures: `cloud::video_rx::{remote, self_view}`; on / off / switch: `CallReq::Video`.
    pub(crate) video: cloud::locus::video::VideoInfo,
    /// The call's media is down for a while (`Resp::CallReconnecting`): "Reconnecting…" instead of "Connected".
    pub(crate) reconnecting: bool,
    // Separate-window state, offline sample mode (no sound, no microphone), toast's ring switch.
    pub(crate) win: super::call_win::WinState, pub(crate) sample: bool, pub(crate) ring_muted: bool,
    /// Plays ringtone / ringback / test tones (its own streams, on the ringtone or speaker device).
    /// Each engine with its device open until it answered; `ring_devs`: the worker listing the devices for "ring on all".
    ring: Vec<(audio::Engine, Option<Opening>)>, ring_kind: u8, prefs: Option<Prefs>,
    ring_devs: Option<std::sync::mpsc::Receiver<Vec<String>>>,
    /// One-shot sounds (message sounds, call-end tones, tests): the engine and, until it answered, its device open.
    once: Vec<(audio::Engine, Option<Opening>)>,
    /// What the call cues (`cue_sounds`) saw last frame.
    cues: Cues,
    /// Capture-only engine for the level meter while a device picker is on screen.
    mic_test: Option<audio::Engine>, mic_seen: f64,
    /// When opening the meter's microphone last failed: retried at most every `MIC_RETRY_SECS`, never per frame
    /// (opening a device blocks, for a Bluetooth headset for a long time).
    mic_fail_at: Option<f64>,
    /// Answer of the meter microphone's asynchronous open (the page never waits for the device).
    mic_opening: Option<Opening>,
    /// When starting the ringtone / ringback last failed (no output device opened, or the sound file can't be decoded):
    /// retried at most every `MIC_RETRY_SECS` while the call rings, never per frame.
    ring_fail_at: Option<std::time::Instant>,
    pub(crate) ins: Vec<Dev>, pub(crate) outs: Vec<Dev>, listed_at: f64,
    /// Device enumeration runs on a worker thread (it blocks for a noticeable time on Windows); the answer lands here.
    dev_job: Option<std::sync::mpsc::Receiver<(Vec<Dev>, Vec<Dev>)>>,
    // Call history, calendar, scheduler, keypad (ui/meetcall.rs).
    pub(crate) mc: super::meetcall::McState,
    /// Settings > Video: camera list and the live preview (released when the page is left).
    pub(crate) cam: super::settings::video_page::CamUi,
    /// The call window's side of video: the self view, the textures, the camera list (`video.rs`).
    pub(crate) video_ui: video::VideoUi,
    /// The ringing call was ignored ("Ignore call"): toast gone, no local ring, the call is not declined (my other
    /// devices keep ringing until the caller gives up). Per call, like `ring_muted` and `reply_open`.
    pub(crate) ignored: bool,
    /// Answer was pressed and the card says "Connecting..." already; the cloud thread hasn't reported the answer yet.
    pub(crate) answering: bool,
    /// The toast shows the quick replies ("Decline call and reply with a text") instead of its buttons.
    pub(crate) reply_open: bool,
    /// The caller whose ringing call was declined because of the block list (once per call; cleared when it ends).
    blocked: Option<String>,
    /// The conversation the call belongs to (`call.space`), fixed when the call starts: the space it was started from
    /// (a header's call button, a space meeting), else the direct space with the other side, else for an incoming call the
    /// caller's direct space. Kept for the whole call, so the address the locus reports later (empty while the other side
    /// isn't listed yet, or another of their addresses) can't move the call out of its conversation.
    pub(crate) space: Option<String>,
    /// The conversation a call is being started from (`call.start_in`), for the dial that follows (taken there).
    pub(crate) dial_from: Option<String>,
}

impl CallUi {
    /// A new call comes on screen: it belongs to `space`, and it starts in its conversation again (not popped out, not
    /// full screen), even when the last call's end screen is still showing.
    pub(crate) fn begin(&mut self, space: Option<String>) {
        self.space = space;
        self.win.inline.call_gone();
    }

    /// Our outgoing call to `email` comes on screen ("Connecting..."): its conversation is the one it was started from
    /// (`dial_from`, while that space is in the list), else the direct space with `email`.
    pub(crate) fn dial(&mut self, spaces: &[Space], email: &str, name: &str, now: f64) {
        let from = self.dial_from.take().filter(|id| spaces.iter().any(|s| &s.id == id));
        self.begin(from.or_else(|| direct_space_with(spaces, email)));
        self.cur = Some(Shown { state: CallState::Dialing, name: name.to_string(), email: email.to_string(), since: now, confirmed: false, ended_at: None });
    }

    /// A call event from the cloud thread, before it replaces what is on screen: a call that is new here (nothing on screen,
    /// or only the last call's end screen) starts fresh and belongs to the caller's direct space. Returns the address to
    /// show: the event's, or the one already on screen when the event carries none.
    pub(crate) fn on_event_space(&mut self, spaces: &[Space], email: &str, state: &CallState) -> String {
        let new = self.cur.as_ref().is_none_or(|c| c.ended_at.is_some());
        if new && !matches!(state, CallState::Ended(_)) { self.begin(direct_space_with(spaces, email)); }
        match self.cur.as_ref() {
            Some(c) if email.is_empty() && !new => c.email.clone(),
            _ => email.to_string(),
        }
    }
}

/// Quick replies of "Decline call and reply with a text". The official desktop app has the action (keyboard
/// shortcut "Decline call and reply with a text") but ships no reply texts, so these are Webox's own; the toast's last
/// entry opens the chat for a custom message ("Write a custom message."). Shown and sent through `tr`.
pub(crate) const QUICK_REPLIES: [&str; 3] = ["Can't talk right now.", "I'll call you back soon.", "I'm in a meeting right now."];

/// Which sound plays: 0 none, 1 ringtone (incoming), 2 ringback (my outgoing call rings). An incoming call stays silent when
/// call sounds are off, the toast's bell muted it, it was ignored, or "Do not disturb" / quiet hours are on (`silenced`,
/// which mutes notifications in the official app); my own outgoing ringback is not a notification and still plays.
pub(crate) fn ring_kind(call_sounds: bool, sample: bool, muted: bool, ignored: bool, silenced: bool, state: Option<&CallState>) -> u8 {
    if !call_sounds || sample { return 0; }
    match state {
        Some(CallState::Incoming) if !(muted || ignored || silenced) => 1,
        Some(CallState::Dialing | CallState::Ringing) => 2,
        _ => 0,
    }
}

/// The caller is on the local block list (Settings > Calling > Block list): an entry with an @ matches the e-mail
/// (case-insensitive); any other entry is a phone number and matches a caller address whose user part is that number
/// (digits compared, so "+41 44 123 45 67" matches "+41441234567@example.com").
pub(crate) fn is_blocked(list: &[String], email: &str) -> bool {
    let email = email.trim();
    if email.is_empty() { return false; }
    let user = email.split('@').next().unwrap_or("");
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let phone_like = !user.is_empty() && user.chars().all(|c| c.is_ascii_digit() || " +-()./".contains(c));
    list.iter().map(|e| e.trim()).filter(|e| !e.is_empty()).any(|e| {
        if e.contains('@') { e.eq_ignore_ascii_case(email) } else { let d = digits(e); phone_like && d.len() >= 3 && d == digits(user) }
    })
}

/// Status text of the card / toast.
pub(crate) fn state_text(s: &CallState, secs: u64) -> String {
    match s {
        CallState::Dialing | CallState::Connecting => tr("Connecting...").into(),
        CallState::Ringing => tr("Ringing...").into(),
        CallState::Incoming => tr("Incoming call").into(),
        CallState::Connected => format!("{} · {:02}:{:02}", tr("Connected"), secs / 60, secs % 60),
        CallState::Ended(w) => tr(match w.as_str() { "declined" => "Call rejected", "unanswered" => "No Response", "missed" => "Missed Call", _ => "Call ended" }).into(),
    }
}

/// An ended call that only rang here (incoming, never answered on this device) closes without a call window, end
/// screen or tone: I declined it, the caller cancelled, or another of my devices took it.
pub(crate) fn ends_quietly(incoming: bool, shown: Option<&CallState>) -> bool {
    incoming && shown.is_none_or(|s| *s == CallState::Incoming)
}

/// The state to show for a cloud call event while our answer may still be on its way (`answering`), and whether it still
/// is: the ringing state the cloud thread repeats until it handled the answer stays "Connecting..."; any other state is
/// the answer's (or the call's end) and ends the wait.
pub(crate) fn answering_state(answering: bool, ev: CallState) -> (CallState, bool) {
    match ev {
        CallState::Incoming if answering => (CallState::Connecting, true),
        s => (s, false),
    }
}

/// The caller's existing 1:1 space (where a quick reply goes), if there is one.
pub(crate) fn direct_space_with(spaces: &[Space], email: &str) -> Option<String> {
    if email.is_empty() { return None; }
    spaces.iter().find(|s| s.direct && s.participants.iter().any(|p| p.email.eq_ignore_ascii_case(email))).map(|s| s.id.clone())
}

impl App {
    /// "Decline call and reply with a text": declines the ringing call, then sends `text` to the caller's 1:1
    /// space (created when there is none yet). Offline sample: the made-up call just goes, nothing is sent.
    pub(crate) fn decline_with_reply(&mut self, email: &str, text: &str, now: f64) {
        if self.call.sample { self.call.cur = None; return; }
        self.hang_up();
        let Some(c) = &self.client else { return };
        if email.is_empty() { return; }
        match direct_space_with(&self.spaces, email) {
            Some(id) => c.req(Req::Send(id, text.to_string())),
            None => c.req(Req::Direct { who: email.to_string(), text: text.to_string(), invite: false }),
        }
        self.toast(tr("Message sent"), now);
    }

    /// Places an audio call to `email` (checked again, and before any request, in the cloud thread).
    pub(crate) fn start_call(&mut self, email: &str, name: &str, now: f64) { self.start_call_with(email, name, now, false) }

    /// Places a call to `email`, with our camera on when `video` ("Video call").
    pub(crate) fn start_call_with(&mut self, email: &str, name: &str, now: f64, video: bool) {
        if self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none()) { self.toast(tr("A call is already in progress."), now); return; }
        if !email.trim().is_empty() && !self.person_callable(&cloud::Person { email: email.trim().to_string(), ..Default::default() }) { self.toast(tr("Calling isn't available."), now); return; }
        if let Err(e) = cloud::locus::call_allowed(email, std::env::var(cloud::locus::GUARD_ENV).ok().as_deref()) { self.toast(e, now); return; }
        if self.client.is_none() { self.toast(tr("Not connected"), now); return; }
        let choice = self.call_choice(); // joined muted / deafened when so
        self.prime_video(video);
        let Some(c) = &self.client else { return };
        c.req(Req::Call(CallReq::Dial(email.trim().to_string(), choice)));
        self.call.dial(&self.spaces, email.trim(), name, now);
    }

    pub(crate) fn hang_up(&mut self) {
        // Queued behind a dial that is still in flight; the card closes when the cloud thread reports the end
        // (or the dial's error arrives, see `call_failed`).
        if let Some(c) = &self.client { c.req(Req::Call(CallReq::HangUp)); }
    }
    /// Answers with the camera on when "Answer calls with my video on" is set.
    /// The card says "Connecting..." and the ring stops on the click itself, not when the cloud thread's answer reports back
    /// (opening the audio devices and joining take a moment).
    fn answer_call(&mut self) {
        let choice = self.call_choice();
        let video = self.answer_with_video();
        self.prime_video(video);
        let Some(c) = &self.client else { return };
        c.req(Req::Call(CallReq::Answer(choice)));
        if let Some(cur) = self.call.cur.as_mut().filter(|c| c.state == CallState::Incoming && c.ended_at.is_none()) {
            cur.state = CallState::Connecting;
            self.call.answering = true;
        }
    }

    /// An error came from the cloud thread: if our dial never got confirmed, it failed, so close the card.
    pub(crate) fn call_failed(&mut self) {
        if self.call.cur.as_ref().is_some_and(|c| !c.confirmed) { self.call.cur = None; }
        // An answer that failed before the cloud thread reported it: the call still rings here (`answering_state`).
        if std::mem::take(&mut self.call.answering) { if let Some(c) = self.call.cur.as_mut().filter(|c| c.state == CallState::Connecting) { c.state = CallState::Incoming; } }
        self.call.share_pending = false; // a share start that failed says so with its own error
    }

    /// Mute in the call changed (the cloud thread follows the locus). Being muted by someone else, or asked to unmute,
    /// is said once (the official client: "You've been muted by others.").
    pub(crate) fn on_call_mute(&mut self, m: cloud::locus::MuteInfo, now: f64) {
        let prev = self.call.mute;
        if m.me.remote && !prev.me.remote { self.toast(tr("You've been muted by others."), now); }
        if m.me.unmute_requested && !prev.me.unmute_requested && self.call.muted { self.toast(tr("You're being asked to unmute yourself."), now); }
        self.call.muted = m.local;
        self.call.mute = m;
    }

    /// The other side's muted microphone on their avatar (`ar`): a round badge at its lower right, like the roster's
    /// `participantListItem-audioMuted` icon. Nothing while they're not muted.
    pub(crate) fn peer_muted_badge(&mut self, ui: &egui::Ui, t: &Th, ar: Rect) {
        if !self.call.mute.peer_muted { return; }
        let d = (ar.width() * 0.32).clamp(18.0, 36.0);
        let c = ar.right_bottom() - Vec2::splat(d * 0.42);
        ui.painter().circle_filled(c, d / 2.0 + 2.0, t.win);
        ui.painter().circle_filled(c, d / 2.0, t.badge);
        self.icons.paint(ui, "microphone-muted-regular", Rect::from_center_size(c, Vec2::splat(d * 0.6)), Color32::WHITE);
        ui.interact(Rect::from_center_size(c, Vec2::splat(d)), ui.id().with(("peer-muted", ar.min.x as i32)), Sense::hover()).on_hover_text(tr("Muted"));
    }

    /// The mute button's tooltip (muted by someone else and not allowed to unmute: says so).
    pub(crate) fn mute_tip(&self) -> &'static str {
        if self.call.muted && self.call.mute.me.remote && !self.call.mute.me.unmute_allowed { tr("Muted by others") }
        else if self.call.muted { tr("Unmute") } else { tr("Mute") }
    }

    /// The other side's share started (their name) or ended.
    pub(crate) fn on_remote_share(&mut self, who: Option<String>) {
        if who.is_none() { self.call.share_tex = None; self.call.share_seq = 0; }
        if who != self.call.remote_share { self.share_zoom_reset(); } // a new share starts fitted
        self.call.remote_share = who;
    }

    /// The received share's newest picture and its size, uploaded to the GPU only when a new one arrived (the decoder
    /// thread made the image; the same `Arc` goes up, nothing is copied here). None while no picture has come yet.
    pub(crate) fn remote_share_picture(&mut self, ctx: &egui::Context) -> Option<(egui::TextureId, Vec2)> {
        self.call.remote_share.as_ref()?;
        if let Some(p) = cloud::share_rx::latest().filter(|p| p.seq != self.call.share_seq) {
            let img = egui::ImageData::Color(p.image.clone());
            match &mut self.call.share_tex {
                Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                None => self.call.share_tex = Some(ctx.load_texture("call-remote-share", img, egui::TextureOptions::LINEAR)),
            }
            self.call.share_seq = p.seq;
        }
        self.call.share_tex.as_ref().map(|t| (t.id(), t.size_vec2()))
    }

    /// The call window's share button: opens the screen / window picker, or stops our share.
    pub(crate) fn share_button(&mut self, now: f64) {
        if self.call.sharing { if let Some(c) = &self.client { c.req(Req::Call(CallReq::Share(None))); } self.call.sharing = false; return; }
        // still starting (the portal dialog, the negotiation): a second press cancels it
        if self.call.share_pending { if let Some(c) = &self.client { c.req(Req::Call(CallReq::Share(None))); } self.call.share_pending = false; return; }
        if let Some(why) = crate::media::share::unavailable() { self.toast(why, now); return; }
        super::share_picker::open();
    }

    /// The picker's choice goes to the call (each frame; nothing when the dialog was closed without a pick).
    fn take_share_choice(&mut self, now: f64) {
        let Some(ch) = super::share_picker::take_choice() else { return };
        let live = self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_none() && c.state == CallState::Connected);
        if !live { self.toast(tr("Screen sharing is only possible once the call is connected."), now); return; }
        let Some(c) = &self.client else { self.toast(tr("Not connected"), now); return };
        c.req(Req::Call(CallReq::Share(Some(cloud::locus::share::ShareReq { source: ch.source, opts: ch.opts }))));
        self.call.share_pending = true;
    }

    /// "Do not disturb" or quiet hours: an incoming call does not ring (the toast still shows, silent).
    pub(crate) fn calls_silenced(&self) -> bool { self.me.status == "DoNotDisturb" || self.quiet_now() }

    pub(crate) fn on_call_event(&mut self, mut ev: CallEvent, now: f64) {
        // Answered here a moment ago (`answer_call`): until the cloud thread reports the answer, the ringing state it still
        // repeats keeps showing "Connecting...". Only for the same call, still shown as answered.
        let answering = std::mem::take(&mut self.call.answering)
            && self.call.cur.as_ref().is_some_and(|c| c.state == CallState::Connecting && c.ended_at.is_none() && c.email.eq_ignore_ascii_case(&ev.email));
        (ev.state, self.call.answering) = answering_state(answering, ev.state);
        let prev_incoming = self.call.cur.as_ref().is_some_and(|c| c.state == CallState::Incoming && c.ended_at.is_none());
        if ev.incoming && ev.state == CallState::Incoming {
            // Block list: declined before anything rings or shows (once per call; the locus repeats the ringing state).
            let list: Vec<String> = self.settings["block_list"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
            if is_blocked(&list, &ev.email) {
                if self.call.blocked.as_deref() != Some(ev.email.as_str()) { self.call.blocked = Some(ev.email.clone()); self.hang_up(); }
                self.call.cur = None;
                return;
            }
            // A new ringing call: the toast's per-call switches start fresh.
            if !prev_incoming { self.call.ignored = false; self.call.reply_open = false; self.call.ring_muted = false; }
        }
        let known = self.people.iter().chain(self.spaces.iter().flat_map(|s| s.participants.iter())).find(|p| !ev.email.is_empty() && p.email.eq_ignore_ascii_case(&ev.email)).map(|p| p.name.clone());
        let name = [known, Some(ev.name.clone()).filter(|n| !n.is_empty()), self.call.cur.as_ref().map(|c| c.name.clone()).filter(|n| !n.is_empty()), Some(ev.email.clone())]
            .into_iter().flatten().find(|n| !n.is_empty()).unwrap_or_else(|| tr("Unknown").into());
        let email = self.call.on_event_space(&self.spaces, &ev.email, &ev.state);
        let prev = self.call.cur.take();
        let (mut since, was_connected) = prev.as_ref().map_or((now, false), |p| (p.since, p.state == CallState::Connected));
        if ev.state == CallState::Connected && !was_connected { since = now; }
        let ended_at = if let CallState::Ended(w) = &ev.state {
            let blocked = self.call.blocked.take().is_some_and(|b| b.eq_ignore_ascii_case(&ev.email));
            // The result in English; shown through tr() (calls_page compares "Missed").
            let r = match w.as_str() { _ if blocked => "Blocked", "declined" => "Declined", "missed" => "Missed", "unanswered" => "No Response", "elsewhere" => "Answered elsewhere", _ => "Ended" };
            self.call.history.insert(0, (name.clone(), ev.incoming, r));
            self.call.history.truncate(30);
            self.voice_after_call();
            self.call.sharing = false; self.call.share_pending = false;
            self.on_remote_share(None);
            self.call.mute = Default::default();
            self.end_video();
            super::share_picker::close();
            self.call.mc.keypad = false; self.call.mc.keypad_text.clear();
            if let Some(c) = &self.client { c.req(Req::CallHistory); } // the session is in janus now
            if w == "missed" && ev.incoming && !blocked { self.on_missed_call(&name, &ev.email, now); } // rail badge + toast (calls_page)
            // An incoming call that ends while it still rings here (I declined it, the caller cancelled, another of my
            // devices took it) just stops ringing: no call window, no "Call rejected" screen, no tone. Like the official
            // client, which only removes its incoming-call notification.
            // (an answer still on its way counts as ringing: the call never connected here)
            let shown = if answering { Some(&CallState::Incoming) } else { prev.as_ref().map(|p| &p.state) };
            if ends_quietly(ev.incoming, shown) { self.call.cur = None; return; }
            // Call-end tone (see sounds.rs).
            // (sound event, Webox's sound); a theme may replace the sound (media/sounds.rs, THEME_SOUNDS).
            let tone = match w.as_str() { "declined" => Some(("call.declined", "BusyTone")), "unanswered" => Some(("call.failed", "FastBusy")), "left" if was_connected => Some(("call.ended", "FastBusy")), _ => None };
            let p = self.prefs();
            if let (Some((ev, id)), true) = (tone, p.call_sounds) {
                if let Some(pcm) = sounds::for_event(ev, id) { let out = self.choice().output; self.play_pcm_once(&pcm, &out, false, p.ringer_volume); }
            }
            Some(now)
        } else { None };
        self.call.cur = Some(Shown { state: ev.state, name, email, since, confirmed: true, ended_at });
    }

    /// Ringtone (incoming) / ringback (outgoing, until the callee answers) on the right output device.
    fn ring_sound(&mut self, state: Option<&CallState>) {
        use std::sync::mpsc::TryRecvError;
        let p = self.prefs();
        let kind = ring_kind(p.call_sounds, self.call.sample, self.call.ring_muted, self.call.ignored, self.calls_silenced(), state);
        if kind != self.call.ring_kind { self.call.ring.clear(); self.call.ring_devs = None; self.call.ring_kind = kind; } // stops on answer / decline / hang-up / end
        if kind == 0 { self.call.ring_fail_at = None; return; }
        // A failed start (sound file unreadable, no output device opened) is retried at most every MIC_RETRY_SECS: retrying it
        // every frame would list and open the audio devices (and re-decode the file) again and again while the call rings.
        if self.call.ring.is_empty() && self.call.ring_devs.is_none() && self.call.ring_fail_at.is_some_and(|t| t.elapsed().as_secs_f64() < MIC_RETRY_SECS) { return; }
        // The theme's ringtone / ringback while the person has not chosen another ringtone (media/sounds.rs, THEME_SOUNDS).
        let pcm = if kind == 1 { sounds::for_event("call.ringtone", &p.ringtone) } else { sounds::for_event("call.ringback", "Ringback") };
        let Some(pcm) = pcm else { self.call.ring_fail_at = Some(std::time::Instant::now()); return };
        if self.call.ring.is_empty() {
            // Nothing here waits for a device: "ring on all devices" lists them on a worker thread, and every device opens on
            // its engine's own thread (the ringtone queued meanwhile plays once it is open).
            let devs = match &self.call.ring_devs {
                Some(rx) => match rx.try_recv() { Ok(v) => { self.call.ring_devs = None; v } Err(TryRecvError::Empty) => return, Err(TryRecvError::Disconnected) => { self.call.ring_devs = None; vec![] } },
                None => {
                    let c = self.choice();
                    let dev = if kind == 1 && !c.ringtone.is_empty() { c.ringtone } else { c.output };
                    if kind == 1 && p.ring_all_devices {
                        let (tx, rx) = std::sync::mpsc::channel();
                        std::thread::spawn(move || { let _ = tx.send(Self::out_devices(&dev, true)); crate::ui::wake(); });
                        self.call.ring_devs = Some(rx);
                        return;
                    }
                    vec![dev]
                }
            };
            for d in devs { let e = audio::Engine::new(); let opened = e.open_output_async(&d); e.io.set_volume(p.ringer_volume); self.call.ring.push((e, Some(opened))); }
        }
        // Engines whose device didn't open go; the call view repaints every 200 ms while it rings, so the answers are seen.
        self.call.ring.retain_mut(|(_, opened)| match opened.as_ref().map(|rx| rx.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => true,
            Some(Ok(Ok(_))) => { *opened = None; true }
            Some(Ok(Err(_)) | Err(TryRecvError::Disconnected)) => false,
        });
        if self.call.ring.is_empty() { self.call.ring_fail_at = Some(std::time::Instant::now()); return; }
        self.call.ring_fail_at = None;
        // Loop: refill whenever less than half a second is queued (ringtone / ringback files include their own pauses).
        for (e, _) in &self.call.ring { e.io.set_volume(p.ringer_volume); if e.io.play_pending() < audio::RATE as usize / 2 { e.io.play_long(&pcm); } }
    }

    /// Short cues in a call that only a theme gives a sound (media/sounds.rs, THEME_SOUNDS): I joined, someone joined or left,
    /// I muted or unmuted, the call is reconnecting. One per frame at most; the people already there when I join, and the
    /// roster filling in during the first two seconds, make no sound.
    fn cue_sounds(&mut self, live: Option<&CallState>) {
        let on = live == Some(&CallState::Connected) && !self.call.sample;
        let people: HashSet<String> = self.call.roster.members.iter().filter(|m| !m.me && m.joined()).map(|m| m.id.clone()).collect();
        let since = if on { Some(self.call.cues.connected.unwrap_or_else(std::time::Instant::now)) } else { None };
        let now = Cues { connected: since, muted: self.call.muted, reconnecting: self.call.reconnecting, people };
        let prev = std::mem::replace(&mut self.call.cues, now);
        let Some(since) = since else { return };
        let c = &self.call.cues;
        let settled = since.elapsed().as_secs_f32() > 2.0;
        let ev = if prev.connected.is_none() { "call.joined" }
            else if c.muted != prev.muted { if c.muted { "call.muted" } else { "call.unmuted" } }
            else if c.reconnecting && !prev.reconnecting { "call.reconnecting" }
            else if settled && c.people.difference(&prev.people).next().is_some() { "call.participant_joined" }
            else if settled && prev.people.difference(&c.people).next().is_some() { "call.participant_left" }
            else { return };
        let p = self.prefs();
        if !p.call_sounds { return }
        if let Some(pcm) = sounds::for_event(ev, "") { let out = self.choice().output; self.play_pcm_once(&pcm, &out, false, p.ringer_volume); }
    }

    /// Output device names to play on: all of them (each sink once), or the chosen one ("" = system default). Listing them
    /// blocks: `all` only off the UI thread.
    fn out_devices(dev: &str, all: bool) -> Vec<String> {
        if all {
            let mut seen = HashSet::new();
            let v: Vec<String> = audio::outputs().into_iter().map(|d| d.name).filter(|n| seen.insert(n.clone())).collect();
            if !v.is_empty() { return v; }
        }
        vec![dev.to_string()]
    }

    pub(crate) fn prefs(&mut self) -> Prefs {
        if self.call.prefs.is_none() { self.call.prefs = Some(Prefs::load(&self.settings)); }
        self.call.prefs.clone().unwrap_or_default()
    }
    pub(crate) fn save_prefs(&mut self, p: Prefs) {
        p.store(&mut self.settings);
        system::save_settings(&self.cfg, &self.settings);
        self.call.prefs = Some(p);
    }

    /// The Settings pages change snd_* themselves; drop the cached prefs.
    pub(crate) fn reset_prefs_cache(&mut self) { self.call.prefs = None; }

    pub(crate) fn play_once(&mut self, id: &str, dev: &str, all: bool, vol: f32) {
        if let Some(pcm) = sounds::pcm(id) { self.play_pcm_once(&pcm, dev, all, vol) }
    }

    /// Plays decoded 48 kHz mono samples once (a sound of Webox or of the theme).
    pub(crate) fn play_pcm_once(&mut self, pcm: &[i16], dev: &str, all: bool, vol: f32) {
        for d in Self::out_devices(dev, all) {
            // The device opens on the engine's own thread, so an incoming message never makes the UI wait for it (tens of ms, up to
            // 10 s for a stuck device). A failed open drops the engine (see `prune_once`). Speaker only: opening the default
            // microphone too failed the whole open when it was busy or blocked, and switched Bluetooth earbuds to hands-free
            // mode, which mutes the stereo output the sound was sent to.
            let e = audio::Engine::new();
            let opened = e.open_output_async(&d);
            e.io.set_volume(vol); e.io.play_long(pcm);
            self.call.once.push((e, Some(opened)));
        }
        crate::ui::wake(); // so `prune_once` runs and schedules the frame that releases the device
    }

    /// Drops one-shot sounds whose device didn't open or that have played out (which closes the device), and asks for the
    /// frame that will do it: the window has no periodic redraw, so a finished sound must not wait for the next input to
    /// release its output stream.
    fn prune_once(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        self.call.once.retain_mut(|(e, opened)| {
            if let Some(rx) = opened {
                match rx.try_recv() {
                    Ok(Ok(_)) => *opened = None,
                    Ok(Err(_)) | Err(TryRecvError::Disconnected) => return false, // no device: nothing will play
                    Err(TryRecvError::Empty) => return true,
                }
            }
            e.io.play_pending() > 0
        });
        if self.call.once.is_empty() { return; }
        let opening = self.call.once.iter().any(|(_, o)| o.is_some());
        let left = self.call.once.iter().map(|(e, _)| e.io.play_pending()).max().unwrap_or(0) as f64 / audio::RATE as f64;
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(if opening { 0.05 } else { left + 0.05 }));
    }

    /// The new-message sound for a chat that isn't open: per category, off in Do not disturb or when switched off.
    pub(crate) fn message_sound(&mut self, space_id: &str) {
        let p = self.prefs();
        if !p.msg_sounds || self.me.status == "DoNotDisturb" || self.quiet_now() { return; } // + quiet hours
        let (direct, fav) = self.spaces.iter().find(|s| s.id == space_id).map_or((false, false), |s| (s.direct, s.favorite));
        let id = if fav { p.msg_favorite } else if direct { p.msg_dm } else { p.msg_space };
        let Some(pcm) = sounds::for_event("message", &id) else { return }; // the theme's sound unless another one was chosen
        let out = self.choice().output;
        self.play_pcm_once(&pcm, &out, false, p.msg_volume);
    }

    /// `--screenshot` helper: shows the call UI with made-up data so the layout can be compared (nothing is sent anywhere).
    pub(crate) fn preview_call(&mut self, kind: &str, now: f64) {
        let state = match kind { "incoming" => CallState::Incoming, "ringing" => CallState::Ringing, "connecting" => CallState::Connecting, _ => CallState::Connected };
        self.call.open_menu = kind == "menu";
        self.call.cur = Some(Shown { state, name: "Max Muster".into(), email: String::new(), since: now - 83.0, confirmed: true, ended_at: None });
    }

    // The call surface. `call_view` / `incoming_toast_ui` / `call_card_ui` / `apply_call_actions` draw into any `egui::Ui`
    // (they never touch the central panel), so the surface can be hosted by an Area in the main window (`call_overlay`) or by
    // a separate egui viewport's CentralPanel; the device menu uses only the Context, so it follows its host viewport.

    /// What the call surface needs for one frame; `None` when there is nothing to show.
    pub(crate) fn call_view(&mut self, ctx: &egui::Context, now: f64) -> Option<CallView> {
        if std::mem::take(&mut self.call.open_menu) { menu_open(ctx, "call-devices"); } // --screenshot preview only
        if self.call.cur.as_ref().is_some_and(|c| c.ended_at.is_some_and(|e| now - e > 3.0)) { self.call.cur = None; menu_close(ctx, "call-devices"); }
        if self.call.mic_test.is_some() && now - self.call.mic_seen > 1.0 { self.call.mic_test = None; self.call.mic_opening = None; } // meter not on screen any more
        self.call.cam.idle(now); // camera preview not on screen any more: stop the camera
        self.prune_once(ctx);
        let live = self.call.cur.as_ref().filter(|c| c.ended_at.is_none()).map(|c| c.state.clone());
        self.ring_sound(live.as_ref());
        self.cue_sounds(live.as_ref());
        self.take_share_choice(now);
        self.video_frame(now);
        if self.call.cur.is_none() { self.call.space = None; self.call.win.inline.call_gone(); }
        self.call_view_now(ctx, now)
    }

    /// This frame's call data without the per-frame work of [`Self::call_view`] (sounds, share pick, video), for a second
    /// host of the same call in one frame (the inline stage in the conversation).
    pub(crate) fn call_view_now(&mut self, ctx: &egui::Context, now: f64) -> Option<CallView> {
        let c = self.call.cur.as_ref()?;
        let (state, name, email, since, ended) = (c.state.clone(), c.name.clone(), c.email.clone(), c.since, c.ended_at.is_some());
        let secs = if state == CallState::Connected { (now - since).max(0.0) as u64 } else { 0 };
        let photo = self.photo_for(ctx, "", &email);
        ctx.request_repaint_after(std::time::Duration::from_millis(if menu_is_open(ctx, "call-devices") { 60 } else { 200 }));
        Some(CallView { state, name, email, secs, ended, photo, reconnecting: self.call.reconnecting })
    }

    /// The incoming-call toast content (288 wide), in the toolkit's toast frame.
    pub(crate) fn incoming_toast_ui(&mut self, ui: &mut egui::Ui, t: &Th, v: &CallView) -> CallActions {
        let mut a = CallActions::default();
        toast_frame(t).inner_margin(16).show(ui, |ui| {
            ui.set_width(288.0);
            ui.horizontal(|ui| {
                avatar_photo(ui, &mut self.icons, t, &v.name, 48.0, false, None, None, v.photo);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&v.name).font(F::Subtitle.semibold()).color(t.text1));
                    ui.label(RichText::new(state_text(&v.state, 0)).size(13.0).color(t.text2));
                });
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (icon, tip) = super::call_toast::answer_look(self.answer_with_video());
                if round_fill(ui, &mut self.icons, icon, t.green, 40.0).on_hover_text(tip).clicked() { a.answer = true }
                if round_fill(ui, &mut self.icons, "handset-down-slash-regular", t.badge, 40.0).on_hover_text(tr("Decline")).clicked() { a.hang = true }
            });
        });
        a
    }

    /// The call card content (280 wide): avatar, name, status / timer, mute | hang up | devices, level meter. The device
    /// button opens the toolkit balloon menu (microphones, speakers, test tone).
    pub(crate) fn call_card_ui(&mut self, ui: &mut egui::Ui, t: &Th, now: f64, v: &CallView) -> CallActions {
        let mut a = CallActions::default();
        let ctx = ui.ctx().clone();
        let share = v.state == CallState::Connected && !v.ended && self.call.remote_share.is_some();
        ui.set_width(if share { 480.0 } else { 280.0 });
        if share {
            // the other side's screen on top of the card (the in-window fallback of the call window's stage)
            let who = self.call.remote_share.clone().filter(|n| !n.is_empty()).unwrap_or_else(|| v.name.clone());
            ui.label(RichText::new(crate::trq!("%1 is sharing the screen", who)).font(F::Secondary.semibold()).color(t.text1));
            let (r, _) = ui.allocate_exact_size(Vec2::new(480.0, 270.0), Sense::hover());
            ui.painter().rect_filled(r, 4.0, Color32::BLACK);
            match self.remote_share_picture(&ctx) {
                Some((id, size)) => { ui.painter().image(id, Rect::from_center_size(r.center(), crate::ui::call_win::fit_size(size, r.size())), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE); }
                None => { ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, tr("Loading share…"), F::Body.font(), t.text2); }
            }
            ui.add_space(14.0);
        }
        ui.vertical_centered(|ui| {
            let top = ui.cursor().top();
            avatar_photo(ui, &mut self.icons, t, &v.name, 96.0, false, None, None, v.photo);
            let ar = Rect::from_center_size(pos2(ui.max_rect().center().x, top + 48.0), Vec2::splat(96.0));
            if v.state == CallState::Connected && !v.ended { self.peer_muted_badge(ui, t, ar); }
            ui.add_space(14.0);
            ui.label(RichText::new(&v.name).font(F::Banner.semibold()).color(t.text1));
            ui.add_space(4.0);
            ui.label(RichText::new(v.status()).size(14.0).color(t.text2));
            ui.add_space(22.0);
            if v.ended { return; }
            let row = Rect::from_center_size(ui.cursor().center_top() + Vec2::new(0.0, 26.0), Vec2::new(4.0 * 48.0 + 3.0 * 20.0, 52.0));
            let mut r = ui.new_child(egui::UiBuilder::new().max_rect(row).layout(egui::Layout::left_to_right(egui::Align::Center)));
            r.spacing_mut().item_spacing.x = 20.0;
            let muted = self.call.muted;
            if round_fill(&mut r, &mut self.icons, if muted { "microphone-muted-regular" } else { "microphone-regular" }, if muted { t.badge } else { t.selected }, 48.0)
                .on_hover_text(self.mute_tip()).clicked() { a.mute = true }
            if round_fill(&mut r, &mut self.icons, "handset-down-slash-regular", t.badge, 48.0).on_hover_text(tr("Hang up")).clicked() { a.hang = true }
            let open = menu_is_open(&ctx, "call-devices");
            let dev = round_fill(&mut r, &mut self.icons, "speaker-regular", if open { t.accent } else { t.selected }, 48.0).on_hover_text(tr("Audio devices"));
            if dev.clicked() { menu_toggle(&ctx, "call-devices"); }
            if v.state == CallState::Connected {
                let sharing = self.call.sharing;
                if round_fill(&mut r, &mut self.icons, "share-screen-regular", if sharing { t.green } else { t.selected }, 48.0)
                    .on_hover_text(if sharing { tr("Stop sharing") } else { tr("Share content") }).clicked() { self.share_button(now); }
            }
            ui.allocate_rect(row, Sense::hover());
            ui.add_space(16.0);
            self.level_bar(ui, t, now, 220.0);
            // Volume of what we hear.
            let mut c = self.choice();
            let before = c.volume;
            ui.add_space(6.0);
            ui.add(egui::Slider::new(&mut c.volume, 0.0..=1.0).show_value(false));
            if c.volume != before { self.save_choice(c); }
            self.device_menu(&ctx, t, now, dev.rect);
        });
        a
    }

    /// Applies what the user pressed on the call surface.
    pub(crate) fn apply_call_actions(&mut self, a: CallActions) {
        if a.mute { self.toggle_mic_mute(); }
        if a.video { self.toggle_video(); }
        if a.answer { self.answer_call(); }
        if a.hang { self.hang_up(); }
    }

    /// Hosts the call surface in the main window (Areas over everything); call once per frame. A separate viewport would
    /// call `call_view` / `incoming_toast_ui` / `call_card_ui` / `apply_call_actions` from its own CentralPanel instead.
    pub(crate) fn call_overlay(&mut self, ctx: &egui::Context, t: &Th, now: f64) {
        // Separate OS windows (call window, calling dock, incoming toast); the in-window overlay below stays as the fallback
        // (setting "call_separate_windows" = false, or a backend without multi-viewport support).
        self.sample_call_hook(ctx, now);
        self.meetcall_overlays(ctx, t, now); // scheduler dialog (opened from any page)
        if self.separate_call_windows(ctx) { self.call_windows(ctx, t, now); return; }
        let Some(v) = self.call_view(ctx, now) else { return };
        let mut actions = CallActions::default();
        if v.state == CallState::Incoming {
            actions = self.call_note(ctx, &v); // Wayland: the desktop notification too (deduped per ringing)
            egui::Area::new(egui::Id::new("incoming-call")).anchor(egui::Align2::RIGHT_TOP, [-20.0, 64.0]).order(egui::Order::Foreground)
                .show(ctx, |ui| { let a = self.incoming_toast_ui(ui, t, &v); actions.answer |= a.answer; actions.hang |= a.hang; actions.dismiss |= a.dismiss; });
        } else if self.inline_call_space().is_none() { // a call shown inside its conversation (WebCord) has no card
            egui::Area::new(egui::Id::new("call-card")).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).order(egui::Order::Foreground).show(ctx, |ui| {
                egui::Frame::default().fill(t.card).stroke(Stroke::new(1.0_f32, t.sep)).corner_radius(12.0).inner_margin(28)
                    .shadow(egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(140) })
                    .show(ui, |ui| actions = self.call_card_ui(ui, t, now, &v));
            });
        }
        self.apply_call_actions(actions);
    }
}

/// One frame of call data for the surface (host-independent).
pub(crate) struct CallView { pub state: CallState, pub name: String, pub email: String, pub secs: u64, pub ended: bool, pub photo: Option<egui::TextureId>,
    /// Connected, but the media is down for a while.
    pub reconnecting: bool }

impl CallView {
    /// The status line: `state_text`, or "Reconnecting…" while a connected call's media is down.
    pub(crate) fn status(&self) -> String {
        if self.reconnecting && self.state == CallState::Connected { tr("Reconnecting...").into() } else { state_text(&self.state, self.secs) }
    }
}
/// What the user pressed.
#[derive(Default)]
pub(crate) struct CallActions { pub hang: bool, pub answer: bool, pub mute: bool, pub message: bool, pub contact: bool, pub toggle_ring: bool, pub dismiss: bool,
    /// The video button: our camera on / off.
    pub video: bool,
    /// A quick reply was picked: decline, then send this text to the caller's 1:1 space.
    pub reply: Option<String> }

mod devices;
pub(crate) mod video;
pub(crate) mod voice; // microphone mute and deafen, one state for the self panel and the call windows

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejecting_or_a_cancelled_ring_opens_no_window() {
        assert!(ends_quietly(true, Some(&CallState::Incoming)), "I declined / the caller cancelled / taken elsewhere");
        assert!(ends_quietly(true, None));
        assert!(!ends_quietly(true, Some(&CallState::Connected)), "an answered call shows its end");
        assert!(!ends_quietly(true, Some(&CallState::Connecting)));
        assert!(!ends_quietly(false, Some(&CallState::Ringing)), "my outgoing call the other side declined still says so");
    }

    #[test]
    fn an_answered_call_stays_connecting_until_the_cloud_answers() {
        assert_eq!(answering_state(true, CallState::Incoming), (CallState::Connecting, true), "the repeated ringing state doesn't bring the toast back");
        assert_eq!(answering_state(true, CallState::Connecting), (CallState::Connecting, false));
        assert_eq!(answering_state(true, CallState::Ended("left".into())), (CallState::Ended("left".into()), false), "the caller gave up meanwhile");
        assert_eq!(answering_state(false, CallState::Incoming), (CallState::Incoming, false), "not answered: it rings");
        // the click itself: no ring any more ("Connecting..." is no ringing state)
        assert_eq!(ring_kind(true, false, false, false, false, Some(&CallState::Connecting)), 0);
        assert_eq!(state_text(&CallState::Connecting, 0), tr("Connecting..."));
    }

    #[test]
    fn dnd_quiet_hours_and_ignore_silence_only_the_incoming_ring() {
        let inc = Some(&CallState::Incoming);
        assert_eq!(ring_kind(true, false, false, false, false, inc), 1, "a normal incoming call rings");
        assert_eq!(ring_kind(true, false, false, false, true, inc), 0, "Do not disturb / quiet hours: no ringtone");
        assert_eq!(ring_kind(true, false, false, true, false, inc), 0, "Ignore call stops the local ring");
        assert_eq!(ring_kind(true, false, true, false, false, inc), 0, "the toast's bell");
        assert_eq!(ring_kind(true, false, false, false, true, Some(&CallState::Ringing)), 2, "my own outgoing ringback still plays under DND");
        assert_eq!(ring_kind(false, false, false, false, false, inc), 0);
        assert_eq!(ring_kind(true, true, false, false, false, inc), 0, "--sample makes no sound");
        assert_eq!(ring_kind(true, false, false, false, false, Some(&CallState::Connected)), 0);
    }

    #[test]
    fn block_list_matches_email_or_phone_number() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_blocked(&l(&["Spam@Example.com"]), "spam@example.com"));
        assert!(!is_blocked(&l(&["spam@example.com"]), "spammer@example.com"));
        assert!(is_blocked(&l(&["+41 44 123 45 67"]), "+41441234567@example.com"));
        assert!(!is_blocked(&l(&["+41 44 123 45 67"]), "max.muster@example.com"), "a number never matches a name address");
        assert!(!is_blocked(&l(&["12"]), "12@example.com"), "too short to be a number");
        assert!(!is_blocked(&l(&["", "  "]), "a@example.com"));
        assert!(!is_blocked(&l(&["a@example.com"]), ""), "an unknown caller is not blocked");
    }

    #[test]
    fn quick_reply_goes_to_the_existing_direct_space() {
        let p = |e: &str| Person { email: e.into(), ..Default::default() };
        let spaces = vec![
            Space { id: "group".into(), direct: false, participants: vec![p("me@example.com"), p("max@example.com"), p("eva@example.com")], ..Default::default() },
            Space { id: "dm".into(), direct: true, participants: vec![p("me@example.com"), p("Max@Example.com")], ..Default::default() },
        ];
        assert_eq!(direct_space_with(&spaces, "max@example.com").as_deref(), Some("dm"));
        assert_eq!(direct_space_with(&spaces, "eva@example.com"), None, "no 1:1 yet: a new one is created");
        assert_eq!(direct_space_with(&spaces, ""), None);
    }
}
