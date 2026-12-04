//! Every HTTP request of every agent built by `tls::agent_for` passes through here (a ureq middleware), so nothing can talk to
//! Webex unseen or unbounded:
//! * a request counter per endpoint family (host + the leading word segments of the path, ids cut off): requests, answers
//!   with an error status, and bytes received (by `Content-Length`). Always on; every `SUMMARY_EVERY` one summary line goes
//!   to `connect-debug.log` when `WEBOX_DEBUG_LOG=1`.
//! * a rate guard: a token bucket per Webex service host (`RATE` per second sustained, bursts of `BURST`). A request over the
//!   budget waits for its token (never dropped), and the guard logs that it held requests back, so a bug can never flood a
//!   Webex service.
//! * 429 / 503 for requests that don't go through `Session::http` (pictures, covers, presence subscription …): the host's
//!   back-off (`backoff.rs`) is recorded from them too (`Retry-After` honoured), and they are held back while it lasts.
//!   `Session::http` keeps its own handling (it lets call signalling through a wait); it marks its requests with
//!   [`Managed`].
use super::backoff::{self, BACKOFF};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Sustained requests per second per Webex service host.
pub const RATE: f64 = 10.0;
/// Requests a host may get at once before the rate applies.
pub const BURST: f64 = 30.0;
/// How often the summary line is written (with the debug log on).
pub const SUMMARY_EVERY: Duration = Duration::from_secs(5 * 60);
/// At most this many families are told apart; later ones are counted as "other".
const MAX_FAMILIES: usize = 200;
/// A held-back request is logged at most this often per host (with the number held since).
const GUARD_LOG_EVERY: Duration = Duration::from_secs(10);

thread_local! { static MANAGED: Cell<bool> = const { Cell::new(false) }; }

/// While alive, requests on this thread are `Session::http`'s own: their 429 / 503 back-off is handled there.
pub struct Managed(bool);
impl Managed {
    pub fn enter() -> Self { Managed(MANAGED.with(|m| m.replace(true))) }
}
impl Drop for Managed { fn drop(&mut self) { MANAGED.with(|m| m.set(self.0)); } }

/// The family of a URL: the lower-case host plus up to five leading path segments that are words or versions (`v1`); the
/// first id-like segment (uuid, number, token) ends it. Query and fragment are ignored.
/// `https://conv-a.wbx2.com/conversation/api/v1/conversations/<uuid>/activities?x` → `conv-a.wbx2.com/conversation/api/v1/conversations`.
pub fn family(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    let mut segs = rest.split('/');
    let mut f = segs.next().unwrap_or("").to_ascii_lowercase();
    for s in segs.take(5) {
        let version = s.len() <= 3 && s.starts_with('v') && s.len() > 1 && s[1..].chars().all(|c| c.is_ascii_digit());
        let word = !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphabetic() || c == '-' || c == '_');
        if !(word || version) { break }
        f.push('/');
        f.push_str(s);
    }
    f
}

/// A host whose requests the rate guard and the back-off watch: Webex's own services and content hosts.
pub fn guarded(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h == super::HYDRA_HOST || super::WEBEX_DOMAINS.iter().chain(["webexcontent.com"].iter()).any(|d| super::subdomain_of(&h, d))
}

/// A token bucket. `take` spends one token and says how long to wait for it (zero = at once). Tokens may go negative: each
/// later request queues behind the earlier ones.
#[derive(Clone, Copy, Debug)]
pub struct Bucket { tokens: f64, at: Instant }

impl Bucket {
    pub fn full(now: Instant, burst: f64) -> Self { Bucket { tokens: burst, at: now } }
    pub fn take(&mut self, now: Instant, rate: f64, burst: f64) -> Duration {
        let dt = now.saturating_duration_since(self.at).as_secs_f64();
        self.tokens = (self.tokens + dt * rate).min(burst) - 1.0;
        self.at = now;
        if self.tokens >= 0.0 { Duration::ZERO } else { Duration::from_secs_f64(-self.tokens / rate) }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq)]
pub struct Count { pub requests: u64, pub errors: u64, pub bytes: u64, pub held: u64 }

