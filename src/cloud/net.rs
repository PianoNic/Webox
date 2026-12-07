//! Network changes and transient failures.
//!
//! What the official Windows client does (46.11, `spark-windows-desktop-ui.dll`, and its own logs in
//! `%LOCALAPPDATA%\CiscoSpark\Logs`):
//! * it watches the OS: `NotifyAddrChange` (IP Helper) and a poll of the "Internet connected state"
//!   (`PowerNetworkMonitor` / `NetworkConnectedEventMonitor`); the events `NetworkLost`, `NetworkRestored`,
//!   `LocalNetworkChanged` and `MercuryConnectionLost` / `MercuryConnectionRestored` go to every manager;
//! * `InternetConnectivityChecker` asks `https://reachable.webex.com`, and the `ConnectivityBannerStateMachine` (network +
//!   services state, with timeouts) shows the slim banner, never a dialog;
//! * `HttpRequestManager::clearSharedHTTPClients` drops the pooled HTTP clients, `BaseMercuryConnectionManager::onNetworkEvent`
//!   reconnects the socket, and the catch-up runs once it is back; a call's media reconnects on "network/restored" and
//!   "network/ip-address-changed" (cloud/locus `recovery_tick`).
//!
//! Webox:
//! * `start_monitor`: one thread. On Windows `NotifyAddrChange` wakes it; it also looks every `POLL` (a sleep, no busy loop).
//!   Each look asks the routing table which local address reaches the internet (`media::route_probe`: no packet is sent),
//!   for IPv4 and IPv6. Another address is a network change (`NET_EPOCH` and `POOL_EPOCH` go up), no address at all is
//!   offline (`offline()`, the banner's wording).
//! * `session_agent`: the session's ureq agent, built again whenever `POOL_EPOCH` changed, so no request reuses a keep-alive
//!   connection from before the change: such a connection is half-open (its local address may be gone) and a request on it
//!   fails ("connection reset") or hangs until its timeout. A request that meets a dead connection raises `POOL_EPOCH` too
//!   (`dead_connection`): the other connections in that pool are just as dead. The socket coming back after a drop does
//!   the same (`reset_pools`).
//! * cloud/mercury.rs reconnects at once (with jitter) when `NET_EPOCH` moves; the socket's catch-up loads what was missed
//!   and subscribes the presence of everyone again.
//! * `classify`: which failures are the network's (`Fail::transient`) and which prove the request never reached the service
//!   (`Fail::unsent`). The user's writes that failed unsent wait in `Pending` and go out in their order once the network is
//!   back (cloud/start.rs); an upload waits and starts over (cloud/files/). Only after `GIVE_UP` do they fail.
use std::collections::VecDeque;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a user's write (message, reaction, upload) waits for the network before it fails ("Failed", Retry).
pub const GIVE_UP: Duration = Duration::from_secs(120);
/// The first wait before a write that failed for the network is tried again; it doubles up to `RETRY_MAX`.
pub const RETRY_FIRST: Duration = Duration::from_secs(2);
pub const RETRY_MAX: Duration = Duration::from_secs(30);
/// The monitor's look without an OS notification: Windows notifies, so its look is only the safety net.
#[cfg(windows)]
const POLL: Duration = Duration::from_secs(15);
#[cfg(not(windows))]
const POLL: Duration = Duration::from_secs(3);
/// Address notifications come in bursts (DHCP, IPv6 addresses one after another): one look after the burst.
const SETTLE: Duration = Duration::from_millis(800);
/// A dead connection drops the pools at most this often (a burst of failures is one dead pool).
const DEAD_GAP: Duration = Duration::from_secs(5);

/// Why a request failed, as far as the network is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    /// DNS failed, the connection was refused or the network unreachable, the proxy didn't connect: nothing was sent.
    Offline,
    /// The TLS handshake failed (a captive portal, a middlebox): the request itself was not sent.
    Tls,
    /// An established connection broke (reset, closed, broken pipe): the request may or may not have arrived.
    Dropped,
    /// No answer in time: the request may or may not have arrived.
    Timeout,
    /// A 5xx answer (other than 503).
    Server(u16),
    /// 429 / 503: the service asks to wait.
    Throttled(u16),
    /// Any other answer, or a request that would fail the same way again (bad URL ...): not the network.
    Rejected(u16),
}

