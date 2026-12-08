//! The session's HTTP calls, token renewal, device registration, own profile and the private setup.
use super::*;

/// Where `http()` may send the bearer: the token hosts plus the public REST API (`meetcall::HYDRA`, webexapis.com).
pub(super) fn bearer_host(url: &str) -> bool { images::token_host(url) || url_host(url, &["https"]).is_some_and(|h| h == HYDRA_HOST) }

/// The `Date` header of the newest answer (Unix ms, 0 before any): the service's clock (cloud/chat_watch.rs).
static SERVER_DATE_MS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
pub(super) fn server_date_ms() -> i64 { SERVER_DATE_MS.load(std::sync::atomic::Ordering::Relaxed) }

impl Session {
    /// Participant ids in the conversation list are email-style (not the device's user uuid), so "me" is
    /// recognised by either the uuid or the account email.
    pub(super) fn is_me(&self, p: &Person) -> bool {
        p.id == self.user
            || (!self.my_email.is_empty() && (p.id.eq_ignore_ascii_case(&self.my_email) || p.email.eq_ignore_ascii_case(&self.my_email)))
    }
    pub(super) fn me_person(&self) -> Option<Person> {
        (!self.user.is_empty()).then(|| Person { id: if self.my_email.is_empty() { self.user.clone() } else { self.my_email.clone() }, email: self.my_email.clone(), ..Default::default() })
    }
    pub(super) fn say(&self, s: &str) { dbg_conn(s); let _ = self.out.send(Resp::Status(s.into())); }
    pub(super) fn url(&self, svc: &str, path: &str) -> String { format!("{}{path}", self.svc.get(svc).cloned().unwrap_or_default()) }

    /// A request to a Webex service. A 401 renews the bearer once and replays the request once. The key-service token is
    /// renewed with the sign-in (`renew_token`), not here.
    pub(super) fn http(&self, method: &str, url: &str, body: Option<Value>) -> Result<Value, String> { self.http_with(method, url, body, false) }

    /// A call's signalling (ROAP answers / OKs, mute, leave, decline): sent even while its host is in a 429 / 503 wait.
    /// The wait only holds back polling; a held-back ROAP OK drops the media, a held-back leave keeps us "in the call".
    pub(super) fn http_signal(&self, method: &str, url: &str, body: Option<Value>) -> Result<Value, String> { self.http_with(method, url, body, true) }

    fn http_with(&self, method: &str, url: &str, body: Option<Value>, urgent: bool) -> Result<Value, String> {
        match self.http_once(method, url, body.clone(), None, urgent) {
            Err(e) if http_status(&e) == Some(401) && !url.contains("/kms/messages") => match force_refresh(&self.token) {
                Some(t) => { dbg_conn("http 401: bearer renewed, replaying once"); self.http_once(method, url, body, Some(&t), urgent) }
                None => Err(e),
            },
            r => r,
        }
    }

