//! Crash reports, errors and logs to a Sentry-compatible server (GlitchTip).
//!
//! Switched on and off at run time from Settings > Development (`configure`, settings keys below). `WEBOX_SENTRY_DSN`
//! overrides the settings (handy for dev runs; empty = off). Never active in `--sample` / `--screenshot` runs or tests.
//!
//! What is sent:
//! - panics on any thread, with a backtrace;
//! - what `error` / `warning` are given (failed user actions, a failed connect, ...);
//! - every debug-log line (`note`, fed by `dbg_conn`) as a Sentry log (when "send logs" is on), and the last 100 of them as
//!   breadcrumbs on each error.
//!
//! OS, architecture and app version come along; no user, IP or machine name (`send_default_pii` off, `server_name`
//! dropped). Every text goes through `scrub`: e-mail addresses, URL paths and queries, and token-like words are cut out.
//!
//! Everything goes through `Hub::main()`, never a thread's own hub: a thread hub copies the client it saw first, so after
//! switching the DSN in the settings, threads that started earlier would keep sending to the old one (or nowhere).
//!
//! The transport posts through the app's own ureq agent (`cloud::tls`): the shared trust store and proxy, no second HTTP stack.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};
use sentry::protocol::{Event, Log, LogAttribute, LogLevel, Map};
use sentry::{Breadcrumb, Envelope, Hub, Level, Transport, TransportFactory, TransportOptions};

/// Settings keys (settings.json), written by Settings > Development.
pub const KEY_ON: &str = "dev_reporting";
pub const KEY_DSN: &str = "dev_reporting_dsn";
pub const KEY_LOGS: &str = "dev_reporting_logs";
/// Share of cloud jobs traced (performance transactions with their HTTP calls as spans): "0", "0.1", "0.5", "1".
pub const KEY_TRACES: &str = "dev_reporting_traces";
pub const TRACES_DEFAULT: &str = "1";
/// The lowest level sent as a log: "debug", "info", "warn".
pub const KEY_LOG_LEVEL: &str = "dev_reporting_log_level";
pub const LOG_LEVEL_DEFAULT: &str = "info";
/// Overrides the settings when set (empty: off).
pub const ENV_DSN: &str = "WEBOX_SENTRY_DSN";

/// Whether reports go out; `note` / `error` / `warning` cost nothing while it is off.
static ON: AtomicBool = AtomicBool::new(false);
/// Whether debug-log lines also go out as logs.
static LOGS: AtomicBool = AtomicBool::new(false);
/// The lowest `Lvl` sent as a log.
static MIN_LOG: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(Lvl::Info as u8);
/// `--sample` / `--screenshot`: nothing ever leaves the machine.
static OFFLINE: AtomicBool = AtomicBool::new(false);
/// The running client, what it was built for, and its transport's stop flag.
static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
type Active = (Wanted, Arc<sentry::Client>, Arc<AtomicBool>);
/// The outcome of the last `configure`, for the settings page.
static STATUS: Mutex<Status> = Mutex::new(Status::Off);

/// The longest text kept from one message, log line or breadcrumb.
const MAX_CHARS: usize = 600; // room for a whole service answer (errorCode + a 300-character message, cloud::report::failure_log)
/// The same message is sent at most once in this time (a failing loop must not flood the server).
const REPEAT_GAP: Duration = Duration::from_secs(300);
/// Envelopes waiting for the network; more are dropped.
const QUEUE: usize = 100;
/// How long closing a client may wait for its queue.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Off,
    /// Sending; `true` when the DSN comes from `WEBOX_SENTRY_DSN`.
    On { from_env: bool },
    /// The DSN didn't parse (the parser's message).
    BadDsn(String),
    /// A `--sample` / `--screenshot` run.
    Offline,
}

#[derive(Clone, PartialEq, Debug)]
struct Wanted { dsn: String, logs: bool, traces: f32, from_env: bool }

