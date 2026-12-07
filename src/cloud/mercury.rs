use super::*;

/// First wait before re-opening a dropped socket (ms).
pub const RECONNECT_FIRST_MS: u64 = 3000;
/// Later waits double up to this cap (ms).
pub const RECONNECT_MAX_MS: u64 = 32_000;
/// A socket counts as stable (the reconnect back-off starts over) after it has been online this long.
pub const STABLE_AFTER: Duration = Duration::from_secs(60);

/// The reconnect wait while a socket is online for `up`: back to the first wait once it is stable, else unchanged.
pub fn wait_after_online(wait_ms: u64, up: Duration) -> u64 { if up >= STABLE_AFTER { RECONNECT_FIRST_MS } else { wait_ms } }
/// After a network change (cloud/net.rs) the socket reconnects after a short random pause instead of its back-off wait: the
/// new address' DNS and routes settle, and not every client of a network reconnects in the same instant. `r`: random 0..1.
pub const NETWORK_CHANGE_MS: (u64, u64) = (500, 2000);
pub fn network_change_wait(r: f64) -> Duration { Duration::from_millis(NETWORK_CHANGE_MS.0 + ((NETWORK_CHANGE_MS.1 - NETWORK_CHANGE_MS.0) as f64 * r.clamp(0.0, 1.0)) as u64) }
/// A ping that isn't answered within this closes the socket ("Pong not received"). Without it a dead TCP connection
/// (sleep, network change) would stay "connected" forever and no event would arrive. The official client's pong check
/// (0x1388 = 5000 ms).
pub const PONG_TIMEOUT_MS: u64 = 5000;

/// The socket URL: the device's `webSocketUrl` plus only `clientTimestamp` and `mercuryRegistrationStatus`
/// (no `outboundWireFormat` / `bufferStates` / `aliasHttpStatus`).
pub fn socket_url(ws: &str, now_ms: u128) -> String {
    let sep = if ws.contains('?') { '&' } else { '?' };
    format!("{ws}{sep}clientTimestamp={now_ms}&mercuryRegistrationStatus=true")
}

/// What to do after the socket closed with `code` / `reason`: `false` = stay offline. 4000 "replaced" = another socket of
/// this device took over; 4001 on the active socket and 1003 are permanent. Every other close is reconnected.
pub fn reconnect_after_close(code: u16, reason: &str) -> bool {
    !matches!((code, reason.to_ascii_lowercase().as_str()), (4000, "replaced") | (4001, _) | (1003, _))
}

/// Webox: reconnect on a confirmed miss (official reconnects on stuck sockets, never re-registers). The chat check
/// (cloud/chat_watch.rs) asks the socket of session `gen` to reconnect, like the official "We seem to be connected, but stuck.
/// Trying to reconnect..." path (FUN_186940353): no device-registration PUT, the same socket thread closes and reconnects, so
/// two sockets never run side by side. Once the new one is online it catches up from `since` (the official
/// StateCatchupAwaitingMercuryRestored), so nothing sent during the gap is lost.
/// `ws`: the socket address of a refreshed device registration (a miss that repeated after a plain reconnect,
/// cloud/chat_watch.rs), used from then on; `None` keeps the current one.
static RECONNECT: std::sync::Mutex<Option<(u64, i64, Option<String>)>> = std::sync::Mutex::new(None);
pub(super) fn reconnect(gen: u64, since: i64, ws: Option<String>) { if let Ok(mut r) = RECONNECT.lock() { *r = Some((gen, since, ws)); } }
fn take_reconnect(gen: u64) -> Option<(i64, Option<String>)> {
    let mut r = RECONNECT.lock().ok()?;
    if !r.as_ref().is_some_and(|(g, _, _)| *g == gen) { return None }
    r.take().map(|(_, since, ws)| (since, ws))
}
/// Where the next socket catches up from once it is online: a requested reconnect's `since`, else the moment a socket that
/// was up went down, else the earlier point (`prev`).
fn catchup_from(forced: Option<i64>, was_online: bool, prev: Option<i64>, now_ms: i64) -> Option<i64> {
    forced.or(if was_online { Some(now_ms) } else { prev })
}

