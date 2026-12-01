//! A socket that is up (pings answered, presence arriving) can still miss chat events. The conversations are caught up on
//! a timer, like the official client, and on window focus:
//!
//! * Every `period` (40 min + rand(0, 10) min: the official P*60000 + rand(0, P/4*60000) with P = 40, seen 32–49 min apart in
//!   its logs), and when the window gains focus at most every `FOCUS_GAP` (a deliberate Webox deviation: the official client
//!   has no focus trigger), every `BACKGROUND_EVERY` while the window has no focus (Webox: a deaf socket would otherwise
//!   hold back toasts and unread badges for up to 50 min), only while the job queue is empty (a delivered activity may still wait there),
//!   `GET /conversations/catchup?sinceDate=` lists the conversations changed since the last check.
//! * A known conversation whose `lastReadableActivityDate` is newer than anything the socket delivered for it, and older
//!   than `SETTLE_MS` (an event still on its way is not a miss), was missed: `Session::catchup` loads the changed
//!   conversations, so the messages show without switching chats. The deaf socket reconnects too (no device-registration
//!   PUT), at most every `RECONNECT_GAP`, and catches up again once the new one is online (cloud/mercury.rs `reconnect`).
//!   A miss again within `RECONNECT_GAP` of that reconnect means a plain reconnect did not help: the device registration is
//!   refreshed first and the socket reconnects on its answer, like a restart (at most every `RECONNECT_GAP` too).
//! * The service's clock (`responseTimestamp`, else the `Date` header) gives the next `sinceDate` and the settle reference,
//!   never the local one.
//!
//! After a socket reconnect the catch-up runs once the socket is online again (cloud/mercury.rs, `Job::Catchup`).
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// A focus catch-up waits until the last check is at least this old (Webox deviation, see above).
pub const FOCUS_GAP: Duration = Duration::from_secs(5 * 60);
/// Without window focus the check runs at least this often (Webox deviation, see above).
pub const BACKGROUND_EVERY: Duration = Duration::from_secs(5 * 60);
/// A miss reconnects the socket at most this often.
pub const RECONNECT_GAP: Duration = Duration::from_secs(30 * 60);
/// A message younger than this may still be on its way over the socket: not counted as missed (ms).
pub const SETTLE_MS: i64 = 15_000;
/// Each check reaches back this far before the previous one, so a message skipped as too young is seen again (ms).
const OVERLAP_MS: i64 = 60_000;

/// The time to the next check: 40 min + rand(0, 10) min. `r`: random in 0..1.
pub(super) fn period(r: f64) -> Duration { Duration::from_secs(40 * 60) + Duration::from_secs(10 * 60).mul_f64(r.clamp(0.0, 1.0)) }

/// Set by the UI when the main window gains focus; taken by the job loop.
static FOCUSED: AtomicBool = AtomicBool::new(false);
/// Called by the UI when the main window gains focus.
pub fn note_focus() { FOCUSED.store(true, Ordering::Relaxed); }
/// Whether the main window has focus, set by the UI every frame.
static HAS_FOCUS: AtomicBool = AtomicBool::new(true);
pub fn set_has_focus(on: bool) { HAS_FOCUS.store(on, Ordering::Relaxed); }

/// What a confirmed miss does.
#[derive(Debug, PartialEq)]
pub(super) enum Fix {
    /// Reconnect the socket (no device-registration PUT).
    Reconnect,
    /// A plain reconnect did not help: refresh the device registration, then reconnect.
    Reregister,
    /// Both ran within `RECONNECT_GAP`: catch up only.
    CatchUp,
}

/// The check's clock.
pub(super) struct Watch {
    next: Instant,
    last: Instant,
    reconnected: Option<Instant>,
    reregistered: Option<Instant>,
    /// The next check's `sinceDate` (Unix ms, the service's clock).
    since_ms: i64,
}

impl Watch {
    /// `server_ms`: the service's clock at sign-in.
    pub(super) fn new(now: Instant, server_ms: i64, r: f64) -> Self { Watch { next: now + period(r), last: now, reconnected: None, reregistered: None, since_ms: server_ms - OVERLAP_MS } }