/// What the settings (or `WEBOX_SENTRY_DSN`) ask for; `None`: off.
fn wanted(settings: &serde_json::Value, env: Option<String>) -> Option<Wanted> {
    let logs = settings[KEY_LOGS].as_bool().unwrap_or(true);
    let traces = settings[KEY_TRACES].as_str().unwrap_or(TRACES_DEFAULT).parse::<f32>().unwrap_or(1.0).clamp(0.0, 1.0);
    if let Some(dsn) = env { return Some(Wanted { dsn: dsn.trim().to_string(), logs, traces, from_env: true }).filter(|w| !w.dsn.is_empty()); }
    if !settings[KEY_ON].as_bool().unwrap_or(false) { return None; }
    let dsn = settings[KEY_DSN].as_str().unwrap_or("").trim().to_string();
    (!dsn.is_empty()).then_some(Wanted { dsn, logs, traces, from_env: false })
}

/// Marks a `--sample` / `--screenshot` run: `configure` then never starts a client. Call before the first `configure`.
pub fn set_offline(offline: bool) { OFFLINE.store(offline, Ordering::Relaxed); }

/// Starts, restarts or stops reporting to match the settings. Cheap when nothing changed, so it can run after every edit.
pub fn configure(settings: &serde_json::Value) -> Status {
    let min = match settings[KEY_LOG_LEVEL].as_str().unwrap_or(LOG_LEVEL_DEFAULT) { "debug" => Lvl::Debug, "warn" => Lvl::Warn, _ => Lvl::Info };
    MIN_LOG.store(min as u8, Ordering::Relaxed);
    let status = if cfg!(test) || OFFLINE.load(Ordering::Relaxed) { stop(); Status::Offline } else {
        match wanted(settings, std::env::var(ENV_DSN).ok()) {
            None => { stop(); Status::Off }
            Some(w) => start(w),
        }
    };
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = status.clone();
    status
}

/// The outcome of the last `configure`.
pub fn status() -> Status { STATUS.lock().unwrap_or_else(|e| e.into_inner()).clone() }

fn start(w: Wanted) -> Status {
    let mut active = ACTIVE.lock().unwrap_or_else(|e| e.into_inner());
    if active.as_ref().is_some_and(|(cur, _, _)| *cur == w) { return Status::On { from_env: w.from_env }; }
    let dsn = match w.dsn.parse::<sentry::types::Dsn>() {
        Ok(d) => d,
        Err(e) => { drop(active); stop(); return Status::BadDsn(e.to_string()); }
    };
    let mut o = sentry::ClientOptions::default();
    o.dsn = Some(dsn);
    o.release = Some(concat!("webox@", env!("CARGO_PKG_VERSION")).into());
    o.environment = Some(if cfg!(debug_assertions) { "debug" } else { "release" }.into());
    o.send_default_pii = false;
    o.max_breadcrumbs = 100;
    let mut o = o.traces_sample_rate(w.traces);
    let stopped = Arc::new(AtomicBool::new(false));
    o.transport = Some(Arc::new(UreqFactory(stopped.clone())));
    o.before_send = Some(Arc::new(|mut e: Event<'static>| {
        e.server_name = None; // the machine name
        e.user = None;
        // A panic message or error text can quote anything (an unwrapped error with a URL, an address).
        for x in e.exception.values.iter_mut() { if let Some(v) = &x.value { x.value = Some(scrub(v)); } }
        if let Some(m) = &e.message { e.message = Some(scrub(m)); }
        Some(e)
    }));
    let mut o = sentry::apply_defaults(o);
    // sentry's own panic hook captures on `Hub::current()`, which can be a thread hub holding an old client (a thread that
    // survived a caught panic); `panic_hook` captures on the main hub.
    o.integrations.retain(|i| i.name() != "panic");
    panic_hook();
    let client = Arc::new(sentry::Client::from(o));
    Hub::main().bind_client(Some(client.clone()));
    Hub::main().configure_scope(|s| s.set_tag("os", std::env::consts::OS));
    let from_env = w.from_env;
    LOGS.store(w.logs, Ordering::Relaxed);
    ON.store(true, Ordering::Relaxed);
    if let Some((_, old, old_stop)) = active.replace((w, client, stopped)) { old_stop.store(true, Ordering::Relaxed); close_later(old); }
    Status::On { from_env }
}

fn stop() {
    ON.store(false, Ordering::Relaxed);
    let old = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((_, old, old_stop)) = old {
        old_stop.store(true, Ordering::Relaxed); // at once: nothing more goes to the server just turned off
        Hub::main().bind_client(None);
        close_later(old);
    }
}