impl Fail {
    /// Worth waiting out: everything but a real refusal.
    pub fn transient(self) -> bool { !matches!(self, Fail::Rejected(_)) }
    /// The request never reached the service: sending it again can't make a duplicate.
    pub fn unsent(self) -> bool { matches!(self, Fail::Offline | Fail::Tls) }
    /// The connection the request went over is dead (a keep-alive connection from before a network change).
    pub fn dead_connection(self) -> bool { matches!(self, Fail::Dropped | Fail::Timeout) }
    fn tag(self) -> &'static str {
        match self { Fail::Offline => "offline", Fail::Tls => "tls", Fail::Dropped => "dropped", Fail::Timeout => "timeout", Fail::Server(_) | Fail::Throttled(_) | Fail::Rejected(_) => "status" }
    }
    fn from_tag(t: &str) -> Option<Fail> {
        Some(match t { "offline" => Fail::Offline, "tls" => Fail::Tls, "dropped" => Fail::Dropped, "timeout" => Fail::Timeout, _ => return None })
    }
}

/// The class of an HTTP status.
pub fn of_status(code: u16) -> Fail {
    match code { 429 | 503 => Fail::Throttled(code), 500..=599 => Fail::Server(code), c => Fail::Rejected(c) }
}

/// The class of a ureq error.
pub fn classify(e: &ureq::Error) -> Fail {
    use ureq::ErrorKind as K;
    match e {
        ureq::Error::Status(c, _) => of_status(*c),
        ureq::Error::Transport(t) => match t.kind() {
            K::Dns | K::ConnectionFailed | K::ProxyConnect => Fail::Offline,
            K::Io => io_class(std::error::Error::source(t).and_then(|s| s.downcast_ref::<std::io::Error>()), &t.to_string()),
            _ => Fail::Rejected(0),
        },
    }
}

fn io_class(io: Option<&std::io::Error>, text: &str) -> Fail {
    use std::io::ErrorKind as K;
    let Some(io) = io else { return Fail::Dropped };
    match io.kind() {
        K::TimedOut | K::WouldBlock => Fail::Timeout,
        K::ConnectionRefused | K::AddrNotAvailable | K::NetworkUnreachable | K::HostUnreachable | K::NetworkDown => Fail::Offline,
        // rustls reports a failed handshake as invalid data; the request bytes come only after the handshake
        K::InvalidData if ["certificate", "handshake", "HandshakeFailure"].iter().any(|w| text.contains(w) || io.to_string().contains(w)) => Fail::Tls,
        _ => Fail::Dropped,
    }
}

/// `Session::http`'s error text for a transport failure: "<method> <url> → net:<class> <error>". The class survives the
/// String the job loop carries (`class_of`); `start::http_status` finds no number there, as before ("transport").
pub fn transport_error(method: &str, url: &str, f: Fail, e: &ureq::Error) -> String { format!("{method} {url} → net:{} {e}", f.tag()) }

/// The class of a `Session::http` error: "→ net:<class>" or "→ <status>"; None for the app's own messages.
pub fn class_of(err: &str) -> Option<Fail> {
    let after = err.split(" → ").nth(1)?.split_whitespace().next()?;
    match after.strip_prefix("net:") { Some(t) => Fail::from_tag(t), None => after.parse().ok().map(of_status) }
}

/// Whether a request that failed with `f` goes out once more at once, on a fresh connection: only after a dead connection,
/// and only for a method that may be repeated. A POST that may have arrived is never sent twice.
pub fn retry_at_once(method: &str, f: Fail) -> bool { f == Fail::Dropped && matches!(method, "GET" | "PUT" | "DELETE" | "HEAD" | "OPTIONS") }

// ---- network state -------------------------------------------------------------------------------------------------