    /// The timer ran out, the window gained focus (`gained`) and the last check is at least `FOCUS_GAP` old, or the window
    /// has no focus (`!has_focus`) and the last check is at least `BACKGROUND_EVERY` old.
    pub(super) fn due(&self, now: Instant, gained: bool, has_focus: bool) -> bool {
        let age = now.saturating_duration_since(self.last);
        now >= self.next || (gained && age >= FOCUS_GAP) || (!has_focus && age >= BACKGROUND_EVERY)
    }

    /// What a confirmed miss at `now` does: a plain reconnect when none ran in the last `RECONNECT_GAP`; a miss again
    /// within it means the reconnect did not help, so the device registration is refreshed (at most every `RECONNECT_GAP`).
    fn on_miss(&mut self, now: Instant) -> Fix {
        let recent = |t: Option<Instant>| t.is_some_and(|t| now.saturating_duration_since(t) < RECONNECT_GAP);
        let fix = if !recent(self.reconnected) { Fix::Reconnect } else if !recent(self.reregistered) { Fix::Reregister } else { return Fix::CatchUp };
        if fix == Fix::Reregister { self.reregistered = Some(now); }
        self.reconnected = Some(now);
        fix
    }

    /// A check's answer (`v`; `date_ms`: its `Date` header) against what this session knows. Moves `sinceDate` to the
    /// service's time and returns the `sinceDate` to catch up from when the socket missed something, plus the counts logged.
    fn answered(&mut self, v: &Value, date_ms: i64, known: impl Fn(&str) -> Option<i64>) -> (Option<i64>, usize, usize) {
        let items = v["items"].as_array().map_or(&[][..], |a| a.as_slice());
        let server_ms = v["responseTimestamp"].as_i64().or_else(|| v["responseTimestamp"].as_str().map(people::iso_ms))
            .filter(|t| *t > 0).unwrap_or(date_ms);
        if server_ms <= 0 { return (None, items.len(), 0) } // no service time: judged by the next check, from the same point
        let since = std::mem::replace(&mut self.since_ms, server_ms - OVERLAP_MS);
        let lost = missed(items, known, server_ms).len();
        ((lost > 0).then_some(since), items.len(), lost)
    }
}

/// The conversations of a catch-up answer whose newest message the socket never delivered. `known(id)`: the newest
/// message time this session knows for the conversation (Unix ms), `None` for one not in the list (it is left alone).
pub(super) fn missed(items: &[Value], known: impl Fn(&str) -> Option<i64>, server_ms: i64) -> Vec<String> {
    items.iter().filter_map(|c| {
        let (id, last) = (st(c, "id"), people::iso_ms(&st(c, "lastReadableActivityDate")));
        if id.is_empty() || last == 0 || last > server_ms - SETTLE_MS { return None }
        known(&id).is_some_and(|k| last > k).then_some(id)
    }).collect()
}

impl Session {
    /// The socket delivered an activity of `space`.
    pub(super) fn note_heard(&mut self, space: &str, a: &Value) {
        let p = st(a, "published");
        if space.is_empty() || p.is_empty() { return }
        let e = self.live.heard.entry(space.to_string()).or_default();
        if p > *e { *e = p; }
    }

    /// The newest message time known for `space` (Unix ms): the list's, or the newest activity the socket delivered.
    fn known_last(&self, space: &str) -> Option<i64> {
        let sp = self.spaces.get(space)?;
        let heard = self.live.heard.get(space).map_or(0, |p| people::iso_ms(p));
        Some(people::iso_ms(&sp.last).max(heard))
    }