    /// One request. A host that answered 429 / 503 gets nothing until its wait is over (`backoff.rs`): the request then fails
    /// at once with "… → 429 …", like the throttled answer. `urgent` (call signalling) is sent anyway.
    fn http_once(&self, method: &str, url: &str, body: Option<Value>, bearer: Option<&str>, urgent: bool) -> Result<Value, String> {
        // Defence in depth: the bearer never leaves Webex, whatever URL an answer or a live event handed us.
        if !bearer_host(url) { return Err(format!("{method} refused: {} is not a Webex host", url_host(url, &["https", "http"]).unwrap_or_else(|| "?".into()))); }
        let host = backoff::host_of(url).to_string();
        if let Some(w) = backoff::BACKOFF.wait(&host, Instant::now()).filter(|_| !urgent) { return Err(format!("{method} {url} → 429 (waiting {} s more)", w.as_secs() + 1)); }
        let tok = bearer.unwrap_or(if url.contains("/kms/messages") { &self.kms_token } else { &self.token });
        // TrackingID `CLIENT_<uuid>`; the same native User-Agent as the idbroker calls; `cisco-device-url` on every service
        // request once the device is registered (all services but idbroker/oauth/saml).
        #[allow(clippy::result_large_err)] // ureq's own error type
        let send = |agent: &ureq::Agent| {
            let mut r = agent.request(method, url).set("Authorization", &format!("Bearer {tok}"))
                .set("TrackingID", &format!("CLIENT_{}", jose::uuid())).set("User-Agent", crate::cloud::auth::USER_AGENT);
            if !self.device.is_empty() && webex_host(url) && !url.contains("idbroker") { r = r.set("cisco-device-url", &self.device); }
            match &body { Some(b) => r.send_json(b), None => r.call() }
        };
        let span = crate::platform::telemetry::span("http.client", &crate::platform::telemetry::http_desc(method, url));
        let managed = super::http_meter::Managed::enter(); // the 429 / 503 back-off below is this function's (http_meter.rs)
        let mut resp = send(&self.agent);
        // A dead keep-alive connection (a network change the monitor hasn't seen yet): its pool is dropped, and a request that
        // may be repeated goes out once more on a new connection (cloud/net.rs).
        if let Err(e @ ureq::Error::Transport(_)) = &resp {
            let f = net::classify(e);
            if f.dead_connection() { net::dead_connection(f); }
            if net::retry_at_once(method, f) { dbg_conn(&format!("http {method}: dead connection, sent again on a new one")); resp = send(&net::session_agent()); }
        }
        drop(managed);
        match &resp { Ok(r) => span.http_status(r.status()), Err(ureq::Error::Status(c, _)) => span.http_status(*c), Err(e) => span.failed(&e.to_string()) }
        match resp {
            // a signalling request sent through a wait leaves the wait for polling as it is
            Ok(r) => {
                if !urgent { backoff::BACKOFF.ok(&host); }
                if let Some(d) = r.header("Date").and_then(|d| backoff::parse_retry_after(d, 0)) { SERVER_DATE_MS.store(d.as_millis() as i64, std::sync::atomic::Ordering::Relaxed); }
                Ok(r.into_json::<Value>().unwrap_or(Value::Null))
            }
            Err(ureq::Error::Status(code, r)) => {
                if backoff::is_throttle(code) {
                    let after = r.header("Retry-After").and_then(|v| backoff::parse_retry_after(v, keepalive_now() / 1000));
                    let w = backoff::BACKOFF.throttled(&host, Instant::now(), after, backoff::jitter());
                    dbg_conn(&format!("http {code} from {host}: waiting {} ms (Retry-After {})", w.as_millis(), if after.is_some() { "given" } else { "absent" }));
                }
                Err(format!("{method} {url} → {code} {}", error_body(&r.into_string().unwrap_or_default())))
            }
            // "<method> <url> → net:<class> <error>": the class rides along to the job loop (writes waiting for the network)
            Err(e) => Err(net::transport_error(method, url, net::classify(&e), &e)),
        }
    }

    /// `Req::Token`: the renewed bearer for every later request and socket authorisation; the key-service token is renewed
    /// with it.
    pub(super) fn renew_token(&mut self, access: String, kms: Option<(String, String)>) {
        if let Ok(mut t) = LIVE_TOKEN.write() { *t = access.clone(); }
        if let (Some(src), Ok(mut r)) = (kms.clone(), REFRESH_SRC.write()) { *r = Some(src); }
        let kms_was_main = self.kms_token == self.token;
        self.token = access;
        match kms.map(|(r, base)| crate::cloud::auth::refresh_kms(&r, &base)) {
            Some(Ok(t)) => self.kms_token = t.access,
            Some(Err(e)) => { dbg_conn(&format!("KMS token renewal failed: {}", crate::cloud::report::failure_log(&e))); if kms_was_main { self.kms_token = self.token.clone(); } }
            None => if kms_was_main { self.kms_token = self.token.clone(); },
        }
        dbg_conn("sign-in renewed in place");
    }