/// The counters of the current window, and the guard's buckets.
#[derive(Default)]
struct State {
    since: Option<Instant>,
    families: HashMap<String, Count>,
    total: u64,
    buckets: HashMap<String, (Bucket, u64, Option<Instant>)>, // bucket, held since the last log line, last log line
}

static STATE: std::sync::LazyLock<Mutex<State>> = std::sync::LazyLock::new(Default::default);

fn meter<R>(f: impl FnOnce(&mut State) -> R) -> R { f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner())) }

/// Counts one answered (or failed) request of `fam`.
fn record(fam: &str, status: Option<u16>, bytes: u64, held: bool) {
    meter(|m| {
        m.since.get_or_insert_with(Instant::now);
        m.total += 1;
        let key = if m.families.len() >= MAX_FAMILIES && !m.families.contains_key(fam) { "other" } else { fam };
        let c = m.families.entry(key.to_string()).or_default();
        c.requests += 1;
        c.bytes += bytes;
        if status.is_none_or(|s| s >= 400) { c.errors += 1; }
        if held { c.held += 1; }
    });
}

/// Spends a token of `host`'s bucket; the wait for it, and a log line when requests were held back (at most every
/// `GUARD_LOG_EVERY`).
fn admit(host: &str, now: Instant) -> (Duration, Option<String>) {
    meter(|m| {
        let (b, held, logged) = m.buckets.entry(host.to_string()).or_insert((Bucket::full(now, BURST), 0, None));
        let wait = b.take(now, RATE, BURST);
        if wait.is_zero() { return (wait, None) }
        *held += 1;
        if logged.is_some_and(|t| now.saturating_duration_since(t) < GUARD_LOG_EVERY) { return (wait, None) }
        let line = format!("rate guard: {host} over {RATE}/s (burst {BURST}): {held} request(s) held back, this one {} ms", wait.as_millis());
        *held = 0;
        *logged = Some(now);
        (wait, Some(line))
    })
}

/// The summary of the window when it is `SUMMARY_EVERY` old at `now` (the window starts again), else `None`.
fn take_summary(now: Instant) -> Option<String> {
    meter(|m| {
        let since = m.since?;
        let age = now.saturating_duration_since(since);
        if age < SUMMARY_EVERY { return None }
        let mut v: Vec<(String, Count)> = m.families.drain().collect();
        m.since = Some(now);
        Some(summary_line(age, m.total, &mut v))
    })
}

/// "http: 42 requests in 300 s (1234 since start, 12.3 KB received); conv-a.wbx2.com/conversation/api/v1/conversations 20 (1 failed, 8.0 KB) …"
pub fn summary_line(window: Duration, total: u64, v: &mut [(String, Count)]) -> String {
    v.sort_by(|a, b| b.1.requests.cmp(&a.1.requests).then_with(|| a.0.cmp(&b.0)));
    let (n, bytes): (u64, u64) = v.iter().fold((0, 0), |(n, b), (_, c)| (n + c.requests, b + c.bytes));
    let mut s = format!("http: {n} requests in {} s ({total} since start, {} received)", window.as_secs(), kb(bytes));
    for (f, c) in v.iter() {
        s.push_str(&format!("; {f} {}", c.requests));
        let mut extra = vec![];
        if c.errors > 0 { extra.push(format!("{} failed", c.errors)); }
        if c.held > 0 { extra.push(format!("{} held", c.held)); }
        if c.bytes > 0 { extra.push(kb(c.bytes)); }
        if !extra.is_empty() { s.push_str(&format!(" ({})", extra.join(", "))); }
    }
    s
}

fn kb(b: u64) -> String { format!("{:.1} KB", b as f64 / 1024.0) }

/// Writes the summary line when one is due (debug log on only). Cheap; called after every request and by the job loop.
pub fn tick() {
    if !super::debug_log_enabled() { return }
    if let Some(line) = take_summary(Instant::now()) { super::dbg_verbose(&line); }
}

/// The counts of `fam` in the current window (tests, diagnostics).
#[cfg(test)]
pub fn count(fam: &str) -> Count { meter(|m| m.families.get(fam).copied().unwrap_or_default()) }

/// The ureq middleware every `tls::agent_for` agent carries.
pub struct Meter;