/// Goes up on a real network change (another local address, the network back): the socket reconnects.
static NET_EPOCH: AtomicU64 = AtomicU64::new(0);
/// Goes up whenever pooled connections can't be trusted any more (every network change, a dead connection, the socket back).
static POOL_EPOCH: AtomicU64 = AtomicU64::new(0);
/// The socket came online again after it was down (counts up): waiting writes go out.
static RESTORED: AtomicU64 = AtomicU64::new(0);
static SOCKET_UP: AtomicBool = AtomicBool::new(false);
static OFFLINE: AtomicBool = AtomicBool::new(false);
static LAST_DEAD: Mutex<Option<Instant>> = Mutex::new(None);

pub fn net_epoch() -> u64 { NET_EPOCH.load(Ordering::SeqCst) }
pub fn pool_epoch() -> u64 { POOL_EPOCH.load(Ordering::SeqCst) }
/// Moves when the network came back or changed, or the socket came back: the moment to try waiting writes again.
pub fn restored() -> u64 { NET_EPOCH.load(Ordering::SeqCst) + RESTORED.load(Ordering::SeqCst) }
/// The machine has no route to the internet at all (the monitor's last look).
pub fn offline() -> bool { OFFLINE.load(Ordering::Relaxed) }
/// The real-time socket is online.
pub fn socket_up() -> bool { SOCKET_UP.load(Ordering::Relaxed) }

/// The socket went online (`true`) or down.
pub fn socket(up: bool) {
    let was = SOCKET_UP.swap(up, Ordering::SeqCst);
    if up && !was { RESTORED.fetch_add(1, Ordering::SeqCst); }
}

/// A network change: every pool is dropped and the socket reconnects.
pub fn network_changed(why: &str) {
    NET_EPOCH.fetch_add(1, Ordering::SeqCst);
    POOL_EPOCH.fetch_add(1, Ordering::SeqCst);
    super::start::dbg_conn(&format!("network: {why}: pooled connections dropped, the socket reconnects"));
    crate::ui::wake();
}

/// The pooled connections can't be trusted (the socket was down): the next requests open new ones.
pub fn reset_pools(why: &str) {
    POOL_EPOCH.fetch_add(1, Ordering::SeqCst);
    super::start::dbg_conn(&format!("network: {why}: pooled connections dropped"));
}

/// A request met a dead connection: its pool is dropped (at most every `DEAD_GAP`).
pub fn dead_connection(f: Fail) {
    let mut last = LAST_DEAD.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| t.elapsed() < DEAD_GAP) { return }
    *last = Some(Instant::now());
    drop(last);
    reset_pools(&format!("a request met a dead connection ({})", f.tag()));
}

// ---- agents ----------------------------------------------------------------------------------------------------------

static AGENT: Mutex<Option<(u64, ureq::Agent)>> = Mutex::new(None);

/// The session's agent for this pool epoch (cheap: a clone of the shared one).
pub fn session_agent() -> ureq::Agent { cached(&AGENT, pool_epoch(), fresh_agent) }

/// A new session agent with an empty pool: the shared trust store and proxy (`tls::agent`), 10 s to connect, 30 s in all.
pub fn fresh_agent() -> ureq::Agent { super::tls::agent().timeout_connect(Duration::from_secs(10)).timeout(Duration::from_secs(30)).build() }

/// The agent kept in `slot` while `epoch` is the same; a new one (new pool) once it moved.
fn cached(slot: &Mutex<Option<(u64, ureq::Agent)>>, epoch: u64, build: impl FnOnce() -> ureq::Agent) -> ureq::Agent {
    let mut s = slot.lock().unwrap_or_else(|e| e.into_inner());
    match s.as_ref() {
        Some((e, a)) if *e == epoch => a.clone(),
        _ => { let a = build(); *s = Some((epoch, a.clone())); a }
    }
}

// ---- the monitor -------------------------------------------------------------------------------------------------------

/// Where the routing table sends internet traffic from: (IPv4, IPv6) local addresses, None where there is no route.
pub type Route = (Option<IpAddr>, Option<IpAddr>);

/// What one look saw against the previous one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen { Same, Lost, Restored, Changed }