/// Installs (once) the panic hook: a panic on any thread is reported on the main hub's current client, then the previous
/// hook runs.
fn panic_hook() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let next = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if enabled() {
                Hub::main().capture_event(sentry::integrations::panic::PanicIntegration::new().event_from_panic_info(info));
                if let Some(c) = Hub::main().client() { c.flush(Some(CLOSE_WAIT)); }
            }
            next(info);
        }));
    });
}

/// Closes the old client off the UI thread.
fn close_later(c: Arc<sentry::Client>) {
    // No wait: what the old client still holds is dropped, not posted to a server the user just turned off or replaced.
    let _ = std::thread::Builder::new().name("telemetry-close".into()).spawn(move || { c.close(Some(Duration::ZERO)); });
}

/// At app exit: sends what is queued (waits up to 2 s).
pub fn shutdown() {
    ON.store(false, Ordering::Relaxed);
    if let Some((_, c, _)) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).take() { c.close(Some(CLOSE_WAIT)); }
}

/// Whether reports go out.
pub fn enabled() -> bool { ON.load(Ordering::Relaxed) }

/// How serious a log line is. Lines below the level chosen in the settings are not sent as logs (they still become
/// breadcrumbs).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Lvl { Debug = 0, Info = 1, Warn = 2, Error = 3 }

impl Lvl {
    fn log(self) -> LogLevel { match self { Lvl::Debug => LogLevel::Debug, Lvl::Info => LogLevel::Info, Lvl::Warn => LogLevel::Warn, Lvl::Error => LogLevel::Error } }
    fn crumb(self) -> Level { match self { Lvl::Debug => Level::Debug, Lvl::Info => Level::Info, Lvl::Warn => Level::Warning, Lvl::Error => Level::Error } }
}

/// The level of a plain `dbg_conn` line, read from its words: "FAILED" / "panic" is an error; a failure word (failed,
/// error, refused, rejected, timed out) is a warning unless a zero count stands right before it ("0 failed"); else info.
pub fn classify(line: &str) -> Lvl {
    if line.contains("FAILED") || line.to_lowercase().contains("panic") { return Lvl::Error; }
    let words: Vec<String> = line.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let bad = |w: &str| w.starts_with("fail") || matches!(w, "error" | "errors" | "refused" | "rejected" | "timeout");
    for (i, w) in words.iter().enumerate() {
        let timed_out = w == "timed" && words.get(i + 1).is_some_and(|n| n == "out");
        if (bad(w) || timed_out) && !(i > 0 && words[i - 1] == "0") { return Lvl::Warn; }
    }
    Lvl::Info
}

/// One debug-log line at the level `classify` reads from it. See `note_at`.
pub fn note(line: &str) { note_at(classify(line), line) }

/// One debug-log line: sent as a log (when logs are on and `lvl` reaches the chosen level) and kept as a breadcrumb for the
/// next error. The log carries its category (the text before the first `:`, when short), the cloud job / transaction it ran
/// in and its trace (so GlitchTip links the two), and the thread.
pub fn note_at(lvl: Lvl, line: &str) {
    if !enabled() { return; }
    let line = scrub(line);
    let category = line.split_once(':').map(|(c, _)| c.trim()).filter(|c| !c.is_empty() && c.len() <= 24 && !c.contains(' '))
        .unwrap_or("app").to_string();
    let (job, trace) = current();
    if LOGS.load(Ordering::Relaxed) && lvl as u8 >= MIN_LOG.load(Ordering::Relaxed) {
        let mut attributes = Map::new();
        attributes.insert("category".to_string(), LogAttribute(category.clone().into()));
        if let Some(j) = &job { attributes.insert("job".to_string(), LogAttribute(j.clone().into())); }
        if let Some(t) = std::thread::current().name() { attributes.insert("thread".to_string(), LogAttribute(t.to_string().into())); }
        Hub::main().capture_log(Log {
            level: lvl.log(), body: line.clone(), trace_id: trace.map(|t| t.trace_id),
            timestamp: SystemTime::now(), severity_number: None, attributes,
        });
    }
    let mut data = Map::new();
    if let Some(j) = job { data.insert("job".to_string(), j.into()); }
    Hub::main().add_breadcrumb(Breadcrumb { category: Some(category), message: Some(line), level: lvl.crumb(), data, ..Default::default() });
}