impl ureq::Middleware for Meter {
    fn handle(&self, req: ureq::Request, next: ureq::MiddlewareNext) -> Result<ureq::Response, ureq::Error> {
        let fam = family(req.url());
        let host = backoff::host_of(req.url()).to_ascii_lowercase();
        let watch = guarded(&host);
        let managed = MANAGED.with(Cell::get);
        if watch && !managed {
            if let Some(w) = BACKOFF.wait(&host, Instant::now()) {
                record(&fam, Some(429), 0, true);
                return ureq::Response::new(429, "Too Many Requests", &format!("held back: {host} is rate limited for {} s more", w.as_secs() + 1));
            }
        }
        let mut held = false;
        if watch {
            let (wait, line) = admit(&host, Instant::now());
            if let Some(l) = line { super::dbg_conn(&l); }
            if !wait.is_zero() { held = true; std::thread::sleep(wait); }
        }
        let r = next.handle(req);
        let (status, bytes) = match &r {
            Ok(resp) => (Some(resp.status()), resp.header("Content-Length").and_then(|v| v.trim().parse().ok()).unwrap_or(0)),
            Err(ureq::Error::Status(c, resp)) => (Some(*c), resp.header("Content-Length").and_then(|v| v.trim().parse().ok()).unwrap_or(0)),
            Err(_) => (None, 0),
        };
        record(&fam, status, bytes, held);
        if watch && !managed {
            if let Ok(resp) = &r {
                if backoff::is_throttle(resp.status()) {
                    let now_s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                    let after = resp.header("Retry-After").and_then(|v| backoff::parse_retry_after(v, now_s));
                    let w = BACKOFF.throttled(&host, Instant::now(), after, backoff::jitter());
                    super::dbg_conn(&format!("http {} from {host} ({fam}): waiting {} ms (Retry-After {})", resp.status(), w.as_millis(), if after.is_some() { "given" } else { "absent" }));
                } else if resp.status() < 400 {
                    BACKOFF.ok(&host);
                }
            }
        }
        tick();
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_cut_ids_and_queries() {
        assert_eq!(family("https://conv-a.wbx2.com/conversation/api/v1/conversations/0b9e3c2a-1111-2222-3333-444455556666/activities?limit=1"),
            "conv-a.wbx2.com/conversation/api/v1/conversations");
        assert_eq!(family("https://Encryption-A.wbx2.com/encryption/api/v1/kms/messages"), "encryption-a.wbx2.com/encryption/api/v1/kms/messages");
        assert_eq!(family("https://avatar-prod.example.net/a1b2c3/192"), "avatar-prod.example.net");
        assert_eq!(family("https://webexapis.com/v1/people?email=a%40b"), "webexapis.com/v1/people");
        assert_eq!(family("https://usersub-a.wbx2.com/usersub/api/v1/subscribe#x"), "usersub-a.wbx2.com/usersub/api/v1/subscribe");
        assert_eq!(family("no-scheme.example.com/x/12"), "no-scheme.example.com/x");
    }

    #[test]
    fn only_webex_hosts_are_guarded() {
        for h in ["conv-a.wbx2.com", "idbroker-eu.webex.com", "x.ciscospark.com", "boxes.webexcontent.com", "webexapis.com", "LOCUS-A.WBX2.COM"] { assert!(guarded(h), "{h}"); }
        for h in ["api.github.com", "media.giphy.com", "wbx2.com", "evilwbx2.com", "d1.cloudfront.net"] { assert!(!guarded(h), "{h}"); }
    }

    /// A burst of 30 goes at once, then 10 per second; an idle host fills up again (to the burst, no more).
    #[test]
    fn the_bucket_allows_a_burst_then_the_rate() {
        let t0 = Instant::now();
        let mut b = Bucket::full(t0, BURST);
        for i in 0..30 { assert!(b.take(t0, RATE, BURST).is_zero(), "request {i} of the burst"); }
        let w = b.take(t0, RATE, BURST);
        assert!((w.as_secs_f64() - 0.1).abs() < 1e-6, "the 31st waits one token: {w:?}");
        let w = b.take(t0, RATE, BURST);
        assert!((w.as_secs_f64() - 0.2).abs() < 1e-6, "and the next queues behind it: {w:?}");
        // A minute later the bucket is full again, but not fuller than the burst.
        let t1 = t0 + Duration::from_secs(60);
        for _ in 0..30 { assert!(b.take(t1, RATE, BURST).is_zero()); }
        assert!(!b.take(t1, RATE, BURST).is_zero());
        // Sustained: one request every 100 ms never waits.
        let mut b = Bucket::full(t0, BURST);
        for i in 0..1000u64 { assert!(b.take(t0 + Duration::from_millis(100 * i), RATE, BURST).is_zero()); }
    }

    /// The guard logs that it held requests back, at most every 10 s per host, with the number held since.
    #[test]
    fn the_guard_logs_held_requests_sparingly() {
        let (t0, host) = (Instant::now(), "guard-test-a.wbx2.com");
        let lines: Vec<String> = (0..60).filter_map(|_| admit(host, t0).1).collect();
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("1 request(s) held back"), "{}", lines[0]);
        // Ten seconds on the bucket is full again: the next line comes with the first request held after that.
        let later: Vec<String> = (0..40).filter_map(|_| admit(host, t0 + GUARD_LOG_EVERY).1).collect();
        assert_eq!(later.len(), 1, "{later:?}");
        assert!(later[0].contains("30 request(s) held back"), "{}", later[0]);
    }

