//! Starting a session: the job loop, the connection trace, service defaults, policies and forced token renewal.
use super::*;

pub fn start(token: String, device: Option<String>, kms_src: Option<(String, String)>) -> Client {
    let (tx, jobs) = channel::<Job>();
    let mut jobs = super::job_queue::JobQueue::new(jobs);
    let (out, from_cloud) = channel::<Resp>();
    // Every answer / live event wakes the UI as it arrives. Ends when the session's senders are gone or the UI dropped the client.
    let (to_ui, rx) = channel::<Resp>();
    std::thread::spawn(move || forward(from_cloud, to_ui, crate::ui::wake));
    let job_tx = tx.clone();
    // A new session: earlier sockets / job loops end, the socket takes this bearer.
    let gen = SESSION_GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    if let Ok(mut t) = LIVE_TOKEN.write() { *t = token.clone(); }
    if let Ok(mut r) = REFRESH_SRC.write() { *r = kms_src.clone(); }
    super::crypto::forget_key_misses();
    std::thread::spawn(move || {
        let (kms_tx, kms_rx) = channel::<String>();
        super::net::start_monitor(); // network changes: fresh connection pools, the socket reconnects (cloud/net.rs)
        let agent = super::net::session_agent();
        // The key service gets its own reduced-scope token; fall back to the main one.
        let kms_token = kms_src.and_then(|(r, base)| match crate::cloud::auth::refresh_kms(&r, &base) {
            Ok(t) => { dbg_conn("got KMS-scoped token"); Some(t.access) }
            Err(e) => { dbg_conn(&format!("KMS token refresh failed: {e}")); None }
        }).unwrap_or_else(|| token.clone());
        let kms_loop = kms_tx.clone();
        let mut s = Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, img_jobs: vec![], images_done: Default::default(), uuids: HashMap::new(), avatars_done: Default::default(), my_email: String::new(), kms_loop, kms_token, agent, token, svc: defaults(), device: String::new(), user: String::new(),
            kms: None, keys: HashMap::new(), kms_rx, spaces: HashMap::new(), out: out.clone(), cover: String::new(), calls: Default::default(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
        let trace = crate::platform::telemetry::transaction("connect", "cloud.connect");
        if let Err(e) = s.connect(device, job_tx, kms_tx, gen) { trace.failed(&e); dbg_conn(&format!("CONNECT FAILED: {e}")); crate::platform::telemetry::error(&format!("connect failed: {e}")); let _ = out.send(Resp::AuthFailed(e)); return; }
        drop(trace);
        dbg_conn("connected, entering job loop");
        // A timed loop: periodic work (presence renewal) and the end of a replaced session.
        let renew_ms = PRESENCE_RENEW_SECS as i64 * 1000;
        let mut renew_presence = keepalive_now() + renew_ms;
        // Running / upcoming meetings: at start and every ~36 min (cloud/polls.rs).
        let loci_every = Duration::from_secs(polls::loci_period_s());
        let mut loci_at = Instant::now();
        // Missed chat events: a catch-up every 40–50 min, on focus and every 5 min without focus (cloud/chat_watch.rs). The device registration: refreshed every 20–24 h,
        // like the official client (the sign-in's registration was the first).
        let mut watch = super::chat_watch::Watch::new(Instant::now(), session::server_date_ms(), backoff::jitter());
        let mut refresh_at = Instant::now() + session::refresh_wait(true, backoff::jitter());
        // The user's writes that failed because the network was gone (cloud/offline.rs).
        let mut parked: super::net::Pending<super::offline::Parked> = Default::default();
        loop {
            if !session_current(gen) { dbg_conn("session replaced, job loop ends"); break }
            // After a network change the agent is a new one: no request reuses a dead keep-alive connection (cloud/net.rs).
            s.agent = super::net::session_agent();
            // A 401 renewed the bearer inside `http()`: later requests (and threads cloning `s.token`) use the new one.
            let live = live_token();
            if !live.is_empty() && live != s.token { if s.kms_token == s.token { s.kms_token = live.clone(); } s.token = live; }
            // The periodic work below (each part may send requests) waits while a call request / Locus event is queued: it
            // runs on the next turn, after the call job.
            if !jobs.urgent_waiting() {
                // My writes whose live event didn't arrive in time: their space's newest page is loaded (the fallback, see after_write).
                if let Err(e) = s.echo_overdue() { dbg_conn(&format!("fallback reload failed: {}", crate::cloud::report::failure_log(&e))); }
                s.keepalive_tick(); // my own Active heartbeat (cloud/keepalive.rs)
                if Instant::now() >= refresh_at { refresh_at = Instant::now() + session::refresh_wait(s.refresh_device(gen), backoff::jitter()); }
                s.list_reload_due(); // a team / archive change elsewhere: one debounced list reload (cloud/live_list/)
                if Instant::now() >= loci_at {
                    loci_at = Instant::now() + loci_every;
                    let trace = crate::platform::telemetry::transaction("poll meetings", "cloud.request");
                    if let Err(e) = s.meetings() { trace.failed(&e); dbg_conn(&format!("meetings poll failed: {}", http_status(&e).map_or("transport".into(), |c| c.to_string()))); }
                }
                // Presence renewal on its own clock: checked on every turn, not only when the queue was idle for a second (a busy
                // session starved it for hours). Contacts whose subscription lapsed or was dropped are subscribed with `refresh`,
                // which makes the server push their current state again (cloud/people/subs.rs).
                if presence_renew_due(renew_presence, keepalive_now()) {
                    renew_presence = keepalive_now() + renew_ms;
                    let _trace = crate::platform::telemetry::transaction("renew presence subscriptions", "cloud.request");
                    let mut want = s.presence_people();
                    want.extend(s.extra_people()); // people followed outside the spaces (cloud/presence_sub.rs)
                    s.subscribe_presence(&want);
                }
            }
            // Writes that waited for the network too long fail now, as they would have at once before.
            for p in parked.expired(Instant::now()) {
                super::offline::show(&p.req, Some(&p.err));
                let (ui, log) = super::report::report(true, &p.err);
                dbg_conn(&format!("gave up waiting for the network: {log}"));
                if let Some(m) = ui { if out.send(Resp::Error(m)).is_err() { break; } }
            }
            // A waiting write goes out again when the network is back or its wait is over (call jobs first).
            let retry = if jobs.urgent_waiting() { None } else { parked.due(Instant::now(), super::net::restored()) };
            let since = retry.as_ref().map(|(_, t)| *t);
            // Call requests and Locus events first (job_queue.rs), the rest in arrival order.
            let job = if let Some((p, _)) = retry { Job::Ui(p.req) } else { match jobs.next(Duration::from_secs(1)) {
                // a write while others wait for the network goes behind them: the order is kept
                Ok(Job::Ui(r)) if !parked.is_empty() && super::offline::copy(&r).is_some() => {
                    super::offline::show(&r, None);
                    let now = Instant::now();
                    parked.park(super::offline::Parked { req: r, err: crate::trq!("No connection to Webex.").into_owned() }, now, now);
                    continue
                }
                Ok(j) => j,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    super::http_meter::tick(); // the request summary, every 5 min with the debug log on
                    s.presence_recheck(); // a call / meeting / DND whose end passed without an update
                    s.chat_watch(&mut watch, gen); // only with an empty queue: a delivered activity may still wait in it
                    continue
                }
                Err(_) => break,
            } };
            let copy = if let Job::Ui(r) = &job { super::offline::copy(r) } else { None };
            if let Job::Ui(Req::Call(c)) = &job { dbg_conn(&format!("call: {} job starts (t={} ms, {} other jobs waiting)", super::call_log::req_word(c), super::call_log::mono_ms(), jobs.waiting())); }
            let user = super::report::user_started(&job);
            let (name, op) = super::report::job_name(&job);
            let trace = crate::platform::telemetry::transaction(&name, op);
            let r = match job {
                Job::Ui(Req::Token { access, kms }) => { s.renew_token(access, kms); Ok(()) }
                // Back after a reconnect (sleep, network): statuses changed meanwhile without an event. Like the desktop client
                // (mercury lost / restored, resumed from sleep) nothing counts as subscribed any more, and everyone is
                // subscribed again right away, with `refresh`.
                Job::Catchup(since) => { s.subs.forget_all(); renew_presence = keepalive_now(); s.catchup(since) }
                Job::Ui(Req::Spaces) => s.spaces(),
                Job::Ui(Req::Messages(id)) => { s.register_typing(&id); let r = s.messages(&id); s.publish_typing(&id); if r.is_err() { let _ = s.out.send(Resp::MessagesFailed(id.clone())); } r } // shown: receive its typing (cloud/typing.rs)
                Job::Ui(Req::Typing(id)) => s.send_typing(&id),
                Job::Typing(d) => { s.typing_event(&d); Ok(()) }
                Job::TypingTtl(id, ttl) => { s.typing_ttl(&id, ttl); Ok(()) }
                Job::Ui(Req::Send(id, text)) => s.send(&id, &text).and_then(|_| after_write(&mut s, &id)),
                Job::Ui(Req::Meetings) => s.meetings(),
                Job::Ui(Req::Delete(id, m)) => s.delete(&id, &m).and_then(|_| after_write(&mut s, &id)),
                Job::Ui(Req::Ack(id, m)) => s.ack(&id, &m),
                Job::Ui(Req::React(id, m, n)) => s.react(&id, &m, &n).and_then(|_| after_write(&mut s, &id)),
                Job::Ui(Req::FullImage(k)) => s.full_image(&k),
                Job::Ui(Req::MessagesBefore(id)) => s.older_messages(&id),
                Job::Ui(Req::Unreact(id, r)) => s.unreact(&id, &r).and_then(|_| after_write(&mut s, &id)),
                Job::Ui(Req::ReactorNames(id, msg)) => s.reactor_names(&id, &msg),
                Job::Ui(Req::Favorite(id, on)) => s.favorite(&id, on).and_then(|_| s.spaces()),
                Job::Ui(Req::Hide(id)) => s.hide(&id).and_then(|_| s.spaces()),
                Job::Ui(Req::Leave(id)) => s.leave(&id).and_then(|_| s.spaces()),
                Job::Ui(Req::Rename(id, t)) => s.rename(&id, &t).and_then(|_| s.spaces()),
                Job::Ui(Req::AddPerson(id, p)) => s.add_person(&id, &p).and_then(|_| s.spaces()),
                Job::Ui(Req::Direct { who, text, invite }) => s.direct_with(&who, &text, invite).map(|_| ()),
                Job::Ui(Req::Group { title, who, text }) => s.group_with(title.as_deref(), &who, &text).map(|_| ()),
                Job::Ui(Req::DirectorySearch(q)) => s.directory_search(&q),
                Job::Directory(d) => { s.directory_event(&d); Ok(()) }
                Job::Ui(Req::SearchMessages(q)) => s.search_messages(&q),
                Job::Search(d) => { s.search_event(&d); Ok(()) }
                Job::Activity(a) => s.incoming(&a),
                Job::Presence(d) => { s.presence_event(&d); Ok(()) }
                Job::Ui(Req::Call(c)) => s.call_req(c),
                Job::Ui(Req::SendGif { space, url, title, width, height }) => s.send_gif(&space, &url, &title, width, height).and_then(|_| after_write(&mut s, &space)),
                Job::Ui(Req::Post { space, text, markdown, mentions, kind }) => {
                    s.post_rich(&space, &text, markdown, &mentions, kind.parent()).and_then(|_| after_write(&mut s, &space))
                }
                Job::Locus(d) => s.locus_event(&d),
                Job::Ui(Req::SetPresence { status, ttl }) => { s.keep.on_manual(&status, ttl, keepalive_now()); s.set_presence(&status, ttl) }
                Job::Ui(Req::SetFeature { key, val }) => s.set_feature(&key, val),
                Job::Ui(Req::SetDisplayName(name)) => s.set_display_name(&name),
                Job::Ui(Req::SendFiles(r)) => s.send_files(r),
                Job::Ui(Req::DownloadFile { key, path, then }) => s.download_file(&key, &path, then),
                Job::Ui(Req::Flag { space, msg, on, flag_url }) => s.flag(&space, &msg, on, &flag_url),
                Job::Ui(Req::Flags) => s.flags_load(),
                Job::Ui(Req::MarkUnread { space, msg }) => s.mark_unread(&space, &msg),
                Job::Ui(Req::PostQuote { space, text, markdown, mentions, quoted_html, quoted_text, quoted_files, author, author_email, parent }) =>
                    s.post_quote(&space, &text, markdown, &mentions, &quoted_html, &quoted_text, &quoted_files, &author, &author_email, parent.as_deref()).and_then(|_| after_write(&mut s, &space)),
                Job::Ui(Req::CallHistory) => s.call_history(),
                Job::Ui(Req::DeleteCalls(ids)) => s.delete_calls(&ids),
                Job::Ui(Req::Calendar) => s.calendar(),
                Job::Ui(Req::Schedule(r)) => s.schedule(&r),
                Job::Ui(Req::PersonalRoom) => s.personal_room(),
                Job::Ui(Req::PersonInfo { id, email }) => s.person_info(&id, &email),
                Job::Ui(Req::SpaceOp(op)) => s.space_op(op),
            };
            // A write that never reached the service waits for the network (cloud/offline.rs) instead of failing.
            let r = match (r, copy) {
                (Err(e), Some(c)) if super::offline::waits(&c, &e, super::net::socket_up()) => {
                    dbg_conn(&format!("write waits for the network ({} waiting): {}", parked.len() + 1, super::report::failure_log(&e)));
                    super::offline::show(&c, None);
                    let (now, p) = (Instant::now(), super::offline::Parked { req: c, err: e });
                    match since { Some(t) => parked.again(p, t, now), None => parked.park(p, now, now) }
                    drop(trace);
                    continue
                }
                (r, _) => { if since.is_some() { parked.done(Instant::now()); } r }
            };
            // What followed a write that went out failed: the write is done, the echo fallback reloads the space later.
            let r = match r { Err(e) if e.starts_with(super::offline::AFTER_WRITE) => { dbg_conn(&super::report::report(false, &e).1); Ok(()) } r => r };
            // background failures only reach the debug log; the user's own actions get a short message (report.rs)
            if let Err(e) = r {
                trace.failed(&e);
                let (ui, log) = super::report::report(user, &e);
                dbg_conn(&log);
                if ui.is_some() { crate::platform::telemetry::warning(&log); } // a failed action the user started
                if let Some(m) = ui { if out.send(Resp::Error(m)).is_err() { break; } }
            }
        }
    });
    Client { tx, rx }
}