thread_local! {
    /// This thread's open transaction and spans, innermost last: `span` hangs its child on the last one. The first entry is
    /// the transaction; its name is the job that logs and errors on this thread belong to.
    static OPEN: std::cell::RefCell<Vec<(sentry::TransactionOrSpan, String)>> = const { std::cell::RefCell::new(vec![]) };
}

/// The transaction open on this thread: its name and trace context.
fn current() -> (Option<String>, Option<sentry::protocol::TraceContext>) {
    OPEN.with(|o| o.borrow().first().map(|(t, n)| (Some(n.clone()), Some(t.get_trace_context()))).unwrap_or((None, None)))
}

/// An open transaction or span; finished (and sent, if sampled) when dropped. A no-op while reporting is off.
#[must_use = "the trace ends when this is dropped"]
pub struct Trace(bool);

impl Trace {
    /// Marks the operation as failed (default: ok), with the (scrubbed) reason.
    pub fn failed(&self, why: &str) {
        if !self.0 { return; }
        OPEN.with(|o| if let Some((s, _)) = o.borrow().last() { s.set_data("error", scrub(why).into()); });
        self.status(sentry::protocol::SpanStatus::InternalError)
    }
    /// The answer's HTTP status (on an HTTP span): also sets the span status from it.
    pub fn http_status(&self, code: u16) {
        if !self.0 { return; }
        OPEN.with(|o| if let Some((s, _)) = o.borrow().last() { s.set_data("http.response.status_code", code.into()); });
        use sentry::protocol::SpanStatus as S;
        self.status(match code { 200..=399 => S::Ok, 401 => S::Unauthenticated, 403 => S::PermissionDenied, 404 => S::NotFound, 409 => S::AlreadyExists,
            429 => S::ResourceExhausted, 400..=499 => S::InvalidArgument, 503 => S::Unavailable, 504 => S::DeadlineExceeded, _ => S::InternalError });
    }
    fn status(&self, st: sentry::protocol::SpanStatus) {
        if self.0 { OPEN.with(|o| if let Some((s, _)) = o.borrow().last() { s.set_status(st); }); }
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        if !self.0 { return; }
        if let Some((s, _)) = OPEN.with(|o| o.borrow_mut().pop()) {
            if s.get_status().is_none() { s.set_status(sentry::protocol::SpanStatus::Ok); }
            s.finish();
        }
    }
}

/// Starts a transaction on this thread (a cloud job, the connect, ...). `name` must not hold personal data: a fixed label.
pub fn transaction(name: &str, op: &str) -> Trace {
    if !enabled() { return Trace(false); }
    let t = Hub::main().start_transaction(sentry::TransactionContext::new(name, op));
    OPEN.with(|o| o.borrow_mut().push((t.into(), name.to_string())));
    Trace(true)
}

/// Starts a span under this thread's innermost open transaction / span; nothing without one. `desc` must hold no personal
/// data (for a URL use `http_desc`; `scrub` would take a long clean path for a token).
pub fn span(op: &str, desc: &str) -> Trace {
    if !enabled() { return Trace(false); }
    OPEN.with(|o| {
        let mut o = o.borrow_mut();
        let Some((parent, _)) = o.last() else { return Trace(false) };
        let child = parent.start_child(op, desc);
        o.push((child.into(), desc.to_string()));
        Trace(true)
    })
}

/// `METHOD host/path` for an HTTP span, ids in the path replaced by `*` (so the same call groups together, and no ids leave).
pub fn http_desc(method: &str, url: &str) -> String {
    let Some((scheme_host, rest)) = url.split_once("://").map(|(_, r)| r.split_once('/').unwrap_or((r, ""))) else { return method.into() };
    let path = rest.split(['?', '#']).next().unwrap_or("");
    let path: Vec<&str> = path.split('/').map(|seg| if seg.len() >= 8 && seg.chars().any(|c| c.is_ascii_digit()) || seg.contains('@') || seg.contains('%') { "*" } else { seg }).collect();
    format!("{method} {scheme_host}/{}", path.join("/"))
}

/// Reports an error: something went wrong that should not have.
pub fn error(msg: &str) { send(msg, Level::Error) }