    pub(super) fn connect(&mut self, device: Option<String>, jobs: Sender<Job>, kms_tx: Sender<String>, gen: u64) -> Result<(), String> {
        self.private_setup(device, jobs, kms_tx, gen)?;
        self.me();
        self.say("Connected");
        self.spaces()?;
        self.load_cover();
        self.meetings().ok();
        self.call_history().ok(); // call history and calendar sync after login
        self.calendar().ok();
        self.call_req(locus::CallReq::Cleanup).ok(); // leave any call this device was left joined to by an earlier run
        Ok(())
    }

    /// Downloads the cover picture from the avatar service (avatar-a.wbx2.com/avatar/api/v1/coverImages/…).
    pub(super) fn load_cover(&self) {
        use std::io::Read;
        // The user's own selection (GET avatar/coverImages/users/<uuid>, e.g. "Sky") wins; colleagues answer
        // `{"avatarUrl":"webex://coverImage?selection=default"}` (no custom cover). Without a selection the global
        // default from the device policy `cover-image-selection` is used.
        let mut sources: Vec<(&str, String)> = vec![];
        if !self.user.is_empty() { sources.push(("own selection", self.url("avatar", &format!("/coverImages/users/{}", self.user)))); }
        if !self.cover.is_empty() && webex_host(&self.cover) { sources.push(("global default", self.cover.clone())); }
        let mut sent_own = false;
        for (what, url) in sources {
            let a = match self.http("GET", &url, None) { Ok(a) => a, Err(e) => { dbg_conn(&format!("cover ({what}): {}", crate::cloud::report::failure_log(&e))); continue } };
            let urls = &a["imageUrls"];
            let pick = ["Dark.png", "Light.png", "thumbnail"].iter().map(|k| st(urls, k)).find(|u| !u.is_empty())
                .or_else(|| urls.as_object().and_then(|m| m.values().find_map(|x| x.as_str().map(String::from))));
            let Some(u) = pick.filter(|u| u.starts_with("https://")) else { dbg_conn(&format!("cover ({what}): no image url (selection default)")); continue };
            let mut req = self.agent.get(&u);
            if images::token_host(&u) { req = req.set("Authorization", &format!("Bearer {}", self.token)); }
            let mut buf = vec![];
            let ok = match req.call() {
                Ok(r) => r.into_reader().take(COVER_MAX_BYTES).read_to_end(&mut buf).is_ok() && !buf.is_empty(),
                Err(e) => { dbg_conn(&format!("cover ({what}) image: {}", match e { ureq::Error::Status(c, _) => format!("http {c}"), _ => "transport".into() })); false }
            };
            dbg_conn(&format!("cover ({what}, {:?}): {} bytes, decodes: {}", st(&a, "imageName"), buf.len(), crate::assets::photos::decode_net(&buf).is_ok()));
            if !ok { continue }
            if what == "own selection" { let _ = self.out.send(Resp::Cover(buf)); sent_own = true; continue }
            if !sent_own { let _ = self.out.send(Resp::Cover(buf.clone())); }
            let _ = self.out.send(Resp::Covers(vec![("@default".into(), buf)]));
            return;
        }
    }
    /// Change your display name: SCIM 1.0 partial update (`PATCH identity/scim/<org>/v1/Users/<me>`, the resource with only
    /// `displayName`), then the name is read back (also after a refusal), so the app shows what Webex stored.
    pub(super) fn set_display_name(&mut self, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() { return Err("The display name can't be empty.".into()) }
        let base = self.svc.get("identity").cloned().unwrap_or_else(|| "https://identity.webex.com".into());
        let org = self.svc.get(header_plus::ORG_KEY).cloned().unwrap_or_default();
        if org.is_empty() || self.user.is_empty() { return Err("Your account isn't loaded yet.".into()) }
        let url = format!("{base}/identity/scim/{org}/v1/Users/{}", self.user);
        let r = self.http("PATCH", &url, Some(json!({ "schemas": ["urn:scim:schemas:core:1.0"], "displayName": name })));
        self.me(); // also after a refusal: the app showed the new name at once and gets the stored one back
        r.map(|_| ())
    }
    /// Your own name from the identity service (SCIM Users/me).
    pub(super) fn me(&mut self) {
        let url = self.svc.get("identity").map(|u| format!("{u}/identity/scim/v1/Users/me")).unwrap_or_else(|| IDENTITY_ME.to_string());
        if let Ok(v) = self.http("GET", &url, None) {
            let name = [st(&v, "displayName"), format!("{} {}", st(&v["name"], "givenName"), st(&v["name"], "familyName")).trim().to_string()]
                .into_iter().find(|n| !n.is_empty()).unwrap_or_default();
            let email = st(&v, "userName");
            if let Some(o) = v["meta"]["organizationID"].as_str() { self.svc.insert(header_plus::ORG_KEY.into(), o.into()); } // for the directory search
            self.my_email = email.clone();
            let _ = self.out.send(Resp::Me(Person { id: self.user.clone(), name, email, status: "active".into() }));
        }
    }
    pub(super) fn private_setup(&mut self, device: Option<String>, jobs: Sender<Job>, kms_tx: Sender<String>, gen: u64) -> Result<(), String> {
        self.say("Finding services…");
        let mut catalog = std::collections::HashSet::new();
        if let Ok(cat) = self.http("GET", U2C_CATALOG, None) {
            if let Some(m) = cat["serviceLinks"].as_object() {
                for (k, v) in m { if let Some(u) = v.as_str() { self.svc.insert(k.clone(), u.trim_end_matches('/').to_string()); catalog.insert(k.clone()); } }
            }
        }
        self.say("Registering this device…");
        let body = device_body();
        // Refresh = PUT on the saved device url; a new registration only when that device is gone (404), so a failed PUT
        // (expired token, 5xx, timeout) never registers one more device for the account.
        let saved = device.filter(|d| !d.is_empty() && webex_host(d));
        let dev = match saved {
            Some(d) => match self.http("PUT", &d, Some(body.clone())) {
                Ok(v) => v,
                Err(e) if device_gone(&e) => { dbg_conn("device registration gone (404): registering anew"); self.http("POST", &self.url("wdm", "/devices"), Some(body))? }
                Err(e) => return Err(e),
            },
            None => self.http("POST", &self.url("wdm", "/devices"), Some(body))?,
        };
        // Feature toggles arrive with the registration.
        dbg_conn(&format!("feature toggles: developer {} entitlement {} user {}", dev["features"]["developer"].as_array().map_or(0, |a| a.len()),
            dev["features"]["entitlement"].as_array().map_or(0, |a| a.len()), dev["features"]["user"].as_array().map_or(0, |a| a.len())));
        features::store(features::Features::from_device(&dev));
        self.device = st(&dev, "url");
        self.user = st(&dev, "userId");
        self.svc.insert(search::SEARCH_KEY.into(), st(&dev, "searchEncryptionKeyUrl")); // the message search's key, if the account has one
        { use locus::space_meeting as sm; self.svc.insert(sm::DEVICE_SITE_KEY.into(), sm::device_site(&dev).unwrap_or_default()); self.svc.remove(sm::SITE_KEY); } // space meetings
        self.calls.device_type = st(&dev, "deviceType"); // Locus wants the type the registration has
        self.calls.jobs = Some(jobs.clone());
        // The policy "cover-image-selection" comes with this answer.
        self.cover = find_policy(&dev, COVER_POLICY).unwrap_or_default();
        crate::app::files::set_policy(&dev); // file-upload-size-limit, bfs-upload-allow-desktop
        dbg_conn(&format!("cover policy: {}", if self.cover.is_empty() { "not in the device answer" } else { "found" }));
        if self.cover.is_empty() {
            // Which keys carry anything about covers? (key names only)
            fn paths(v: &Value, p: &str, out: &mut Vec<String>) {
                match v {
                    Value::Object(m) => for (k, x) in m { let q = format!("{p}/{k}"); if k.to_lowercase().contains("cover") { out.push(q.clone()); } paths(x, &q, out); },
                    Value::Array(a) => for x in a { paths(x, p, out); },
                    Value::String(s) if s.contains("coverImages") || s == COVER_POLICY => out.push(format!("{p}=<string with cover>")),
                    _ => {}
                }
            }
            let mut found = vec![]; paths(&dev, "", &mut found); found.truncate(8);
            dbg_conn(&format!("cover-related keys in device answer: {found:?}"));
        }
        let _ = self.out.send(Resp::Device(self.device.clone()));
        device_services(&mut self.svc, &dev, &catalog);
        let ws = socket_of(&dev)?;
        let out = self.out.clone();
        std::thread::spawn(move || mercury(ws, gen, jobs, kms_tx, out)); // bearer read live, ends with the session

        self.say("Opening the key service…");
        let info = self.http("GET", &self.url("encryption", &format!("/kms/{}", self.user)), None)?;
        let jwk = match &info["rsaPublicKey"] { Value::String(s) => serde_json::from_str(s).map_err(|e| e.to_string())?, v => v.clone() };
        self.kms = Some(Kms { cluster: st(&info, "kmsCluster"), kid: st(&jwk, "kid"), rsa: jose::rsa_from_jwk(&jwk)?, eph: None });
        let mut last = String::new();
        for _ in 0..4 { // the socket must be up before the key service can answer (4 attempts)
            match self.ecdhe() { Ok(()) => { last.clear(); break } Err(e) => { last = e; std::thread::sleep(Duration::from_secs(2)) } }
        }
        if last.is_empty() { Ok(()) } else { Err(last) }
    }