/// `after_write` with its error marked (cloud/offline.rs `AFTER_WRITE`): the write itself went out, so it is never repeated.
fn after_write(s: &mut Session, space: &str) -> Result<(), String> { s.after_write(space).map_err(|e| format!("{}{e}", super::offline::AFTER_WRITE)) }

/// Hands every cloud answer / live event to the UI and wakes it at once (no batching).
pub(super) fn forward(from_cloud: Receiver<Resp>, to_ui: Sender<Resp>, wake: impl Fn()) {
    for r in from_cloud { if to_ui.send(r).is_err() { break } wake(); }
}

/// Unix ms now (the keepalive's clock).
pub(super) fn keepalive_now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }

/// Whether the diagnostic logs are written: only when the environment variable `WEBOX_DEBUG_LOG` is `1` (read once).
pub fn debug_log_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("WEBOX_DEBUG_LOG").is_ok_and(|v| v == "1"))
}

/// Connection diagnostics → `connect-debug.log` in the settings folder (`%APPDATA%\WebOx`, `~/.config/webox`,
/// `~/Library/Application Support/WebOx`), only when `WEBOX_DEBUG_LOG=1` (off by default). Each line starts with the
/// UTC time of day (hh:mm:ss.mmm).
pub fn dbg_conn(s: &str) {
    use crate::platform::telemetry as t;
    dbg_line(if t::enabled() { t::classify(s) } else { t::Lvl::Info }, s) // the level only matters when reporting is on
}

