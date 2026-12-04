//! webrtc-rs' own log lines about DTLS (handshake flights, retransmissions, records it discards: duplicates, broken
//! fragments, decrypt failures) and its packet demultiplexer, in the call log. They are the only view into why a media
//! line's DTLS handshake stalls (webrtc-rs keeps resending while the server's flight was taken but not used).
//! Other webrtc-rs crates only with warnings. At most `PER_MINUTE` lines a minute; IPv4 addresses are masked.
use log::{Level, LevelFilter, Log, Metadata, Record};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PER_MINUTE: u32 = 600;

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
        super::dbg_conn(&format!("call: webrtc {} {}: {}", r.level(), r.target(), mask_ips(&r.args().to_string())));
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
    fn addresses_are_masked() {
        assert_eq!(mask_ips("from 192.0.2.10:5004 to 10.0.0.1."), "from x.x.x.x:5004 to x.x.x.x.");
        assert_eq!(mask_ips("seq 1.2 epoch 0, v1.2.3.4"), "seq 1.2 epoch 0, v1.2.3.4");
    }
}