    /// The periodic device-registration refresh (the official client's scheduler FUN_186bffe30): a PUT on the same device url,
    /// like at sign-in; the socket stays as it is. `gen`: the session that scheduled it; nothing is sent, and the answer is
    /// dropped, when a sign-out / new sign-in happened. Returns whether it worked.
    pub(super) fn refresh_device(&mut self, gen: u64) -> bool { self.reregister(gen).is_some() }

    /// The device-registration PUT behind `refresh_device`; also used when a miss repeats after a plain socket reconnect
    /// (cloud/chat_watch.rs). Returns the registration's answer when it worked and the session is still current.
    pub(super) fn reregister(&mut self, gen: u64) -> Option<Value> {
        if !session_current(gen) || !webex_host(&self.device) { return None }
        let r = self.http("PUT", &self.device.clone(), Some(device_body())); // `self.token`: this session's live bearer
        if !session_current(gen) { return None }
        match r {
            Ok(v) => { dbg_conn("device registration refreshed"); Some(v) }
            Err(e) => { dbg_conn(&format!("device registration refresh failed ({})", http_status(&e).map_or("transport".into(), |c| c.to_string()))); None }
        }
    }
}

/// When the next device refresh is due: rand(20 h, 24 h) after one that worked (the sign-in's registration counts as one, so
/// none follows it soon), rand(30, 90) min after a failed one. `r`: random in 0..1.
pub(super) fn refresh_wait(worked: bool, r: f64) -> Duration {
    let (lo, hi) = if worked { (20 * 3600, 24 * 3600) } else { (30 * 60, 90 * 60) };
    Duration::from_secs(lo) + Duration::from_secs(hi - lo).mul_f64(r.clamp(0.0, 1.0))
}