/// A chatty `dbg_conn` line (every live event, every image batch): written the same way, but only sent to GlitchTip as a
/// log when its level is set to Debug.
pub fn dbg_verbose(s: &str) { dbg_line(crate::platform::telemetry::Lvl::Debug, s) }

fn dbg_line(lvl: crate::platform::telemetry::Lvl, s: &str) {
    crate::platform::telemetry::note_at(lvl, s); // a log + breadcrumb in GlitchTip (when reporting is on)
    // call events also go to the always-on call log (call_log.rs), with or without the debug log
    if s.starts_with("call:") { crate::cloud::call_log::write(s); }
    if !debug_log_enabled() { return; }
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; o.mode(0o600); } // the trace names spaces, people and hosts
    if let Ok(mut f) = o.open(crate::system::config_dir().join("connect-debug.log")) {
        let ms = keepalive_now().rem_euclid(86_400_000);
        let _ = writeln!(f, "{:02}:{:02}:{:02}.{:03} {s}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    }
}

pub(super) fn defaults() -> HashMap<String, String> {
    [("conversation", "https://conv-a.wbx2.com/conversation/api/v1"), ("wdm", "https://wdm-a.wbx2.com/wdm/api/v1"),
     ("encryption", "https://encryption-a.wbx2.com/encryption/api/v1"), ("locus", "https://locus-a.wbx2.com/locus/api/v1"),
     ("apheleia", "https://apheleia-a.wbx2.com/apheleia/api/v1")]
        .into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

pub(super) fn st(v: &Value, k: &str) -> String { v[k].as_str().unwrap_or("").to_string() }

pub const COVER_POLICY: &str = "cover-image-selection";
pub const COVER_MAX_BYTES: u64 = 10 * 1024 * 1024; // cover download size cap

/// Finds a policy either as `{"<name>": "<value>"}` or as `{"…": "<name>", "value": "<value>"}`, anywhere in the device answer.
pub fn find_policy(v: &Value, name: &str) -> Option<String> {
    match v {
        Value::Object(m) => {
            if let Some(s) = m.get(name).and_then(Value::as_str) { return Some(s.to_string()); }
            if m.values().any(|x| x.as_str() == Some(name)) {
                if let Some(s) = m.get("value").and_then(Value::as_str) { return Some(s.to_string()); }
            }
            m.values().find_map(|x| find_policy(x, name))
        }
        Value::Array(a) => a.iter().find_map(|x| find_policy(x, name)),
        _ => None,
    }
}

/// `http()`'s error for a 404 ("PUT <url> → 404 …"): the saved device registration no longer exists.
pub(crate) fn device_gone(err: &str) -> bool { http_status(err) == Some(404) }
/// The HTTP status in an `http()` error ("GET <url> → 401 …").
pub(crate) fn http_status(err: &str) -> Option<u16> { err.split(" → ").nth(1)?.split_whitespace().next()?.parse().ok() }

/// Where a forced renewal gets its refresh token (refresh token, idbroker base); set by `start()` and
/// `Req::Token`.
pub(super) static REFRESH_SRC: std::sync::RwLock<Option<(String, String)>> = std::sync::RwLock::new(None);
pub(super) static LAST_FORCED: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
/// A bearer after a 401 with `old`: the one another request already renewed, else a fresh one (at most one renewal per
/// 30 s, so a burst of 401s - or a refresh token that no longer works - doesn't hammer the identity service).
pub(super) fn force_refresh(old: &str) -> Option<String> {
    let live = live_token();
    if !live.is_empty() && live != old { return Some(live) }
    {
        let mut last = LAST_FORCED.lock().ok()?;
        if last.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) { return None }
        *last = Some(Instant::now());
    }
    let (r, base) = REFRESH_SRC.read().ok()?.clone()?;
    match crate::cloud::auth::refresh(&r, &base, "") {
        Ok(t) => { if let Ok(mut l) = LIVE_TOKEN.write() { *l = t.access.clone(); } Some(t.access) }
        Err(e) => { dbg_conn(&format!("forced renewal after 401 failed: {}", crate::cloud::report::failure_log(&e))); None }
    }
}

/// The sign-in token is only ever sent to Webex's own servers.
pub fn webex_host(url: &str) -> bool { url_host(url, &["https"]).is_some_and(|h| WEBEX_DOMAINS.iter().any(|d| subdomain_of(&h, d))) }
/// Webex's own domains (only hosts below them count, not the bare domain).
pub(super) const WEBEX_DOMAINS: [&str; 3] = ["wbx2.com", "webex.com", "ciscospark.com"];
/// The public REST API (`meetcall::HYDRA`): the one bare host outside `WEBEX_DOMAINS` that gets the bearer.
pub(super) const HYDRA_HOST: &str = "webexapis.com";

/// The lower-case host a URL really connects to, parsed the way the HTTP client (ureq, url crate) parses it; `None` unless
/// the scheme is one of `schemes`, there is no user name / password and the port is the scheme's default. Cutting the text
/// at the first `/` is not enough: `https://evil.tld?.webex.com`, `…#.webex.com`, `…\.webex.com` and
/// `https://a.webex.com@evil.tld/` all connect to evil.tld.
pub(super) fn url_host(url: &str, schemes: &[&str]) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    if !schemes.contains(&u.scheme()) || !u.username().is_empty() || u.password().is_some() || u.port().is_some() { return None }
    u.host_str().map(str::to_ascii_lowercase).filter(|h| !h.is_empty())
}
/// `host` lies below `domain` (dot boundary, the bare domain itself doesn't count).
pub(super) fn subdomain_of(host: &str, domain: &str) -> bool { host.strip_suffix(domain).is_some_and(|p| p.len() > 1 && p.ends_with('.')) }
pub(super) fn hhmm(iso: &str) -> String { iso.get(11..16).unwrap_or(iso).to_string() }
/// "HH:MM" of an ISO timestamp in the system time zone; [`hhmm`] (as written) when it doesn't parse.
pub(super) fn local_hhmm(iso: &str) -> String {
    let Some(ms) = crate::i18n::parse_iso_ms(iso) else { return hhmm(iso) };
    let secs = ms.div_euclid(1000);
    let p = crate::i18n::parts(secs + crate::i18n::local_offset_secs(secs) as i64);
    format!("{:02}:{:02}", p.hour, p.minute)
}