/// Reports a warning: something failed but the app carried on (a request the user started, ...).
pub fn warning(msg: &str) { send(msg, Level::Warning) }

/// Settings > Development's test button: one event and one log line, no repeat limit. False when reporting is off.
pub fn test() -> bool {
    if !enabled() { return false; }
    note("telemetry: test log line from Settings > Development");
    Hub::main().capture_message("Test error from Settings > Development", Level::Error);
    true
}

fn send(msg: &str, level: Level) {
    if !enabled() { return; }
    let msg = scrub(msg);
    if !first_in_a_while(&msg, Instant::now()) { return; }
    // The job it happened in, and its trace: GlitchTip shows the error inside that transaction.
    let (job, trace) = current();
    let mut e = Event { message: Some(msg), level, ..Default::default() };
    if let Some(j) = job { e.tags.insert("job".into(), j); }
    if let Some(t) = trace { e.contexts.insert("trace".into(), t.into()); }
    if let Some(t) = std::thread::current().name() { e.tags.insert("thread".into(), t.into()); }
    Hub::main().capture_event(e);
}

/// False when the same text was sent within `REPEAT_GAP`.
fn first_in_a_while(msg: &str, now: Instant) -> bool {
    static SEEN: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|p| p.into_inner());
    let seen = g.get_or_insert_with(HashMap::new);
    seen.retain(|_, t| now.duration_since(*t) < REPEAT_GAP);
    if seen.contains_key(msg) { return false; }
    seen.insert(msg.to_string(), now);
    true
}

/// `text` without anything personal: e-mail addresses become `<addr>`, URLs keep only scheme and host, bearer tokens and
/// long token-like words (JWTs, Webex ids, keys) become `<token>`; on one line, at most `MAX_CHARS` characters.
pub fn scrub(text: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut after_bearer = false;
    for w in text.split_whitespace() {
        let word = if after_bearer {
            "<token>".to_string()
        } else if let Some(at) = w.find("://") {
            let host_end = w[at + 3..].find(['/', '?', '#', '"', '\'', ')', ',']).map_or(w.len(), |i| at + 3 + i);
            let host = &w[..host_end];
            // empty, or user:password@host
            if host[at + 3..].is_empty() || host[at + 3..].contains('@') { "<url>".into() }
            else if host_end < w.len() { format!("{host}/…") } else { host.to_string() }
        } else if w.contains('@') {
            "<addr>".into()
        } else {
            mask_tokens(w)
        };
        after_bearer = w.eq_ignore_ascii_case("bearer");
        out.push(word);
    }
    out.join(" ").chars().take(MAX_CHARS).collect()
}

/// `w` with every token-like run replaced by `<token>`; runs end at JSON or other punctuation, so `{"kmsMessages":["eyJ…"]}`
/// loses its token too.
fn mask_tokens(w: &str) -> String {
    let is_tok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '=' | '+' | '/');
    let (mut out, mut run) = (String::new(), String::new());
    for c in w.chars().chain(std::iter::once('\0')) {
        if is_tok(c) { run.push(c); continue; }
        out.push_str(if token_like(&run) { "<token>" } else { &run });
        run.clear();
        if c != '\0' { out.push(c); }
    }
    out
}

/// 32+ characters of base64 / hex / JWT alphabet with digits in them: a key, token or id rather than a word.
fn token_like(w: &str) -> bool {
    let w = w.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}'));
    w.len() >= 32 && w.chars().any(|c| c.is_ascii_digit())
        && w.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '=' | '+' | '/'))
}

/// Builds the transport for a DSN; the flag stops it (set when the client is turned off or replaced).
struct UreqFactory(Arc<AtomicBool>);

impl TransportFactory for UreqFactory {
    fn create_transport_with_options(&self, options: TransportOptions) -> Arc<dyn Transport> { Arc::new(UreqTransport::new(options, self.0.clone())) }
}

/// Envelopes queued to one worker thread, which posts them to the envelope endpoint; `flush` waits for the queue to empty.
struct UreqTransport {
    tx: Mutex<Option<mpsc::SyncSender<Envelope>>>,
    pending: Arc<(Mutex<usize>, Condvar)>,
    /// Set by `shutdown`, or at once when the client is turned off or replaced: the worker drops what is still queued
    /// instead of posting it.
    stopped: Arc<AtomicBool>,
}