/// Compares a look with the last one (kept in `prev`). Pure, for the tests.
pub fn observe(prev: &mut Option<Route>, now: Route) -> Seen {
    let online = |r: &Route| r.0.is_some() || r.1.is_some();
    let Some(p) = prev.replace(now) else { return Seen::Same }; // the first look only sets the baseline
    match (online(&p), online(&now)) {
        (true, false) => Seen::Lost,
        (false, true) => Seen::Restored,
        (true, true) if p != now => Seen::Changed,
        _ => Seen::Same,
    }
}

/// The routing table's answer right now (no packet on the wire). The addresses are documentation ranges: any address the
/// default route covers gives the same answer, and nothing is ever sent to them.
fn route_now() -> Route {
    use std::net::SocketAddr;
    let v4: SocketAddr = ([192, 0, 2, 1], 443).into();
    let v6: SocketAddr = ([0x2001, 0xdb8, 0, 0, 0, 0, 0, 1], 443).into();
    (super::media::route_probe(v4), super::media::route_probe(v6))
}

/// Starts the network monitor (once per run).
pub fn start_monitor() {
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let wake = notifications();
        let _ = std::thread::Builder::new().name("net-monitor".into()).spawn(move || {
            let mut prev = None;
            loop {
                match &wake {
                    // an address changed: one look once the burst is over
                    Some(rx) => if rx.recv_timeout(POLL).is_ok() { std::thread::sleep(SETTLE); while rx.try_recv().is_ok() {} },
                    None => std::thread::sleep(POLL),
                }
                let now = route_now();
                match observe(&mut prev, now) {
                    Seen::Same => {}
                    Seen::Lost => { OFFLINE.store(true, Ordering::Relaxed); reset_pools("the network is gone"); crate::ui::wake(); }
                    Seen::Restored => { OFFLINE.store(false, Ordering::Relaxed); network_changed("the network is back"); }
                    Seen::Changed => network_changed("the local network address changed"),
                }
            }
        });
    });
}

/// Windows: a thread waits in `NotifyAddrChange` (the official client's notification) and wakes the monitor on every
/// address change.
#[cfg(windows)]
fn notifications() -> Option<std::sync::mpsc::Receiver<()>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("net-notify".into()).spawn(move || loop {
        // SAFETY: both pointers null = the synchronous form: blocks until an IPv4 address changes.
        let r = unsafe { windows::Win32::NetworkManagement::IpHelper::NotifyAddrChange(std::ptr::null_mut(), std::ptr::null()) };
        if r != 0 { std::thread::sleep(POLL); } // not available: the poll alone
        if tx.send(()).is_err() { return }
    }).ok()?;
    Some(rx)
}
#[cfg(not(windows))]
fn notifications() -> Option<std::sync::mpsc::Receiver<()>> { None }

// ---- writes waiting for the network ---------------------------------------------------------------------------------------

/// The wait before the `tries`-th repeat: 2, 4, 8, 16, 30, 30 … s.
pub fn retry_wait(tries: u32) -> Duration { RETRY_FIRST.saturating_mul(1u32 << tries.min(8)).min(RETRY_MAX) }

/// The user's writes that failed because the network was gone, in their order. The head goes out again when the network
/// came back (`restored()` moved) or its wait is over; a write that arrives while others wait queues behind them, so the
/// order is kept. Pure (the clock is passed in), for the tests.
pub struct Pending<T> { q: VecDeque<(T, Instant)>, next: Option<Instant>, tries: u32, seen: u64 }

impl<T> Default for Pending<T> { fn default() -> Self { Pending { q: VecDeque::new(), next: None, tries: 0, seen: restored() } } }

