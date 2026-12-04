//! The ICE socket of one of the call's connections, owned here instead of by webrtc-ice: UDP, bound only to the given
//! local address, shared by the connection's candidates through webrtc-ice's UDP mux.
//!
//! Why: on Windows a datagram answered with ICMP "port unreachable" (a media server port that is closed or rejected by a
//! firewall, e.g. one of the server's two ports) makes the next `recv_from` fail with WSAECONNRESET. webrtc-ice (0.14
//! and 0.17) then stops reading that socket for good, so ICE never completes even though the other port works. Here
//! such reads are skipped.
//!
//! It also keeps one datagram of webrtc-dtls 0.13 off the wire (`spurious_alert`). The Webex media server sends its
//! handshake flight (ServerHello, a 4 KB Certificate in fragments, ServerKeyExchange, CertificateRequest, ServerHelloDone)
//! as five datagrams back to back. When the first one to arrive is not the ServerHello (UDP reorders them now and then),
//! webrtc-dtls' first flight finds neither ServerHello nor HelloVerifyRequest yet and answers with a fatal
//! `internal_error` alert, then goes on with the handshake as if nothing happened once the ServerHello is there. The
//! server takes the alert as the end of that line's DTLS: it never answers our next flight, and the call is released
//! about 10 s later (MEDIA_RELEASED). Without the alert the handshake completes.
use std::future::Future;
use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use webrtc::ice::udp_mux::{UDPMuxDefault, UDPMuxParams};
use webrtc::ice::udp_network::UDPNetwork;
use webrtc::util::{Conn, Error};

type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, Error>> + Send + 'a>>;

pub struct IceSocket { sock: tokio::net::UdpSocket, errs: Errs, dtls: Arc<DtlsCount> }