impl UreqTransport {
    fn new(o: TransportOptions, stopped: Arc<AtomicBool>) -> Self {
        let (tx, rx) = mpsc::sync_channel::<Envelope>(QUEUE);
        let pending = Arc::new((Mutex::new(0usize), Condvar::new()));
        let url = o.dsn.envelope_api_url().to_string();
        let auth = o.dsn.to_auth(Some(&o.user_agent)).to_string();
        let p = pending.clone();
        let stop = stopped.clone();
        let spawned = std::thread::Builder::new().name("telemetry".into()).spawn(move || {
            let agent = crate::cloud::tls::agent_for(&url).timeout(Duration::from_secs(15)).build();
            for env in rx {
                let mut body = vec![];
                // The stop flag is read right before the post: one set while the envelope was serialised still holds it back.
                if env.to_writer(&mut body).is_ok() && !stop.load(Ordering::Relaxed) {
                    // Failures are dropped: reporting must never get in the way, and logging them would loop back here.
                    let _ = agent.post(&url).set("X-Sentry-Auth", &auth).set("Content-Type", "application/x-sentry-envelope").send_bytes(&body);
                }
                let (n, cv) = &*p;
                let mut n = n.lock().unwrap_or_else(|e| e.into_inner());
                *n = n.saturating_sub(1);
                cv.notify_all();
            }
        });
        UreqTransport { tx: Mutex::new(spawned.ok().map(|_| tx)), pending, stopped }
    }
}

impl Transport for UreqTransport {
    fn send_envelope(&self, envelope: Envelope) {
        let tx = self.tx.lock().unwrap_or_else(|e| e.into_inner());
        let Some(tx) = tx.as_ref() else { return };
        let (n, _) = &*self.pending;
        *n.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        if tx.try_send(envelope).is_err() { // queue full or worker gone: dropped
            let mut n = n.lock().unwrap_or_else(|e| e.into_inner());
            *n = n.saturating_sub(1);
        }
    }

    fn flush(&self, timeout: Duration) -> bool {
        let (n, cv) = &*self.pending;
        let g = n.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = cv.wait_timeout_while(g, timeout, |n| *n > 0).unwrap_or_else(|e| e.into_inner());
        *g == 0
    }