    /// Called by the job loop when its queue is empty: checks when due and catches up on a miss (`gen`: this session).
    pub(super) fn chat_watch(&mut self, w: &mut Watch, gen: u64) {
        let (now, focused, has_focus) = (Instant::now(), FOCUSED.swap(false, Ordering::Relaxed), HAS_FOCUS.load(Ordering::Relaxed));
        if !w.due(now, focused, has_focus) { return }
        let why = if now >= w.next { "timer" } else if focused { "focus" } else { "background" };
        if now >= w.next { w.next = now + period(backoff::jitter()); }
        w.last = now;
        let v = match self.http("GET", &self.url("conversation", &activities::catchup_query(w.since_ms)), None) {
            Ok(v) => v,
            Err(e) => { dbg_conn(&format!("chat watch: catch-up failed ({})", http_status(&e).map_or("transport".into(), |c| c.to_string()))); return }
        };
        let (lost, changed, n) = w.answered(&v, session::server_date_ms(), |id| self.known_last(id));
        dbg_conn(&format!("chat watch ({}): {changed} changed, {n} missed by the socket", why));
        let Some(since) = lost else { return };
        // Webox: reconnect on a confirmed miss (official reconnects on stuck sockets, never re-registers); a miss that repeats
        // after a plain reconnect refreshes the device registration first, like a restart.
        match w.on_miss(now) {
            Fix::Reconnect => super::mercury::reconnect(gen, since, None),
            Fix::Reregister => {
                dbg_conn("chat watch: missed again after a reconnect, refreshing the device registration");
                let ws = self.reregister(gen).and_then(|v| session::socket_of(&v).ok());
                if session_current(gen) { super::mercury::reconnect(gen, since, ws); }
            }
            Fix::CatchUp => dbg_conn("chat watch: socket reconnected and device refreshed less than 30 min ago, catching up only"),
        }
        if let Err(e) = self.catchup(since) {
            dbg_conn(&format!("chat watch: loading the missed chats failed: {}", e.chars().take(80).collect::<String>()));
            w.since_ms = since; // the next check sees the miss again
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: i64 = 1_800_000_000_000; // 2027-01-15T08:00:00Z

    fn conv(id: &str, last: &str) -> Value { json!({"id": id, "lastReadableActivityDate": last}) }

    #[test]
    fn a_message_the_socket_never_delivered_is_missed() {
        let items = [
            conv("missed", "2027-01-15T07:55:00.000Z"),
            conv("delivered", "2027-01-15T07:56:00.000Z"),
            conv("too-young", "2027-01-15T07:59:50.000Z"), // may still be on its way
            conv("not-listed", "2027-01-15T07:55:00.000Z"),
            json!({"id": "undated"}),
        ];
        let known = |id: &str| match id {
            "missed" => Some(people::iso_ms("2027-01-15T07:50:00.000Z")),
            "delivered" => Some(people::iso_ms("2027-01-15T07:56:00.000Z")),
            "too-young" | "undated" => Some(0),
            _ => None,
        };
        assert_eq!(missed(&items, known, NOW), ["missed"]);
    }

    #[test]
    fn every_40_to_50_minutes_and_nothing_else_triggers_it() {
        assert_eq!(period(0.0), Duration::from_secs(40 * 60));
        assert_eq!(period(1.0), Duration::from_secs(50 * 60));
        let t0 = Instant::now();
        let w = Watch::new(t0, NOW, 0.5);
        assert_eq!(w.since_ms, NOW - OVERLAP_MS);
        assert!(!w.due(t0 + Duration::from_secs(44 * 60), false, true), "with focus nothing else triggers it early");
        assert!(w.due(t0 + Duration::from_secs(45 * 60), false, true));
    }

    #[test]
    fn focus_catches_up_at_most_every_five_minutes() {
        let t0 = Instant::now();
        let mut w = Watch::new(t0, NOW, 0.0);
        assert!(!w.due(t0 + Duration::from_secs(299), true, true), "the last check is younger than 5 min");
        assert!(w.due(t0 + FOCUS_GAP, true, true));
        assert!(!w.due(t0 + FOCUS_GAP, false, true), "focused, no focus change: only the timer");
        w.last = t0 + Duration::from_secs(600); // a focus check ran
        assert!(!w.due(t0 + Duration::from_secs(700), true, true));
        assert!(w.due(t0 + Duration::from_secs(900), true, true));
    }

    #[test]
    fn without_focus_it_checks_every_five_minutes() {
        let t0 = Instant::now();
        let mut w = Watch::new(t0, NOW, 0.0);
        assert!(!w.due(t0 + Duration::from_secs(299), false, false));
        assert!(w.due(t0 + BACKGROUND_EVERY, false, false), "no toast held back for 40 min");
        assert!(!w.due(t0 + BACKGROUND_EVERY, false, true), "with focus: the 40 min timer");
        w.last = t0 + BACKGROUND_EVERY;
        assert!(!w.due(t0 + BACKGROUND_EVERY + Duration::from_secs(60), false, false));
        assert!(w.due(t0 + BACKGROUND_EVERY * 2, false, false));
    }

    #[test]
    fn a_miss_reconnects_and_a_repeated_miss_refreshes_the_device() {
        let t0 = Instant::now();
        let m = |s: u64| t0 + Duration::from_secs(s * 60);
        let mut w = Watch::new(t0, NOW, 0.0);
        assert_eq!(w.on_miss(m(0)), Fix::Reconnect);
        assert_eq!(w.on_miss(m(5)), Fix::Reregister, "the plain reconnect did not help");
        assert_eq!(w.on_miss(m(10)), Fix::CatchUp, "both ran within 30 min");
        assert_eq!(w.on_miss(m(34)), Fix::CatchUp);
        assert_eq!(w.on_miss(m(35)), Fix::Reconnect, "30 min after the last reconnect");
        assert_eq!(w.on_miss(m(70)), Fix::Reconnect, "a miss long after: a plain reconnect again");
        assert_eq!(w.on_miss(m(75)), Fix::Reregister);
    }

    #[test]
    fn a_miss_catches_up_from_the_previous_since_and_the_service_clock_moves_it() {
        let mut w = Watch::new(Instant::now(), NOW, 0.0);
        let known = |_: &str| Some(people::iso_ms("2027-01-15T07:50:00.000Z"));
        // The service's clock is behind the local one: the settle reference is the service's, so this message is too young.
        let answer = |ts: Value| json!({"responseTimestamp": ts, "items": [conv("c", "2027-01-15T08:09:50.000Z")]});
        let server = NOW + 600_000;
        assert_eq!(w.answered(&answer(json!(server)), 0, known), (None, 1, 0));
        assert_eq!(w.since_ms, server - OVERLAP_MS, "the next sinceDate is the service's time");
        // Later the same message counts as missed: the catch-up starts from the previous sinceDate.
        let later = server + 60_000;
        assert_eq!(w.answered(&answer(json!(later)), 0, known), (Some(server - OVERLAP_MS), 1, 1));
        assert_eq!(w.since_ms, later - OVERLAP_MS);
        // Without `responseTimestamp` the Date header counts; without either the point stays and nothing is judged.
        assert_eq!(w.answered(&json!({"items": []}), later + 1000, known), (None, 0, 0));
        assert_eq!(w.since_ms, later + 1000 - OVERLAP_MS);
        assert_eq!(w.answered(&json!({"items": [conv("c", "2027-01-15T08:00:00.000Z")]}), 0, known), (None, 1, 0));
        assert_eq!(w.since_ms, later + 1000 - OVERLAP_MS);
    }

    #[test]
    fn device_refresh_every_20_to_24_hours_retry_in_30_to_90_minutes() {
        use super::super::session::refresh_wait;
        assert_eq!(refresh_wait(true, 0.0), Duration::from_secs(20 * 3600));
        assert_eq!(refresh_wait(true, 1.0), Duration::from_secs(24 * 3600));
        assert_eq!(refresh_wait(false, 0.0), Duration::from_secs(30 * 60));
        assert_eq!(refresh_wait(false, 1.0), Duration::from_secs(90 * 60));
        for r in [0.0, 0.3, 0.99] { assert!(refresh_wait(false, r) < refresh_wait(true, 0.0)); }
    }

    #[test]
    fn the_newest_delivered_activity_counts() {
        let (mut s, _rx) = super::super::live_list::tests::session();
        s.spaces.insert("c".into(), Space { id: "c".into(), last: "2027-01-15T07:50:00.000Z".into(), ..Default::default() });
        assert_eq!(s.known_last("c"), Some(people::iso_ms("2027-01-15T07:50:00.000Z")));
        s.note_heard("c", &json!({"published": "2027-01-15T07:56:00.000Z"}));
        s.note_heard("c", &json!({"published": "2027-01-15T07:52:00.000Z"})); // older: kept the newest
        assert_eq!(s.known_last("c"), Some(people::iso_ms("2027-01-15T07:56:00.000Z")));
        assert_eq!(s.known_last("unknown"), None);
    }
}