impl<T> Pending<T> {
    pub fn is_empty(&self) -> bool { self.q.is_empty() }
    pub fn len(&self) -> usize { self.q.len() }
    /// A write to the back (`since`: when it first failed).
    pub fn park(&mut self, item: T, since: Instant, now: Instant) {
        self.q.push_back((item, since));
        if self.next.is_none() { self.next = Some(now + retry_wait(self.tries)); }
    }
    /// The head failed for the network again: back to the front, a longer wait.
    pub fn again(&mut self, item: T, since: Instant, now: Instant) {
        self.q.push_front((item, since));
        self.tries += 1;
        self.next = Some(now + retry_wait(self.tries));
    }
    /// The head went out (or failed for good): the next one follows at once.
    pub fn done(&mut self, now: Instant) {
        self.tries = 0;
        self.next = if self.q.is_empty() { None } else { Some(now) };
    }
    /// The head, when it is time to try it: its wait is over, or `restored` (the network / the socket back) moved.
    pub fn due(&mut self, now: Instant, restored: u64) -> Option<(T, Instant)> {
        let kicked = std::mem::replace(&mut self.seen, restored) != restored;
        if self.q.is_empty() || !(kicked || self.next.is_some_and(|t| now >= t)) { return None }
        if kicked { self.tries = 0; }
        self.q.pop_front()
    }
    /// The writes that waited `GIVE_UP` since they first failed: they fail now (front to back).
    pub fn expired(&mut self, now: Instant) -> Vec<T> {
        let (old, keep): (Vec<_>, Vec<_>) = self.q.drain(..).partition(|(_, since)| now.saturating_duration_since(*since) >= GIVE_UP);
        self.q = keep.into();
        if self.q.is_empty() { self.next = None; }
        old.into_iter().map(|(t, _)| t).collect()
    }
}