/// The device registration's `services` (`<name>ServiceUrl`) fill in only what the u2c catalog didn't name: they are the
/// default (`-a`) cluster even for an account homed elsewhere, while the catalog names the account's home cluster (`conv-k`
/// for an EU account). Taking the device's sent every conversation request to `conv-a`, where creating a space is refused
/// (403, errorCode 1403018 "only permitted in user's home teams cluster") and presence answers "Wrong cluster".
pub(super) fn device_services(svc: &mut HashMap<String, String>, dev: &Value, catalog: &std::collections::HashSet<String>) {
    for (k, v) in dev["services"].as_object().into_iter().flatten() {
        if let (Some(name), Some(u)) = (k.strip_suffix("ServiceUrl"), v.as_str()) {
            if !catalog.contains(name) { svc.insert(name.to_string(), u.trim_end_matches('/').to_string()); }
        }
    }
}

/// A rejected request's body for the error text: the service's `errorCode` and `message` first and whole (only a long
/// message is cut), so a long answer never loses the code; any other answer cut to 200 characters.
pub(super) fn error_body(raw: &str) -> String {
    match serde_json::from_str::<Value>(raw) {
        Ok(v) if v["errorCode"].is_number() || v["errorCode"].is_string() => {
            let msg: String = st(&v, "message").chars().take(300).collect();
            json!({"errorCode": v["errorCode"], "message": msg}).to_string()
        }
        _ => raw.chars().take(200).collect(),
    }
}