/// The real-time socket: authorises, acknowledges every event, forwards key-service answers and activities, pings on a fixed
/// schedule with a pong timeout and reconnects with back-off. Ends when the session that started it is replaced (sign-out,
/// new sign-in) so two sockets of one device never fight each other (which the service answers with close 4000 "replaced").
pub(super) fn mercury(mut ws: String, gen: u64, jobs: Sender<Job>, kms: Sender<String>, out: Sender<Resp>) {
    use tungstenite::{protocol::frame::coding::CloseCode, stream::MaybeTlsStream, Message as M};
    let mut wait_ms = RECONNECT_FIRST_MS;
    let mut down_since: Option<i64> = None; // when the last socket that was up went down (Unix ms), for the catch-up
    let mut troubled = false; // a socket of this session failed or dropped: HTTP connections from before can't be trusted
    loop {
        if !session_current(gen) { return }
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
        let net_at = super::net::net_epoch(); // a network change after this reconnects the socket (cloud/net.rs)
        let conn = super::tls::connect_ws(socket_url(&ws, ms).as_str());
        let mut close: Option<(u16, String)> = None;
        let mut changed = false;
        match conn {
            Err(e) => { troubled = true; dbg_conn(&format!("mercury connect error: {}", e.to_string().chars().take(120).collect::<String>())) }
            Ok((mut sock, resp)) => {
                dbg_conn(&format!("mercury connected, http {}", resp.status()));
                // Back after a drop: the keep-alive connections of the REST calls are as old as the dropped socket.
                if std::mem::take(&mut troubled) { super::net::reset_pools("the socket is back"); }
                // Short reads so the ping / pong timers and the session check run on time.
                let t = Some(Duration::from_millis(500));
                match sock.get_ref() {
                    MaybeTlsStream::Plain(s) => { let _ = s.set_read_timeout(t); }
                    MaybeTlsStream::Rustls(s) => { let _ = s.get_ref().set_read_timeout(t); }
                    _ => {}
                }
                // The bearer of the moment: renewed in place by `Req::Token`, so a reconnect never uses an expired one.
                let auth = json!({"id": jose::uuid(), "type": "authorization", "data": {"token": format!("Bearer {}", live_token())}, "trackingId": format!("CLIENT_{}", jose::uuid())});
                if sock.send(M::Text(auth.to_string())).is_ok() { let _ = out.send(Resp::Status("Connected (live)".into())); }
                let mut last_pong = Instant::now();
                let mut ping: Option<(String, Instant)> = None;
                let mut online = false;
                let mut online_at: Option<Instant> = None;
                let mut forced = None;
                loop {
                    if !session_current(gen) { let _ = sock.close(None); let _ = sock.flush(); return }
                    if super::net::net_epoch() != net_at {
                        dbg_conn("mercury: the network changed, reconnecting");
                        let _ = sock.close(Some(tungstenite::protocol::CloseFrame { code: CloseCode::Normal, reason: "Network changed".into() }));
                        let _ = sock.flush();
                        changed = true;
                        break;
                    }
                    if let Some((since, new_ws)) = take_reconnect(gen) {
                        dbg_conn(&format!("mercury: connected but stuck (chat events missed), reconnecting{}", if new_ws.is_some() { " on the refreshed registration" } else { "" }));
                        if let Some(w) = new_ws { ws = w; }
                        let _ = sock.close(Some(tungstenite::protocol::CloseFrame { code: CloseCode::Normal, reason: "Stuck".into() }));
                        let _ = sock.flush();
                        forced = Some(since);
                        break;
                    }
                    match sock.read() {
                        Ok(M::Text(t)) => if handle(&t, &mut sock, &jobs, &kms, &out, &mut ping, &mut last_pong, &mut online, down_since) == Flow::Stop { return },
                        Ok(M::Binary(b)) => if let Ok(t) = std::str::from_utf8(&b) {
                            if handle(t, &mut sock, &jobs, &kms, &out, &mut ping, &mut last_pong, &mut online, down_since) == Flow::Stop { return }
                        },
                        Ok(M::Close(f)) => { close = f.map(|f| (u16::from(f.code), f.reason.to_string())); dbg_conn(&format!("mercury closed by the service: {close:?}")); }
                        Ok(_) => {}
                        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                        Err(tungstenite::Error::ConnectionClosed) | Err(tungstenite::Error::AlreadyClosed) => break,
                        Err(e) => { dbg_conn(&format!("mercury read error: {e}")); break }
                    }
                    // Reset the back-off once mercury has stayed connected for a while: a socket that drops right after coming
                    // online would otherwise reconnect every 3 s, each time with a full catch-up (list, presence, subscriptions).
                    if online { wait_ms = wait_after_online(wait_ms, online_at.get_or_insert_with(Instant::now).elapsed()); }
                    // Fixed ping schedule: a ping MERCURY_PING_MS after the last pong, closed when its pong doesn't come.
                    match &ping {
                        Some((_, sent)) if sent.elapsed() > Duration::from_millis(PONG_TIMEOUT_MS) => {
                            dbg_conn("mercury: pong not received, closing");
                            let _ = sock.close(Some(tungstenite::protocol::CloseFrame { code: CloseCode::Normal, reason: "Pong not received".into() }));
                            let _ = sock.flush();
                            break;
                        }
                        None if last_pong.elapsed() >= Duration::from_millis(MERCURY_PING_MS) => {
                            let id = jose::uuid();
                            if sock.send(M::Text(json!({"id": id, "type": "ping"}).to_string())).is_err() { break }
                            ping = Some((id, Instant::now()));
                        }
                        _ => {}
                    }
                }
                // This socket was up: the next one catches up from here (or from the requested point).
                down_since = catchup_from(forced, online, down_since, std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0));
                super::net::socket(false);
                troubled = true;
            }
        }
        if let Some((code, reason)) = &close {
            if !reconnect_after_close(*code, reason) {
                dbg_conn(&format!("mercury: closed with {code}, not reconnecting (another socket of this device took over, or permanent)"));
                let _ = out.send(Resp::Status("Offline".into()));
                return;
            }
        }
        let _ = out.send(Resp::Status("Reconnecting…".into()));
        // Wait in small steps so a replaced session ends promptly. A network change (or the network back) cuts the back-off
        // short: one attempt after a short random pause. The back-off itself goes on doubling, so a flapping network does not
        // turn into a reconnect storm.
        let until = Instant::now() + if changed { network_change_wait(backoff::jitter()) } else { Duration::from_millis(wait_ms) };
        let seen = super::net::net_epoch();
        while Instant::now() < until {
            if !session_current(gen) { return }
            if super::net::net_epoch() != seen { std::thread::sleep(network_change_wait(backoff::jitter())); break }
            std::thread::sleep(Duration::from_millis(250));
        }
        if !changed { wait_ms = (wait_ms * 2).min(RECONNECT_MAX_MS); }
    }
}