#[cfg(test)]
mod renew_tests {
    use super::super::presence_renew_due;

    #[test]
    fn renewal_on_the_wall_clock() {
        let at = 1_000_000_000_000;
        assert!(!presence_renew_due(at, at - 1));
        assert!(presence_renew_due(at, at));
        assert!(presence_renew_due(at, at + 10 * 3_600_000), "after a night asleep: at once");
        assert!(!presence_renew_due(at, at - 540_000), "planned one period ahead");
        assert!(presence_renew_due(at, at - 540_001), "clock set back: don't wait for hours");
    }
}

#[cfg(test)]
mod hhmm_tests {
    use super::local_hhmm;

    #[test]
    fn meeting_start_is_local_time() {
        let iso = "2026-11-13T15:48:23.000Z";
        let secs = crate::i18n::parse_iso_ms(iso).unwrap() / 1000;
        let p = crate::i18n::parts(secs + crate::i18n::local_offset_secs(secs) as i64);
        assert_eq!(local_hhmm(iso), format!("{:02}:{:02}", p.hour, p.minute));
        assert_eq!(local_hhmm("soon"), "soon");
    }
}

#[cfg(test)]
mod host_tests {
    use super::{url_host, webex_host};

    #[test]
    fn real_webex_hosts_pass() {
        for u in ["https://conv-a.wbx2.com/conversation/api/v1", "https://idbroker-eu.webex.com/idb", "https://x.ciscospark.com", "https://LOCUS-A.WBX2.COM/locus", "https://conv-a.wbx2.com:443/x"] {
            assert!(webex_host(u), "{u}");
        }
    }

    /// The text after `https://` up to the first `/` is not the host the client connects to.
    #[test]
    fn look_alike_urls_are_refused() {
        for u in ["https://evil.tld?.webex.com", "https://evil.tld#.webex.com", "https://evil.tld\\.webex.com", "https://a.webex.com@evil.tld/",
            "https://u:p@a.webex.com/", "https://a.webex.com:8443/", "http://a.webex.com/", "https://webex.com/", "https://evilwebex.com/",
            "https://a.webex.com.evil.tld/", "webex.com", "", "https://[::1]/"] {
            assert!(!webex_host(u), "{u}");
        }
    }

    #[test]
    fn url_host_is_the_connected_host() {
        assert_eq!(url_host("https://evil.tld?.webex.com", &["https"]).as_deref(), Some("evil.tld"));
        assert_eq!(url_host("https://A.Webex.COM/x", &["https"]).as_deref(), Some("a.webex.com"));
        assert_eq!(url_host("http://media.giphy.com:80/x", &["http"]).as_deref(), Some("media.giphy.com"));
        assert_eq!(url_host("ftp://a.webex.com/", &["https"]), None);
    }
}