    fn shutdown(&self, timeout: Duration) -> bool {
        let done = self.flush(timeout);
        self.stopped.store(true, Ordering::Relaxed);
        self.tx.lock().unwrap_or_else(|e| e.into_inner()).take(); // ends the worker
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_removes_addresses_urls_and_tokens() {
        let s = scrub("GET https://conv-a.example.com/conversation/api/v1/spaces/abc?x=1 → 404 for a.person@example.com");
        assert_eq!(s, "GET https://conv-a.example.com/… → 404 for <addr>");
        assert_eq!(scrub("Authorization: Bearer abc.def.ghi failed"), "Authorization: Bearer <token> failed");
        assert_eq!(scrub("id Y2lzY29zcGFyazovL3VzL1JPT00vMTIzNDU2Nzg5 gone"), "id <token> gone");
        assert_eq!(scrub("https://user:pw@host.example.com/x"), "<url>");
        assert_eq!(scrub("call: ice state\nconnected"), "call: ice state connected");
        assert_eq!(scrub("an ordinary sentence with somewhatlongwordsthatarenotatokenatall"), "an ordinary sentence with somewhatlongwordsthatarenotatokenatall");
        assert_eq!(scrub(&"x ".repeat(500)).chars().count(), MAX_CHARS);
        assert_eq!(scrub(r#"POST kms/messages -> {"kmsMessages":["eyJhbGciOiJkaXIiLCJlbmMiOiJBMjU2R0NNIn0.abc123def456ghi789"]}"#),
            r#"POST kms/messages -> {"kmsMessages":["<token>"]}"#);
    }

    #[test]
    fn the_same_message_is_sent_once_in_a_while() {
        let t = Instant::now();
        assert!(first_in_a_while("telemetry test: boom", t));
        assert!(!first_in_a_while("telemetry test: boom", t + Duration::from_secs(10)));
        assert!(first_in_a_while("telemetry test: other", t));
        assert!(first_in_a_while("telemetry test: boom", t + REPEAT_GAP + Duration::from_secs(1)));
    }

    #[test]
    fn the_transport_posts_an_envelope_and_flushes() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let got = std::thread::spawn(move || {
            let (mut c, _) = server.accept().unwrap();
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = vec![0u8; 64 * 1024];
            let mut req = String::new();
            while !req.contains("telemetry transport test") {
                let n = c.read(&mut buf).unwrap();
                if n == 0 { break; }
                req.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}");
            req
        });
        let mut o = sentry::ClientOptions::default();
        o.dsn = Some(format!("http://publickey@127.0.0.1:{port}/7").parse().unwrap());
        let t = UreqFactory(Arc::new(AtomicBool::new(false))).create_transport_with_options(TransportOptions::try_from_client_options(&o).unwrap());
        let mut e = Event::new();
        e.message = Some("telemetry transport test".into());
        t.send_envelope(Envelope::from(e));
        assert!(t.flush(Duration::from_secs(5)), "the queue drains");
        let req = got.join().unwrap();
        assert!(req.starts_with("POST /api/7/envelope/ "), "{req}");
        assert!(req.contains("sentry_key=publickey") && req.contains("application/x-sentry-envelope"));
        assert!(t.shutdown(Duration::from_secs(1)));
    }

    #[test]
    fn http_spans_name_the_call_without_ids() {
        assert_eq!(http_desc("GET", "https://conv-a.example.com/conversation/api/v1/conversations/0f3c2a10-1111-2222-3333-444455556666/activities?limit=40"),
            "GET conv-a.example.com/conversation/api/v1/conversations/*/activities");
        assert_eq!(http_desc("POST", "https://x.example.com/people/a%40example.com"), "POST x.example.com/people/*");
        assert_eq!(http_desc("GET", "https://x.example.com"), "GET x.example.com/");
        assert!(!enabled() && !span("http.client", "GET x").0, "no spans while off");
    }

    #[test]
    fn log_levels_come_from_the_words() {
        assert_eq!(classify("images: 1 decrypted, 0 failed"), Lvl::Info);
        assert_eq!(classify("images: 0 decrypted, 2 failed"), Lvl::Warn);
        assert_eq!(classify("thumbnail upload failed: x"), Lvl::Warn);
        assert_eq!(classify("http 429 from host: request timed out"), Lvl::Warn);
        assert_eq!(classify("call: ice error"), Lvl::Warn);
        assert_eq!(classify("CONNECT FAILED: no route"), Lvl::Error);
        assert_eq!(classify("connected, entering job loop"), Lvl::Info);
        assert_eq!(classify("calls: 0 loci, 0 active call(s) joined"), Lvl::Info);
    }

    #[test]
    fn nothing_is_sent_in_tests() {
        let s = serde_json::json!({ KEY_ON: true, KEY_DSN: "https://k@glitchtip.example.com/1" });
        assert_eq!(configure(&s), Status::Offline);
        assert!(!enabled());
    }

    #[test]
    fn settings_and_the_env_var_pick_the_dsn() {
        use serde_json::json;
        let dsn = "https://k@glitchtip.example.com/1";
        assert_eq!(wanted(&json!({}), None), None);
        assert_eq!(wanted(&json!({ KEY_DSN: dsn }), None), None, "off until switched on");
        assert_eq!(wanted(&json!({ KEY_ON: true, KEY_DSN: "  " }), None), None, "on without a DSN");
        assert_eq!(wanted(&json!({ KEY_ON: true, KEY_DSN: dsn }), None), Some(Wanted { dsn: dsn.into(), logs: true, traces: 1.0, from_env: false }));
        assert_eq!(wanted(&json!({ KEY_ON: true, KEY_DSN: dsn, KEY_LOGS: false }), None).map(|w| w.logs), Some(false));
        let env = wanted(&json!({}), Some("https://e@env.example.com/2".into())).unwrap();
        assert!(env.from_env && env.dsn == "https://e@env.example.com/2", "the variable wins, even with the switch off");
        assert_eq!(wanted(&json!({ KEY_ON: true, KEY_DSN: dsn }), Some(String::new())), None, "an empty variable turns it off");
    }
}