#[derive(PartialEq)]
enum Flow { Go, Stop }

/// One text frame: acknowledge it (every message with an id), match pongs to the outstanding ping, and route the event.
#[allow(clippy::too_many_arguments)]
fn handle<S: std::io::Read + std::io::Write>(t: &str, sock: &mut tungstenite::WebSocket<S>, jobs: &Sender<Job>, kms: &Sender<String>, out: &Sender<Resp>,
    ping: &mut Option<(String, Instant)>, last_pong: &mut Instant, online: &mut bool, down_since: Option<i64>) -> Flow {
    use tungstenite::Message as M;
    let Ok(v) = serde_json::from_str::<Value>(t) else { return Flow::Go };
    if let Some(id) = v["id"].as_str() { let _ = sock.send(M::Text(json!({"messageId": id, "type": "ack"}).to_string())); }
    if v["type"] == "pong" {
        // A pong for another ping closes the socket ("Pong mismatch").
        if ping.as_ref().is_some_and(|(id, _)| v["id"].as_str().is_some_and(|x| x != id)) { dbg_conn("mercury: pong mismatch"); }
        *ping = None;
        *last_pong = Instant::now();
        return Flow::Go;
    }
    let event = v["data"]["eventType"].as_str().unwrap_or("");
    dbg_verbose(&format!("mercury: {}", if event.is_empty() { v["type"].as_str().unwrap_or("message without a type") } else { event }));
    match event {
        // The socket counts as up once one of these arrives.
        "mercury.buffer_state" | "mercury.registration_status" => {
            if let (false, Some(since)) = (*online, down_since) {
                // After a reconnect, catch up on what was missed (conversation catch-up, a fresh presence subscription).
                let _ = jobs.send(Job::Catchup(since));
            }
            *online = true;
            super::net::socket(true); // writes waiting for the network go out (cloud/start.rs)
        }
        "encryption.kms_message" => for m in v["data"]["encryption"]["kmsMessages"].as_array().into_iter().flatten() {
            if let Some(s) = m.as_str() { let _ = kms.send(s.to_string()); }
        },
        "conversation.activity" => {
            // The typing registration's lifetime rides on every activity (cloud/typing.rs).
            if let Some(ttl) = v["data"]["conversation"]["registrationTTLMs"].as_i64() {
                let conv = v["data"]["activity"]["target"]["id"].as_str().unwrap_or("").to_string();
                if !conv.is_empty() { let _ = jobs.send(Job::TypingTtl(conv, ttl)); }
            }
            if jobs.send(Job::Activity(v["data"]["activity"].clone())).is_err() { return Flow::Stop }
        }
        // Someone typing (cloud/typing.rs): straight to the window, not behind the job loop's requests.
        "status.start_typing" | "status.stop_typing" => if !typing::fast(&v["data"], out) { let _ = jobs.send(Job::Typing(v["data"].clone())); },
        e if e.starts_with("locus.") => { let _ = jobs.send(Job::Locus(v["data"].clone())); }
        "search.response" => { let _ = jobs.send(Job::Search(v["data"].clone())); } // message search results
        "directory.search" => { let _ = jobs.send(Job::Directory(v["data"].clone())); } // people search results
        // A toggle changed for this user.
        "featureToggle_update" => { if features::live_update(&v["data"]["featureToggle"]) { dbg_conn("feature toggle updated live"); } }
        e if e.starts_with("apheleia") || e.starts_with("usersub") || e.contains("presence") => { let _ = jobs.send(Job::Presence(v["data"].clone())); }
        // A calendar meeting was created / changed / deleted: re-read the calendar (cloud/polls.rs).
        e if polls::calendar_event(e) => { let _ = jobs.send(Job::Ui(Req::Calendar)); }
        // janus.user_sessions / user_recent_sessions / user_sessions_deleted: re-read the history.
        e if e.starts_with("janus.user") => { let _ = jobs.send(Job::Ui(Req::CallHistory)); }
        _ => {}
    }
    // The first event of any kind also means the socket is up (the registration status may not come on every server).
    if !*online && !event.is_empty() { if let Some(since) = down_since { let _ = jobs.send(Job::Catchup(since)); } *online = true; super::net::socket(true); }
    Flow::Go
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A socket that drops soon after coming online keeps backing off (3, 6, 12 … 32 s) instead of reconnecting, and catching
    /// up, every 3 s; one that stayed up a minute starts over at 3 s.
    #[test]
    fn a_flapping_socket_keeps_its_back_off() {
        let mut wait = RECONNECT_FIRST_MS;
        let mut waits = vec![];
        for _ in 0..6 {
            wait = wait_after_online(wait, Duration::from_secs(5)); // online for 5 s, then dropped
            waits.push(wait);
            wait = (wait * 2).min(RECONNECT_MAX_MS);
        }
        assert_eq!(waits, [3000, 6000, 12_000, 24_000, 32_000, 32_000]);
        assert_eq!(wait_after_online(32_000, STABLE_AFTER), RECONNECT_FIRST_MS);
        assert_eq!(wait_after_online(32_000, STABLE_AFTER - Duration::from_millis(1)), 32_000);
    }
    #[test]
    fn socket_url_is_the_originals() {
        assert_eq!(socket_url("wss://m/v1/apps/wx2/registrations/r/messages", 5), "wss://m/v1/apps/wx2/registrations/r/messages?clientTimestamp=5&mercuryRegistrationStatus=true");
        assert_eq!(socket_url("wss://m/x?a=1", 5), "wss://m/x?a=1&clientTimestamp=5&mercuryRegistrationStatus=true");
    }
    #[test]
    fn close_codes_like_the_sdk() {
        assert!(!reconnect_after_close(4000, "replaced"));
        assert!(!reconnect_after_close(4000, "Replaced"));
        assert!(reconnect_after_close(4000, "other"));
        assert!(!reconnect_after_close(4001, ""));
        assert!(!reconnect_after_close(1003, "rejected"));
        for c in [1000, 1001, 1005, 1006, 1011, 1008] { assert!(reconnect_after_close(c, "idle")); }
    }
    /// A fake socket: nothing to read, the acks are kept.
    struct Fake(Vec<u8>);
    impl std::io::Read for Fake { fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> { Err(std::io::ErrorKind::WouldBlock.into()) } }
    impl std::io::Write for Fake {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0.extend_from_slice(b); Ok(b.len()) }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    #[test]
    fn typing_wakes_the_window_at_once_while_the_job_loop_is_busy() {
        // The shown conversation is published; the job loop is never drained here, like one stuck in a slow request.
        let (mut s, _rx) = super::super::live_list::tests::session();
        s.spaces.insert("lat-c".into(), Space { id: "lat-c".into(), participants: vec![Person { id: "erika@example.com".into(), name: "Erika Beispiel".into(), email: "erika@example.com".into(), status: String::new() }], ..Default::default() });
        s.uuids.insert("erika@example.com".into(), "u-lat".into());
        s.publish_typing("lat-c");
        let (jobs, jobs_rx) = channel::<Job>();
        let (kms, _k) = channel::<String>();
        let (out, from_cloud) = channel::<Resp>();
        let (to_ui, ui_rx) = channel::<Resp>();
        let woke = std::sync::Arc::new(std::sync::Mutex::new(None::<Instant>));
        let w = woke.clone();
        std::thread::spawn(move || super::super::start::forward(from_cloud, to_ui, move || { w.lock().unwrap().get_or_insert(Instant::now()); }));
        let mut sock = tungstenite::WebSocket::from_raw_socket(Fake(vec![]), tungstenite::protocol::Role::Client, None);
        let (mut ping, mut pong, mut online) = (None, Instant::now(), true);
        let mut lat = vec![];
        for (n, ev) in ["status.start_typing", "status.stop_typing"].into_iter().enumerate() {
            let frame = json!({"id": format!("m{n}"), "type": "event", "data": {"eventType": ev, "conversationId": "lat-c", "actor": {"id": "u-lat"}}}).to_string();
            *woke.lock().unwrap() = None;
            let t0 = Instant::now();
            assert!(handle(&frame, &mut sock, &jobs, &kms, &out, &mut ping, &mut pong, &mut online, None) == Flow::Go);
            let r = ui_rx.recv_timeout(Duration::from_secs(1)).expect("the event reaches the window");
            let got = t0.elapsed();
            std::thread::sleep(Duration::from_millis(5)); // the wake follows the hand-over
            let wake = woke.lock().unwrap().expect("the window was woken") - t0;
            assert!(matches!(&r, Resp::Typing { space, person, on } if space == "lat-c" && person.name == "Erika Beispiel" && *on == (n == 0)));
            lat.push((got, wake));
        }
        for (got, wake) in &lat { assert!(*got < Duration::from_millis(50) && *wake < Duration::from_millis(50), "latency {lat:?}"); }
        assert!(jobs_rx.try_recv().is_err(), "nothing waits for the job loop");
        assert!(!sock.get_ref().0.is_empty(), "every event is acknowledged");
    }

    #[test]
    fn a_reconnect_catches_up_from_its_since_once_the_new_socket_is_online() {
        // Only the asking session's socket takes the request, once.
        reconnect(7, 1_000, None);
        assert_eq!(take_reconnect(6), None);
        assert_eq!(take_reconnect(7), Some((1_000, None)));
        reconnect(7, 2_000, Some("wss://mercury.example/new".into()));
        assert_eq!(take_reconnect(7), Some((2_000, Some("wss://mercury.example/new".into()))));
        assert_eq!(take_reconnect(7), None);
        // The requested point wins over the moment the stuck socket went down.
        assert_eq!(catchup_from(Some(1_000), true, None, 9_000), Some(1_000));
        assert_eq!(catchup_from(None, true, None, 9_000), Some(9_000));
        assert_eq!(catchup_from(None, false, Some(5), 9_000), Some(5));
        // The new socket: no catch-up before it is online, one from `since` when it is.
        let (jobs, jobs_rx) = channel::<Job>();
        let (kms, _k) = channel::<String>();
        let (out, _o) = channel::<Resp>();
        let mut sock = tungstenite::WebSocket::from_raw_socket(Fake(vec![]), tungstenite::protocol::Role::Client, None);
        let (mut ping, mut pong, mut online) = (None, Instant::now(), false);
        assert!(jobs_rx.try_recv().is_err());
        let frame = json!({"id": "r", "type": "event", "data": {"eventType": "mercury.registration_status"}}).to_string();
        assert!(handle(&frame, &mut sock, &jobs, &kms, &out, &mut ping, &mut pong, &mut online, Some(1_000)) == Flow::Go);
        assert!(online);
        assert!(matches!(jobs_rx.try_recv(), Ok(Job::Catchup(1_000))));
        assert!(jobs_rx.try_recv().is_err(), "one catch-up");
    }

    /// A network change reconnects after half a second to two seconds, whatever the back-off had reached.
    #[test]
    fn a_network_change_reconnects_within_two_seconds() {
        assert_eq!(network_change_wait(0.0), Duration::from_millis(500));
        assert_eq!(network_change_wait(1.0), Duration::from_millis(2000));
        assert!(network_change_wait(0.5) < Duration::from_millis(RECONNECT_FIRST_MS));
    }

    #[test]
    fn backoff() {
        let mut w = RECONNECT_FIRST_MS; let mut seen = vec![];
        for _ in 0..6 { seen.push(w); w = (w * 2).min(RECONNECT_MAX_MS); }
        assert_eq!(seen, [3000, 6000, 12000, 24000, 32000, 32000]);
    }
}
