//! webrtc-rs' own log lines about DTLS (handshake flights, retransmissions, records it discards: duplicates, broken
//! fragments, decrypt failures) and its packet demultiplexer, in the call log. They are the only view into why a media
//! line's DTLS handshake stalls (webrtc-rs keeps resending while the server's flight was taken but not used).
//! Other webrtc-rs crates only with warnings. At most `PER_MINUTE` lines a minute; IPv4 addresses are masked.
//! The warnings webrtc-rs gives while a call's media is closed (closed SRTP sessions, the closed ICE agent) are normal
//! teardown: they stay in the call log but go to telemetry as debug (`teardown`).
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PER_MINUTE: u32 = 600;
/// How long after a call's media close started its webrtc-rs lines count as teardown.
const TEARDOWN_WINDOW: Duration = Duration::from_secs(15);

/// When the last call's media close started (`closing`).
static CLOSE_STARTED: Mutex<Option<Instant>> = Mutex::new(None);

/// A call's media is being closed: what webrtc-rs says about closed sessions / agents from now on is teardown.
pub fn closing() { if let Ok(mut t) = CLOSE_STARTED.lock() { *t = Some(Instant::now()); } }

/// Whether a webrtc-rs line is normal teardown ("Failed to accept RTP/RTCP SessionSRTP has been closed", "Failed to close
/// candidate …: the agent is closed"): it talks about something closed, and a close started less than `TEARDOWN_WINDOW`
/// before (`since`). Such lines are sent to telemetry as debug, not as warnings; mid-call they stay warnings.
pub fn teardown(msg: &str, since: Option<Duration>) -> bool {
    since.is_some_and(|d| d < TEARDOWN_WINDOW) && msg.to_lowercase().contains("close")
}

struct Forward { window: Mutex<(Instant, u32)> }

/// What is forwarded: everything of DTLS, the demultiplexer from debug on, the rest of webrtc-rs from warnings on.
fn wanted(target: &str, level: Level) -> bool {
    if target.starts_with("dtls") { return true; }
    if target.starts_with("webrtc::mux") || target.starts_with("webrtc::dtls_transport") { return level <= Level::Debug; }
    (target.starts_with("webrtc") || target.starts_with("interceptor") || target.starts_with("srtp")) && level <= Level::Warn
}

impl Log for Forward {
    fn enabled(&self, m: &Metadata) -> bool { wanted(m.target(), m.level()) }
    fn log(&self, r: &Record) {
        if !wanted(r.target(), r.level()) { return; }
        let Ok(mut w) = self.window.lock() else { return };
        if w.0.elapsed() >= Duration::from_secs(60) { *w = (Instant::now(), 0); }
        w.1 += 1;
        if w.1 > PER_MINUTE { return; }
        drop(w);
        let msg = r.args().to_string();
        let line = format!("call: webrtc {} {}: {}", r.level(), r.target(), mask_ips(&msg));
        // Teardown noise stays in the call log but reaches telemetry only as debug.
        let since = CLOSE_STARTED.lock().ok().and_then(|t| t.map(|t| t.elapsed()));
        if teardown(&msg, since) { super::dbg_verbose(&line) } else { super::dbg_conn(&line) }
    }
    fn flush(&self) {}
}

/// The text with every dotted IPv4 address replaced by `x.x.x.x` (a port after it stays).
pub fn mask_ips(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (String::with_capacity(s.len()), 0);
    while i < b.len() {
        // a run of digits and dots starting here, not glued to a preceding digit
        let start = i;
        if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') { j += 1; }
            let run = &s[start..j];
            let parts: Vec<&str> = run.trim_end_matches('.').split('.').collect();
            if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3) {
                out.push_str("x.x.x.x");
                out.push_str(&run[run.trim_end_matches('.').len()..]);
                i = j;
                continue;
            }
            out.push_str(run);
            i = j;
            continue;
        }
        let c = s[i..].chars().next().unwrap_or(' ');
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// Installs the forwarding once (no other `log` backend is used by Webox).
pub fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        static F: std::sync::OnceLock<Forward> = std::sync::OnceLock::new();
        let f = F.get_or_init(|| Forward { window: Mutex::new((Instant::now(), 0)) });
        if log::set_logger(f).is_ok() { log::set_max_level(LevelFilter::Trace); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_forwarded() {
        assert!(wanted("dtls::handshaker", Level::Trace));
        assert!(wanted("webrtc::mux", Level::Debug) && !wanted("webrtc::mux", Level::Trace));
        assert!(wanted("webrtc_ice::agent", Level::Warn) && !wanted("webrtc_ice::agent", Level::Info));
        assert!(!wanted("ureq::response", Level::Error), "only webrtc-rs");
    }

    #[test]
    fn teardown_lines_are_only_debug_after_the_close() {
        let srtp = "Failed to accept RTP/RTCP SessionSRTP has been closed";
        let ice = "[controlling]: Failed to close candidate udp4 host 192.0.2.10:50000: the agent is closed";
        let just = Some(Duration::from_millis(200));
        assert!(teardown(srtp, just) && teardown(ice, just));
        assert!(!teardown(srtp, None) && !teardown(ice, None), "mid-call (no close yet) they stay warnings");
        assert!(!teardown(srtp, Some(Duration::from_secs(60))), "a close long ago does not cover a later call");
        assert!(!teardown("Failed to handle DTLS record: bad mac", just), "only lines about something closed");
        // What telemetry would have made of them without the bridge's demotion.
        use crate::platform::telemetry::{classify, Lvl};
        assert_eq!(classify(&format!("call: webrtc WARN webrtc_srtp::session: {srtp}")), Lvl::Warn);
    }

    #[test]
    fn addresses_are_masked() {
        assert_eq!(mask_ips("from 192.0.2.10:5004 to 10.0.0.1."), "from x.x.x.x:5004 to x.x.x.x.");
        assert_eq!(mask_ips("seq 1.2 epoch 0, v1.2.3.4"), "seq 1.2 epoch 0, v1.2.3.4");
    }
}