/// The device registration's body (POST a new one, PUT to refresh it).
fn device_body() -> Value {
    json!({"deviceName": "webox", "deviceType": "DESKTOP", "localizedModel": "webox", "model": "webox",
        "name": format!("WebOx on {}", std::env::consts::OS), "systemName": std::env::consts::OS, "systemVersion": env!("CARGO_PKG_VERSION")})
}

/// The registration's socket address. The socket is authorised with the bearer: only over TLS to a Webex host, like `http()`.
pub(super) fn socket_of(dev: &Value) -> Result<String, String> {
    let ws = st(dev, "webSocketUrl");
    if ws.is_empty() { return Err("the device registration has no webSocketUrl".into()); }
    if !url_host(&ws, &["wss"]).is_some_and(|h| WEBEX_DOMAINS.iter().any(|d| subdomain_of(&h, d))) { return Err("the device registration's webSocketUrl is not a Webex wss:// address".into()); }
    Ok(ws)
}

#[cfg(test)]
mod bearer_tests {
    use super::bearer_host;

    /// The catalog's home-cluster addresses win over the device answer's default-cluster `services`.
    #[test]
    fn the_catalog_cluster_wins_over_the_device_services() {
        let mut svc = super::super::start::defaults();
        svc.insert("conversation".into(), "https://conv-k.wbx2.com/conversation/api/v1".into());
        let catalog = ["conversation".to_string()].into_iter().collect();
        let dev = serde_json::json!({"services": {"conversationServiceUrl": "https://conv-a.wbx2.com/conversation/api/v1",
            "lyraServiceUrl": "https://lyra-a.wbx2.com/lyra/api/v1/"}});
        super::device_services(&mut svc, &dev, &catalog);
        assert_eq!(svc["conversation"], "https://conv-k.wbx2.com/conversation/api/v1");
        assert_eq!(svc["lyra"], "https://lyra-a.wbx2.com/lyra/api/v1", "what the catalog doesn't name still comes from the device");
    }

    /// A long rejection keeps its errorCode and message (they used to fall behind the 200-character cut).
    #[test]
    fn a_rejection_keeps_its_error_code() {
        let long = format!(r#"{{"message":"{}","errors":[{{"description":"x"}}],"trackingId":"CLIENT_1","errorCode":1400049}}"#, "m".repeat(300));
        let b = super::error_body(&long);
        assert!(b.starts_with(r#"{"errorCode":1400049,"message":"mmm"#), "{b}");
        assert!(!b.contains("trackingId") && b.len() < 360, "{b}");
        assert_eq!(super::error_body("<html>bad gateway</html>"), "<html>bad gateway</html>");
    }

    /// `http()` refuses every URL outside the token hosts and the REST API, so a look-alike never gets the bearer.
    #[test]
    fn the_bearer_only_goes_to_webex() {
        for u in [crate::cloud::U2C_CATALOG, crate::cloud::IDENTITY_ME, "https://idbroker-eu.webex.com/idb/oauth2/v1/access_token", "https://encryption-a.wbx2.com/encryption/api/v1/kms/messages",
            "https://webexapis.com/v1/meetings", "https://avatar-prod-us-east-2.webexcontent.com/x"] {
            assert!(bearer_host(u), "{u}");
        }
        for u in ["https://evil.tld?.webex.com", "https://evil.tld#.wbx2.com", "https://evil.tld\\.webex.com", "https://a.webex.com@evil.tld/",
            "https://a.webex.com:8443/", "http://conv-a.wbx2.com/", "https://x.webexapis.com.evil.tld/", "https://webexapis.com:444/", "https://example.com/"] {
            assert!(!bearer_host(u), "{u}");
        }
    }
}
