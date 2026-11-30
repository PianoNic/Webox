//! A socket that is up (pings answered, presence arriving) can still stop delivering chat events: Webex then sends no
//! `conversation.activity` for minutes, and only a chat opened again or a restart shows the new messages. The ping / pong
//! check can't see this, so the conversations are checked on their own:
//!
//! * Every `EVERY` (whether the window has focus or not), and at once when the window gains focus (at most once per
//!   `FOCUS_GAP`; a focus check restarts the timer), `GET /conversations/catchup?sinceDate=` lists the conversations
//!   changed since the last check.
//! * A known conversation whose `lastReadableActivityDate` is newer than anything the socket delivered for it, and older
//!   than `SETTLE_MS` (an event still on its way is not a miss), was missed.
//! * A miss does what a restart did: the device registration is refreshed, a new socket replaces the old one, and the
//!   changed conversations are loaded (`Session::catchup`), so the messages show without switching chats.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// The check's period.
pub const EVERY: Duration = Duration::from_secs(5 * 60);
/// A focus change checks at once, unless the last check is younger than this.
pub const FOCUS_GAP: Duration = Duration::from_secs(30);
/// A message younger than this may still be on its way over the socket: not counted as missed (ms).
pub const SETTLE_MS: i64 = 15_000;
/// Each check reaches back this far before the previous one, so a message skipped as too young is seen again (ms).
const OVERLAP_MS: i64 = 60_000;

/// Set by the UI when the main window gains focus; taken by the job loop.
static FOCUSED: AtomicBool = AtomicBool::new(false);
/// Called by the UI when the main window gains focus.
pub fn note_focus() { FOCUSED.store(true, Ordering::Relaxed); }
fn take_focus() -> bool { FOCUSED.swap(false, Ordering::Relaxed) }

/// The check's clock.
pub(super) struct Watch {
    last: Instant,
    /// The next check's `sinceDate` (Unix ms).
    since_ms: i64,
}

impl Watch {
    pub(super) fn new(now: Instant, now_ms: i64) -> Self { Watch { last: now, since_ms: now_ms - OVERLAP_MS } }

    /// Whether a check is due: `EVERY` after the last one, or the window gained focus and the last one is at least
    /// `FOCUS_GAP` old.
    pub(super) fn due(&self, now: Instant, focused: bool) -> bool {
        let age = now.saturating_duration_since(self.last);
        age >= EVERY || (focused && age >= FOCUS_GAP)
    }

    /// A check ran at `now`. `answered`: the service answered, so the next one starts from here.
    fn ran(&mut self, now: Instant, now_ms: i64, answered: bool) {
        self.last = now;
        if answered { self.since_ms = now_ms - OVERLAP_MS; }
    }
}

/// The conversations of a catch-up answer whose newest message the socket never delivered. `known(id)`: the newest
/// message time this session knows for the conversation (Unix ms), `None` for one not in the list (it is left alone).
pub(super) fn missed(items: &[Value], known: impl Fn(&str) -> Option<i64>, now_ms: i64) -> Vec<String> {
    items.iter().filter_map(|c| {
        let (id, last) = (st(c, "id"), people::iso_ms(&st(c, "lastReadableActivityDate")));
        if id.is_empty() || last == 0 || last > now_ms - SETTLE_MS { return None }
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

    /// One turn of the job loop: checks when due (`gen`: this session, for the new socket).
    pub(super) fn chat_watch(&mut self, w: &mut Watch, gen: u64) {
        let (now, focused) = (Instant::now(), take_focus());
        if !w.due(now, focused) { return }
        let now_ms = start::keepalive_now();
        let since = w.since_ms;
        let v = match self.http("GET", &self.url("conversation", &activities::catchup_query(since)), None) {
            Ok(v) => v,
            Err(e) => {
                dbg_conn(&format!("chat watch: catch-up failed ({})", http_status(&e).map_or("transport".into(), |c| c.to_string())));
                w.ran(now, now_ms, false);
                return;
            }
        };
        w.ran(now, now_ms, true);
        let items = v["items"].as_array().map_or(&[][..], |a| a.as_slice());
        let lost = missed(items, |id| self.known_last(id), now_ms);
        let undated = items.iter().filter(|c| c["lastReadableActivityDate"].as_str().is_none()).count();
        dbg_conn(&format!("chat watch ({}): {} changed, {undated} without a date, {} missed by the socket",
            if focused { "focus" } else { "timer" }, items.len(), lost.len()));
        if lost.is_empty() { return }
        dbg_conn("chat watch: the socket missed chat events: refreshing the device and opening a new socket");
        if let Err(e) = self.reopen_socket(gen) {
            // The old socket stays; the next check starts from the same point, so it sees the miss again and retries.
            dbg_conn(&format!("chat watch: reconnect failed: {}", e.chars().take(80).collect::<String>()));
            w.since_ms = since;
            return;
        }
        if let Err(e) = self.catchup(since) { dbg_conn(&format!("chat watch: loading the missed chats failed: {}", e.chars().take(80).collect::<String>())); }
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
    fn every_five_minutes_and_on_focus_at_most_every_thirty_seconds() {
        let t0 = Instant::now();
        let mut w = Watch::new(t0, NOW);
        assert_eq!(w.since_ms, NOW - OVERLAP_MS);
        assert!(!w.due(t0 + Duration::from_secs(10), true), "focus right after a check: too soon");
        assert!(w.due(t0 + FOCUS_GAP, true), "focus after 30 s: at once");
        assert!(!w.due(t0 + Duration::from_secs(299), false));
        assert!(w.due(t0 + EVERY, false), "the timer runs without focus");
        // A focus check restarts the timer.
        let t1 = t0 + Duration::from_secs(120);
        w.ran(t1, NOW + 120_000, true);
        assert!(!w.due(t0 + EVERY, false));
        assert!(w.due(t1 + EVERY, false));
        assert_eq!(w.since_ms, NOW + 120_000 - OVERLAP_MS);
        // A failed check keeps the old start, so nothing between is skipped.
        w.ran(t1 + EVERY, NOW + 420_000, false);
        assert_eq!(w.since_ms, NOW + 120_000 - OVERLAP_MS);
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