/// Waits (in short steps) before an upload's next attempt: until `retry_wait(tries)` is over, or the network / the socket
/// came back (then a moment of jitter, so not everything starts at once). False when `cancel` was set meanwhile.
pub fn wait_for_network(cancel: &std::sync::atomic::AtomicBool, tries: u32) -> bool {
    let (start, seen) = (Instant::now(), restored());
    let until = start + retry_wait(tries);
    while Instant::now() < until {
        if cancel.load(Ordering::SeqCst) { return false }
        if restored() != seen {
            std::thread::sleep(Duration::from_millis(300 + (super::backoff::jitter() * 1200.0) as u64));
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    !cancel.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    /// A local HTTP server: `answer(n, request)` gives the n-th connection's reply (None: no reply, the connection stays open
    /// and silent, like a half-open connection after a network change).
    fn server(answer: impl Fn(usize) -> Option<&'static str> + Send + Sync + 'static) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let answer = std::sync::Arc::new(answer);
        std::thread::spawn(move || for (n, s) in l.incoming().enumerate() {
            let Ok(mut s) = s else { return };
            let answer = answer.clone();
            std::thread::spawn(move || loop {
                if read_request(&mut s).is_none() { return }
                match answer(n) {
                    Some(reply) => if s.write_all(reply.as_bytes()).is_err() { return },
                    None => { std::thread::sleep(Duration::from_secs(5)); return }
                }
            });
        });
        format!("http://127.0.0.1:{port}/x")
    }
    fn read_request(s: &mut TcpStream) -> Option<()> {
        let mut head = Vec::new();
        let mut b = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") { if s.read(&mut b).ok()? == 0 { return None } head.push(b[0]); }
        let h = String::from_utf8_lossy(&head).to_ascii_lowercase();
        let len = h.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
        let mut body = vec![0u8; len];
        s.read_exact(&mut body).ok()
    }
    const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok";

    fn agent(ms: u64) -> ureq::Agent { ureq::AgentBuilder::new().timeout(Duration::from_millis(ms)).build() }

    #[test]
    fn failures_are_classified() {
        // DNS fails: nothing was sent
        let dns = ureq::AgentBuilder::new().resolver(|_: &str| -> std::io::Result<Vec<std::net::SocketAddr>> { Err(std::io::Error::other("no such host")) }).build();
        assert_eq!(classify(&dns.get("http://conv-a.example/x").call().unwrap_err()), Fail::Offline);
        // nobody listens: refused, nothing was sent
        let port = { let l = TcpListener::bind("127.0.0.1:0").unwrap(); l.local_addr().unwrap().port() };
        assert_eq!(classify(&agent(5000).get(&format!("http://127.0.0.1:{port}/")).call().unwrap_err()), Fail::Offline);
        // the server closes without an answer: dropped (may have arrived)
        let closed = server_closing();
        assert_eq!(classify(&agent(2000).post(&closed).send_string("x").unwrap_err()), Fail::Dropped);
        // no answer in time
        let silent = server(|_| None);
        assert_eq!(classify(&agent(300).get(&silent).call().unwrap_err()), Fail::Timeout);
        // answers
        for (reply, f) in [("503 Service Unavailable", Fail::Throttled(503)), ("429 Too Many Requests", Fail::Throttled(429)), ("500 Oops", Fail::Server(500)), ("404 Not Found", Fail::Rejected(404))] {
            let u = server(move |_| Some(Box::leak(format!("HTTP/1.1 {reply}\r\nContent-Length: 0\r\n\r\n").into_boxed_str())));
            assert_eq!(classify(&agent(2000).get(&u).call().unwrap_err()), f, "{reply}");
        }
        assert!(Fail::Offline.unsent() && Fail::Tls.unsent() && !Fail::Dropped.unsent() && !Fail::Timeout.unsent());
        assert!(Fail::Server(502).transient() && Fail::Throttled(429).transient() && !Fail::Rejected(400).transient());
    }

    /// A server that reads the request and closes the connection without a word.
    fn server_closing() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || for mut s in l.incoming().flatten() { let _ = read_request(&mut s); drop(s); });
        format!("http://127.0.0.1:{port}/x")
    }

    #[test]
    fn the_class_survives_the_error_text() {
        let dns = ureq::AgentBuilder::new().resolver(|_: &str| -> std::io::Result<Vec<std::net::SocketAddr>> { Err(std::io::Error::other("gone")) }).build();
        let e = dns.post("https://files-a.wbx2.com/upload_sessions").call().unwrap_err();
        let text = transport_error("POST", "https://files-a.wbx2.com/upload_sessions", classify(&e), &e);
        assert_eq!(class_of(&text), Some(Fail::Offline));
        assert_eq!(crate::cloud::http_status(&text), None, "no status: the job loop still says \"transport\"");
        assert_eq!(class_of("GET https://conv-a.wbx2.com/x → 503 busy"), Some(Fail::Throttled(503)));
        assert_eq!(class_of("POST https://conv-a.wbx2.com/x → 400 {}"), Some(Fail::Rejected(400)));
        assert_eq!(class_of("GET https://conv-a.wbx2.com/x → 429 (waiting 3 s more)"), Some(Fail::Throttled(429)));
        assert_eq!(class_of("PUT u → net:dropped Network Error"), Some(Fail::Dropped));
        assert_eq!(class_of("Message too long"), None);
    }

    #[test]
    fn only_a_repeatable_request_on_a_dead_connection_is_sent_again_at_once() {
        assert!(retry_at_once("GET", Fail::Dropped) && retry_at_once("PUT", Fail::Dropped) && retry_at_once("DELETE", Fail::Dropped));
        assert!(!retry_at_once("POST", Fail::Dropped), "a POST that may have arrived is never sent twice");
        assert!(!retry_at_once("GET", Fail::Timeout), "a timeout is not waited out twice");
        assert!(!retry_at_once("GET", Fail::Offline) && !retry_at_once("GET", Fail::Rejected(404)));
    }

    /// The bug: after a network change the pooled keep-alive connection is dead (half-open). A POST on it is not retried by
    /// ureq and hangs until its timeout ("Failed: No connection"). After the change event the agent is a new one with an
    /// empty pool: the same POST goes over a new connection and works.
    #[test]
    fn a_dead_keep_alive_connection_is_left_behind_after_a_network_change() {
        let url = server_once_then_silent();
        let slot = Mutex::new(None);
        let get = |epoch| cached(&slot, epoch, || agent(700));
        assert_eq!(get(1).get(&url).call().unwrap().into_string().unwrap(), "ok");
        // the same pool: the POST takes the dead connection and times out
        let e = get(1).post(&url).send_string("hello").unwrap_err();
        assert!(classify(&e).dead_connection(), "{e}");
        // the network changed: a new agent, a new connection, the POST goes through, and the next one too (kept alive)
        let b = get(2);
        assert_eq!(b.post(&url).send_string("hello").unwrap().into_string().unwrap(), "ok");
        assert_eq!(get(2).post(&url).send_string("again").unwrap().into_string().unwrap(), "ok");
    }

    /// The first connection answers one request and then stays open without a word; later connections answer every request.
    fn server_once_then_silent() -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || for (n, s) in l.incoming().enumerate() {
            let Ok(mut s) = s else { return };
            std::thread::spawn(move || {
                let mut answered = 0;
                while read_request(&mut s).is_some() {
                    if n == 0 && answered == 1 { std::thread::sleep(Duration::from_secs(5)); return }
                    if s.write_all(OK.as_bytes()).is_err() { return }
                    answered += 1;
                }
            });
        });
        format!("http://127.0.0.1:{port}/x")
    }

    #[test]
    fn the_session_agent_is_new_after_a_change_and_kept_otherwise() {
        let slot = Mutex::new(None);
        let built = std::cell::Cell::new(0);
        let get = |e| cached(&slot, e, || { built.set(built.get() + 1); agent(1000) });
        get(3); get(3); get(3);
        assert_eq!(built.get(), 1, "the same pool while nothing changed");
        get(4);
        assert_eq!(built.get(), 2, "a change event: a new agent with an empty pool");
        // the real counters: a change moves both epochs, a dead connection only the pool's
        let (n, p) = (net_epoch(), pool_epoch());
        network_changed("test");
        assert!(net_epoch() > n && pool_epoch() > p);
        let (n, p) = (net_epoch(), pool_epoch());
        reset_pools("test");
        assert!(net_epoch() == n && pool_epoch() > p);
    }

    #[test]
    fn a_look_at_the_routes_tells_lost_restored_and_changed() {
        let (a, b): (IpAddr, IpAddr) = ([10, 0, 0, 5].into(), [192, 168, 1, 7].into());
        let mut prev = None;
        assert_eq!(observe(&mut prev, (Some(a), None)), Seen::Same, "the first look is the baseline");
        assert_eq!(observe(&mut prev, (Some(a), None)), Seen::Same);
        assert_eq!(observe(&mut prev, (None, None)), Seen::Lost);
        assert_eq!(observe(&mut prev, (None, None)), Seen::Same);
        assert_eq!(observe(&mut prev, (Some(a), None)), Seen::Restored);
        assert_eq!(observe(&mut prev, (Some(b), None)), Seen::Changed, "Wi-Fi to LAN: another address");
        assert_eq!(observe(&mut prev, (Some(b), Some("2001:db8::5".parse().unwrap()))), Seen::Changed);
    }

    /// Sent while offline: nothing goes out until the network is back, then each write exactly once, in its order. Writes that
    /// wait `GIVE_UP` fail.
    #[test]
    fn writes_wait_for_the_network_and_go_out_once_in_order() {
        let t0 = Instant::now();
        let mut p: Pending<&str> = Pending { q: VecDeque::new(), next: None, tries: 0, seen: 0 };
        let mut sent: Vec<&str> = vec![];
        let mut online = false;
        // a fake service: only reachable while `online`
        let mut send = |w: &'static str, online: bool| -> bool { if online { sent.push(w); } online };
        p.park("A", t0, t0);
        p.park("B", t0, t0); // sent while A waits: behind it
        // offline: each due try fails again and goes back to the front
        let mut now = t0;
        for _ in 0..3 {
            now += RETRY_MAX;
            let (w, since) = p.due(now, 0).expect("its wait is over");
            assert_eq!(w, "A", "the order is kept");
            if !send(w, online) { p.again(w, since, now); }
        }
        assert_eq!(p.due(now, 0), None, "not before its wait is over");
        // the network is back (`restored` moved): at once, both, A first, each once
        online = true;
        now += Duration::from_secs(1);
        while let Some((w, since)) = p.due(now, 1) { if send(w, online) { p.done(now) } else { p.again(w, since, now) } }
        assert!(p.is_empty());
        assert_eq!(sent, ["A", "B"]);
        // a write that can't go out for GIVE_UP fails
        p.park("C", now, now);
        assert!(p.expired(now + Duration::from_secs(60)).is_empty());
        assert_eq!(p.expired(now + GIVE_UP), ["C"]);
        assert!(p.is_empty());
        assert_eq!(retry_wait(0), RETRY_FIRST);
        assert_eq!(retry_wait(1), Duration::from_secs(4));
        assert_eq!(retry_wait(10), RETRY_MAX);
    }
}