    #[test]
    fn the_summary_lists_families_by_count() {
        let mut v = vec![
            ("a.wbx2.com/x".to_string(), Count { requests: 2, errors: 0, bytes: 2048, held: 0 }),
            ("b.wbx2.com/y".to_string(), Count { requests: 5, errors: 1, bytes: 0, held: 2 }),
        ];
        let s = summary_line(Duration::from_secs(300), 99, &mut v);
        assert_eq!(s, "http: 7 requests in 300 s (99 since start, 2.0 KB received); b.wbx2.com/y 5 (1 failed, 2 held); a.wbx2.com/x 2 (2.0 KB)");
    }

    /// Counting and the 429 back-off through a real agent against a local server: an unmanaged request's 429 makes the host
    /// wait (the next request is held back without being sent), a managed one leaves it to `Session::http`.
    #[test]
    fn requests_are_counted_and_a_429_holds_the_host_back() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let served = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let s2 = served.clone();
        std::thread::spawn(move || for c in l.incoming() {
            let Ok(mut c) = c else { break };
            let mut buf = [0u8; 2048];
            let _ = c.read(&mut buf);
            s2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let _ = c.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 30\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        });
        let agent = ureq::AgentBuilder::new().middleware(Meter).build();
        let url = format!("http://127.0.0.1:{port}/meter/api/v1/thing/123");
        let fam = family(&url);
        let r = agent.get(&url).call();
        assert!(matches!(r, Err(ureq::Error::Status(429, _))));
        // 127.0.0.1 is not a Webex host: no back-off recorded, the next request is sent.
        let _ = agent.get(&url).call();
        assert_eq!(served.load(std::sync::atomic::Ordering::SeqCst), 2);
        let c = count(&fam);
        assert_eq!((c.requests, c.errors, c.bytes), (2, 2, 4));
        // The same answer for a guarded host (the back-off is per host name; the test records it directly the way the
        // middleware does) holds later unmanaged requests back without sending them, managed ones are not held here.
        let host = "meter-test-a.wbx2.com";
        BACKOFF.throttled(host, Instant::now(), Some(Duration::from_secs(30)), 0.0);
        assert!(BACKOFF.wait(host, Instant::now()).is_some());
        let blocked = ureq::AgentBuilder::new().middleware(Meter).resolver(move |_: &str| Ok(vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))])).build();
        let r = blocked.get(&format!("http://{host}/x")).call();
        assert!(matches!(r, Err(ureq::Error::Status(429, _))));
        assert_eq!(served.load(std::sync::atomic::Ordering::SeqCst), 2, "held back, not sent");
        assert_eq!(count(&format!("{host}/x")).held, 1);
        {
            let _m = Managed::enter();
            let _ = blocked.get(&format!("http://{host}/x")).call();
        }
        assert_eq!(served.load(std::sync::atomic::Ordering::SeqCst), 3, "Session::http decides for its own requests");
        BACKOFF.ok(host);
    }
}