/// DTLS records (first byte 20..=63, RFC 7983) sent to / received from each remote port of one connection's socket: shows a
/// handshake that stalls, and which of the server's ports it went to.
/// Each DTLS datagram of the first `RECORD_LOG` after the first one is also described in the call log (`records`),
/// named `name` (the line).
#[derive(Debug, Default)]
pub struct DtlsCount(std::sync::Mutex<Vec<(u16, u32, u32)>>, pub &'static str, std::sync::OnceLock<std::time::Instant>);

/// How long a connection's DTLS datagrams are described in the call log: the handshake, and its retransmissions.
const RECORD_LOG: std::time::Duration = std::time::Duration::from_secs(5);

/// A datagram that is nothing but a plaintext (epoch 0, before any keys) fatal `internal_error` alert: what webrtc-dtls
/// 0.13 sends when the server's handshake datagrams arrive out of order (see the module docs). It is not sent.
pub fn spurious_alert(b: &[u8]) -> bool {
    b.len() == 15 && b[0] == 21 && b[3..5] == [0, 0] && b[11..13] == [0, 2] && b[13] == 2 && b[14] == 80
}

impl DtlsCount {
    pub fn new(name: &'static str) -> DtlsCount { DtlsCount(Default::default(), name, Default::default()) }

    fn dropped_alert(&self) {
        super::dbg_conn(&format!("call: {} dtls: webrtc-dtls' internal_error alert to the server dropped (its handshake goes on)", if self.1.is_empty() { "?" } else { self.1 }));
    }

    fn add(&self, b: &[u8], port: u16, out: bool) {
        if !b.first().is_some_and(|x| (20..=63).contains(x)) { return; }
        let t0 = *self.2.get_or_init(std::time::Instant::now);
        if !self.1.is_empty() && t0.elapsed() < RECORD_LOG {
            super::dbg_conn(&format!("call: {} dtls {} :{port} at {} ms: {}", self.1, if out { "out" } else { "in" }, t0.elapsed().as_millis(), records(b)));
        }
        let Ok(mut v) = self.0.lock() else { return };
        let e = match v.iter_mut().position(|e| e.0 == port) { Some(i) => &mut v[i], None => { if v.len() >= 8 { return; } v.push((port, 0, 0)); v.last_mut().unwrap() } };
        if out { e.1 += 1 } else { e.2 += 1 }
    }
    /// e.g. `:5004 out 3 in 2`, every remote port, in order of first use.
    pub fn text(&self) -> String {
        let v = self.0.lock().map(|v| v.clone()).unwrap_or_default();
        if v.is_empty() { return "none".into(); }
        v.iter().map(|(p, o, i)| format!(":{p} out {o} in {i}")).collect::<Vec<_>>().join(", ")
    }
}

/// The read errors in a row and when one was last logged (at most once a second).
#[derive(Default)]
struct Errs { row: AtomicU32, logged: std::sync::Mutex<Option<std::time::Instant>>, since: std::sync::Mutex<Option<std::time::Instant>> }

/// A read error is logged at most this often (the call log is always on).
const ERR_LOG_EVERY: std::time::Duration = std::time::Duration::from_secs(10);
/// Errors in a row for this long (the network is gone): the socket is read only once a second until a datagram arrives.
const ERR_BACKOFF_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

/// How long to wait before the next read after `row` errors in a row, for `for_` (10 ms after a few, 1 s after 30 s).
pub fn err_pause(row: u32, for_: std::time::Duration) -> Option<std::time::Duration> {
    if for_ >= ERR_BACKOFF_AFTER { Some(std::time::Duration::from_secs(1)) } else if row >= 5 { Some(std::time::Duration::from_millis(10)) } else { None }
}

/// A UDP mux on `ip` (an ephemeral port; the unspecified address = every interface). Needs a running tokio runtime.
/// `dtls` counts the DTLS records that pass.
pub fn mux(ip: IpAddr, dtls: Arc<DtlsCount>) -> std::io::Result<UDPNetwork> {
    let s = std::net::UdpSocket::bind(SocketAddr::new(ip, 0))?;
    s.set_nonblocking(true)?;
    let conn = IceSocket { sock: tokio::net::UdpSocket::from_std(s)?, errs: Errs::default(), dtls };
    Ok(UDPNetwork::Muxed(UDPMuxDefault::new(UDPMuxParams::new(conn))))
}

/// Whether a read error means the socket itself is gone; every other one (the ICMP reply a datagram leaves on Windows,
/// a network that went away for a moment, a full buffer) is read past: webrtc-ice never reads a socket again after an error.
fn transient(e: &std::io::Error) -> bool {
    const GONE: i32 = if cfg!(windows) { 10038 } else { 9 }; // WSAENOTSOCK / EBADF
    !matches!(e.kind(), ErrorKind::NotConnected | ErrorKind::BrokenPipe) && e.raw_os_error() != Some(GONE)
}

impl IceSocket {
    /// A packet arrived: the errors before it are over.
    fn ok(&self) {
        if self.errs.row.swap(0, Ordering::Relaxed) > 0 { if let Ok(mut s) = self.errs.since.lock() { *s = None; } }
    }

    /// A read error that is read past: logged at most every `ERR_LOG_EVERY` (the kind only); after a few in a row the next
    /// read waits 10 ms so a socket that keeps failing doesn't spin, and after `ERR_BACKOFF_AFTER` of nothing but errors
    /// (the network is gone) it waits 1 s. Reading never stops: webrtc-ice would never read the socket again, and the media
    /// could not recover once the network is back.
    async fn skip(&self, e: &std::io::Error) {
        let row = self.errs.row.fetch_add(1, Ordering::Relaxed) + 1;
        let now = std::time::Instant::now();
        let since = self.errs.since.lock().map(|mut s| *s.get_or_insert(now)).unwrap_or(now);
        let log = self.errs.logged.lock().map(|mut l| { let due = l.is_none_or(|t| now.duration_since(t) >= ERR_LOG_EVERY); if due { *l = Some(now); } due }).unwrap_or(false);
        if log { super::dbg_conn(&format!("call: ice socket read error skipped ({:?}, {} in a row for {} s)", e.kind(), row, now.duration_since(since).as_secs())); }
        if let Some(p) = err_pause(row, now.duration_since(since)) { tokio::time::sleep(p).await; }
    }
}

/// The DTLS records of a datagram for the call log, without key material or certificate contents: per record its content
/// type, epoch, sequence number and length; for a plaintext handshake record the message type, message_seq and fragment
/// (offset+length/total); a ServerHello's cipher suite and extension types; a CertificateRequest's certificate types and
/// signature algorithms; a plaintext alert's level and description. e.g. `[hs ServerHello m0 0+70/70 e0 r0 suite c02b ext ff01,b,17]`.
pub fn records(mut b: &[u8]) -> String {
    let mut out = vec![];
    while b.len() >= 13 {
        let (typ, epoch, seq, len) = (b[0], u16::from_be_bytes([b[3], b[4]]), u64::from_be_bytes([0, 0, b[5], b[6], b[7], b[8], b[9], b[10]]), u16::from_be_bytes([b[11], b[12]]) as usize);
        let body = &b[13..(13 + len).min(b.len())];
        let what = match (typ, epoch) {
            (20, _) => "ccs".to_string(),
            (21, 0) if body.len() >= 2 => format!("alert {}/{}", body[0], body[1]),
            (21, _) => "alert(enc)".into(),
            (22, 0) if body.len() >= 12 => {
                let n = |i: usize| ((body[i] as usize) << 16) | ((body[i + 1] as usize) << 8) | body[i + 2] as usize;
                let (mt, total, mseq, off, flen) = (body[0], n(1), u16::from_be_bytes([body[4], body[5]]), n(6), n(9));
                let name = match mt { 1 => "ClientHello", 2 => "ServerHello", 3 => "HelloVerifyRequest", 11 => "Certificate", 12 => "ServerKeyExchange",
                    13 => "CertificateRequest", 14 => "ServerHelloDone", 15 => "CertificateVerify", 16 => "ClientKeyExchange", 20 => "Finished", _ => "?" };
                let msg = &body[12..];
                let extra = match mt { 2 if off == 0 && flen == total => server_hello(msg), 13 if off == 0 && flen == total => cert_request(msg), _ => String::new() };
                format!("hs {name}({mt}) m{mseq} {off}+{flen}/{total}{extra}")
            }
            (22, _) => "hs(enc)".into(),
            (23, _) => "data".into(),
            _ => format!("type {typ}"),
        };
        out.push(format!("[{what} e{epoch} r{seq} len {len}]"));
        if 13 + len > b.len() { out.push("[truncated]".into()); break; }
        b = &b[13 + len..];
    }
    if !b.is_empty() { out.push(format!("[{} bytes left]", b.len())); }
    out.join(" ")
}

/// A ServerHello body's cipher suite and extension types (hex).
fn server_hello(m: &[u8]) -> String {
    let Some(&sid) = m.get(34) else { return String::new() };
    let at = 35 + sid as usize;
    let Some(s) = m.get(at..at + 2) else { return String::new() };
    let mut exts = vec![];
    let mut e = m.get(at + 5..).unwrap_or_default(); // suite (2), compression (1), extensions length (2)
    while e.len() >= 4 { let (t, l) = (u16::from_be_bytes([e[0], e[1]]), u16::from_be_bytes([e[2], e[3]]) as usize); exts.push(format!("{t:x}")); e = e.get(4 + l..).unwrap_or_default(); }
    format!(" suite {:02x}{:02x} ext {}", s[0], s[1], exts.join(","))
}

/// A CertificateRequest body's certificate types and signature algorithms (hex).
fn cert_request(m: &[u8]) -> String {
    let Some(&n) = m.first() else { return String::new() };
    let types: Vec<String> = m.get(1..1 + n as usize).unwrap_or_default().iter().map(|t| t.to_string()).collect();
    let at = 1 + n as usize;
    let Some(l) = m.get(at..at + 2).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize) else { return String::new() };
    let algs: Vec<String> = m.get(at + 2..at + 2 + l).unwrap_or_default().chunks(2).map(|c| c.iter().map(|x| format!("{x:02x}")).collect()).collect();
    format!(" types {} algs {}", types.join(","), algs.join(","))
}

// The trait is declared with async_trait; these are its expanded signatures.
impl Conn for IceSocket {
    fn connect<'a, 'b>(&'a self, addr: SocketAddr) -> Fut<'b, ()> where 'a: 'b, Self: 'b {
        Box::pin(async move { Ok(self.sock.connect(addr).await?) })
    }
    fn recv<'a, 'c, 'b>(&'a self, buf: &'c mut [u8]) -> Fut<'b, usize> where 'a: 'b, 'c: 'b, Self: 'b {
        Box::pin(async move { loop { match self.sock.recv(buf).await { Err(e) if transient(&e) => self.skip(&e).await, Ok(n) => { self.ok(); if let Ok(a) = self.sock.peer_addr() { self.dtls.add(&buf[..n], a.port(), false); } return Ok(n) } Err(e) => return Err(e.into()) } } })
    }
    fn recv_from<'a, 'c, 'b>(&'a self, buf: &'c mut [u8]) -> Fut<'b, (usize, SocketAddr)> where 'a: 'b, 'c: 'b, Self: 'b {
        Box::pin(async move { loop { match self.sock.recv_from(buf).await { Err(e) if transient(&e) => self.skip(&e).await, Ok((n, a)) => { self.ok(); self.dtls.add(&buf[..n], a.port(), false); return Ok((n, a)) } Err(e) => return Err(e.into()) } } })
    }
    fn send<'a, 'c, 'b>(&'a self, buf: &'c [u8]) -> Fut<'b, usize> where 'a: 'b, 'c: 'b, Self: 'b {
        Box::pin(async move {
            if spurious_alert(buf) { self.dtls.dropped_alert(); return Ok(buf.len()); }
            if let Ok(a) = self.sock.peer_addr() { self.dtls.add(buf, a.port(), true); }
            Ok(self.sock.send(buf).await?)
        })
    }
    fn send_to<'a, 'c, 'b>(&'a self, buf: &'c [u8], target: SocketAddr) -> Fut<'b, usize> where 'a: 'b, 'c: 'b, Self: 'b {
        Box::pin(async move {
            if spurious_alert(buf) { self.dtls.dropped_alert(); return Ok(buf.len()); }
            self.dtls.add(buf, target.port(), true);
            Ok(self.sock.send_to(buf, target).await?)
        })
    }
    fn local_addr(&self) -> Result<SocketAddr, Error> { Ok(self.sock.local_addr()?) }
    fn remote_addr(&self) -> Option<SocketAddr> { self.sock.peer_addr().ok() }
    fn close<'a, 'b>(&'a self) -> Fut<'b, ()> where 'a: 'b, Self: 'b { Box::pin(async { Ok(()) }) }
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) { self }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Two records in one datagram: a ServerHello (cipher suite, extensions) and a ServerHelloDone.
    #[test]
    fn dtls_records_are_described() {
        let mut body = vec![0xfe, 0xfd];
        body.extend([7u8; 32]); // random
        body.push(0); // session id
        body.extend([0xc0, 0x2b, 0]); // suite, compression
        body.extend([0, 9, 0xff, 1, 0, 1, 0, 0, 0x17, 0, 0]); // extensions: renegotiation_info (1 byte), extended_master_secret
        let hs = |mt: u8, seq: u16, body: &[u8]| {
            let n = body.len();
            let mut h = vec![mt, 0, 0, n as u8, 0, seq as u8, 0, 0, 0, 0, 0, n as u8];
            h.extend(body);
            h
        };
        let rec = |seq: u8, p: Vec<u8>| { let mut r = vec![22, 0xfe, 0xfd, 0, 0, 0, 0, 0, 0, 0, seq, 0, p.len() as u8]; r.extend(p); r };
        let mut d = rec(0, hs(2, 1, &body));
        d.extend(rec(1, hs(14, 2, &[])));
        let s = records(&d);
        assert!(s.starts_with("[hs ServerHello(2) m1 0+") && s.contains(" suite c02b ext ff01,17 e0 r0 len "), "{s}");
        assert!(s.ends_with("[hs ServerHelloDone(14) m2 0+0/0 e0 r1 len 12]"), "{s}");
        assert_eq!(records(&[20, 0xfe, 0xfd, 0, 0, 0, 0, 0, 0, 0, 5, 0, 1, 1]), "[ccs e0 r5 len 1]");
        assert_eq!(records(&[22, 0xfe, 0xfd, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 9, 9]), "[hs(enc) e1 r0 len 2]");
    }

    /// Only webrtc-dtls' plaintext fatal internal_error alert is kept off the wire; other alerts, encrypted ones and
    /// handshake records go out.
    #[test]
    fn only_the_spurious_alert_is_dropped() {
        let alert = |epoch: u8, level: u8, desc: u8| vec![21, 0xfe, 0xfd, 0, epoch, 0, 0, 0, 0, 0, 1, 0, 2, level, desc];
        assert!(spurious_alert(&alert(0, 2, 80)));
        assert!(!spurious_alert(&alert(1, 2, 80)), "an encrypted alert");
        assert!(!spurious_alert(&alert(0, 2, 40)), "handshake_failure goes out");
        assert!(!spurious_alert(&alert(0, 1, 0)), "close_notify goes out");
        let mut two = alert(0, 2, 80);
        two.extend(alert(0, 2, 80));
        assert!(!spurious_alert(&two), "only a datagram that is nothing but the alert");
        assert!(!spurious_alert(&[22, 0xfe, 0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 80]), "a handshake record");
    }

    #[test]
    fn dtls_records_are_counted_per_port() {
        let d = DtlsCount::default();
        d.add(&[22, 254, 253], 5004, true);
        d.add(&[22, 254, 253], 5004, true);
        d.add(&[22, 254, 253], 9000, false);
        d.add(&[0, 1], 5004, false); // STUN
        d.add(&[0x80, 111], 5004, false); // RTP
        assert_eq!(d.text(), ":5004 out 2 in 0, :9000 out 0 in 1");
    }

    #[test]
    fn read_errors_back_off_hard_after_30_s() {
        use std::time::Duration as D;
        assert_eq!(err_pause(1, D::from_secs(0)), None, "one error: read again at once");
        assert_eq!(err_pause(5, D::from_secs(1)), Some(D::from_millis(10)), "a few in a row: no spinning");
        assert_eq!(err_pause(5000, D::from_secs(30)), Some(D::from_secs(1)), "the network is gone: once a second");
    }

    #[test]
    fn only_a_gone_socket_ends_reading() {
        use std::io::Error as E;
        for k in [ErrorKind::ConnectionReset, ErrorKind::ConnectionRefused, ErrorKind::WouldBlock, ErrorKind::Other] { assert!(transient(&E::from(k)), "{k:?}"); }
        for k in [ErrorKind::NotConnected, ErrorKind::BrokenPipe] { assert!(!transient(&E::from(k)), "{k:?}"); }
        assert!(!transient(&E::from_raw_os_error(if cfg!(windows) { 10038 } else { 9 })));
    }
}
