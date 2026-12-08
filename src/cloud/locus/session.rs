//! The session side of calls: dialling, answering, hanging up and following the locus.
use super::*;

impl Session {
    pub(crate) fn call_req(&mut self, r: CallReq) -> Result<(), String> {
        match r {
            CallReq::Dial(a, c) => self.dial(&a, &c),
            CallReq::Answer(c) => self.answer(&c),
            CallReq::HangUp => self.hang_up(),
            CallReq::Mute(m) => self.set_mute(m),
            CallReq::Volume(v) => { if let Some(e) = &self.calls.engine { e.io.set_volume(v); } Ok(()) }
            CallReq::Devices(c) => {
                if self.calls.cur.is_some() { if let Some(e) = &self.calls.engine { c.apply_smart(&e.io); e.open(&c.input, &c.output)?; e.io.set_volume(c.volume); } }
                Ok(())
            }
            // Smart Audio changed: the capture callback reads the mode on every block, no device reopen
            CallReq::SmartMic(m) => { if let Some(e) = &self.calls.engine { e.io.set_smart(m); } Ok(()) }
            CallReq::Audit => self.audit(false),
            CallReq::Cleanup => self.audit(true),
            CallReq::Dtmf(t) => self.dtmf(&t),
            CallReq::Share(r) => self.share_req(r),
            CallReq::Video(r) => self.video_req(r),
            CallReq::JoinSpace(id, c) => self.join_space(&id, &c),
            CallReq::Control(c) => self.control(c),
        }
    }

    /// Mute / unmute our microphone and tell Locus, so the other side sees it (`local_mute_body`, `PUT {self.url}/media`).
    /// Unmuting after someone else muted us first lifts that (`PATCH {self.url}/controls`), unless the locus forbids it.
    /// Before the call is answered here only the microphone changes (the join's ROAP OFFER carries `audioMuted`).
    pub(super) fn set_mute(&mut self, m: bool) -> Result<(), String> {
        self.mute_local(m);
        let Some(c) = self.calls.cur.as_ref().filter(|c| c.answered && !c.media_id.is_empty()) else { return Ok(()) };
        let (self_url, media_id, corr, me) = (c.self_url.clone(), c.media_id.clone(), c.correlation_id.clone(), c.view.as_ref().map(|v| v.mute).unwrap_or_default());
        if !webex_host(&self_url) { return Ok(()); }
        if !m && me.remote {
            if !me.unmute_allowed {
                self.mute_local(true);
                self.mute_sync(None);
                return Err(crate::trq!("You were muted and can't unmute yourself.").into_owned());
            }
            let r = self.http_signal("PATCH", &format!("{self_url}/controls"), Some(unmute_controls_body()));
            dbg_conn(&format!("call: unmute after being muted by others -> {}", if r.is_ok() { "ok" } else { "failed" }));
            if let Err(e) = r {
                self.mute_local(true);
                self.mute_sync(None);
                return Err(crate::trq!("Unmute failed: {{0}}", scrub(&e)));
            }
        }
        let r = self.http_signal("PUT", &format!("{self_url}/media"), Some(local_mute_body(self.device_body(), &corr, &media_id, m, self.video_muted())));
        dbg_conn(&format!("call: {} sent to locus -> {}", if m { "mute" } else { "unmute" }, if r.is_ok() { "ok" } else { "failed" }));
        self.mute_sync(None);
        r.map(|_| ()).map_err(|e| if m { crate::trq!("Couldn't report mute to Webex: {{0}}", scrub(&e)) } else { crate::trq!("Couldn't report unmute to Webex: {{0}}", scrub(&e)) })
    }

    /// The microphone itself: silence instead of it while muted.
    fn mute_local(&mut self, m: bool) {
        self.calls.muted = m;
        if let Some(a) = self.calls.cur.as_ref().and_then(|c| c.media.as_ref()) { a.muted.store(m, Ordering::Relaxed); }
    }

    /// Follows the mute state in the locus (`v`, or the last one we have): mutes our microphone when someone else muted
    /// us, and tells the UI what changed (`Resp::CallMute`).
    pub(super) fn mute_sync(&mut self, v: Option<&LocusView>) {
        let local = self.calls.muted;
        let Some(c) = self.calls.cur.as_ref() else { return };
        let Some(view) = v.or(c.view.as_ref()).cloned() else { return };
        self.roster_sync(&view);
        let Some(c) = self.calls.cur.as_ref() else { return };
        let (info, newly_remote) = mute_update(c.mute_info.as_ref(), &view, local);
        if newly_remote {
            dbg_conn("call: muted by others, microphone muted");
            self.mute_local(true);
        }
        if let Some(c) = self.calls.cur.as_mut() {
            if c.mute_info.as_ref() != Some(&info) {
                if c.mute_info.is_none_or(|p| p.peer_muted != info.peer_muted) { dbg_conn(&format!("call: the other side {}", if info.peer_muted { "muted" } else { "unmuted" })); }
                if c.mute_info.is_none_or(|p| p.me.unmute_requested != info.me.unmute_requested) && info.me.unmute_requested { dbg_conn("call: asked to unmute"); }
                c.mute_info = Some(info);
                let _ = self.out.send(Resp::CallMute(info));
            }
        }
    }

    /// WRITE (only from the call window's keypad): sends tones into the connected call.
    pub(super) fn dtmf(&mut self, tones: &str) -> Result<(), String> {
        if !dtmf_ok(tones) { return Ok(()); }
        let Some(c) = self.calls.cur.as_ref().filter(|c| c.answered && c.last == Some(CallState::Connected)) else { return Ok(()) };
        let url = c.url.clone();
        if !webex_host(&url) { return Err(crate::trq!("Invalid call address.").into_owned()); }
        let r = self.http("POST", &format!("{url}/sendDtmf"), Some(dtmf_body(&self.device, tones, &jose::uuid())));
        dbg_conn(&format!("call: dtmf {} tone(s) -> {}", tones.len(), if r.is_ok() { "ok" } else { "failed" }));
        r.map(|_| ()).map_err(|e| crate::trq!("Keypad tone failed: {{0}}", scrub(&e)))
    }

    pub(super) fn emit(&mut self, state: CallState) {
        let Some(c) = self.calls.cur.as_mut() else { return };
        if c.last.as_ref() == Some(&state) { return; }
        c.last = Some(state.clone());
        dbg_conn(&format!("call: {:?}", state));
        let _ = self.out.send(Resp::Call(CallEvent { state, name: c.name.clone(), email: c.email.clone(), incoming: !c.outgoing }));
    }

    pub(super) fn device_body(&self) -> Value { json!({"url": self.device, "deviceType": self.calls.device_type}) }

    pub(super) fn start_ticker(&mut self) {
        let Some(tx) = self.calls.jobs.clone() else { return };
        self.calls.live.store(false, Ordering::SeqCst); // stop an older ticker
        let live = Arc::new(AtomicBool::new(true));
        self.calls.live = live.clone();
        // At most one tick waits in the job queue: a stalled request must not pile up ticks that each read the locus
        // and hold back ROAP answers and the hang-up behind them.
        let queued = self.calls.tick_queued.clone();
        queued.store(false, Ordering::SeqCst);
        std::thread::spawn(move || while live.load(Ordering::SeqCst) {
            std::thread::sleep(TICK);
            if !live.load(Ordering::SeqCst) { break; }
            if queued.swap(true, Ordering::SeqCst) { continue; }
            if tx.send(Job::Locus(json!({"tick": true}))).is_err() { break; }
        });
    }

    pub(super) fn end_call(&mut self, why: &str) {
        self.emit(CallState::Ended(why.into()));
        self.video_end(); // the camera stops before the media leg closes
        if let Some(mut c) = self.calls.cur.take() {
            if c.reconnecting { let _ = self.out.send(Resp::CallReconnecting(false)); }
            if let Some(s) = c.share.take() { s.stop(); let _ = self.out.send(Resp::CallShare(false)); }
            if c.remote_share.take().is_some() { dbg_conn("call: share: received share ended with the call"); let _ = self.out.send(Resp::RemoteShare(None)); }
            crate::cloud::share_rx::clear();
            if let Some(m) = c.media { for l in m.report() { dbg_conn(&l); } m.close(); }
        }
        self.release_audio();
        self.calls.live.store(false, Ordering::SeqCst);
    }

    /// Closes the call's audio devices (microphone included); every failed dial / answer ends here so the mic never stays open.
    pub(super) fn release_audio(&mut self) {
        if let Some(e) = &self.calls.engine { e.io.set_call(false); e.close(); }
    }

    /// Opens the audio devices and the WebRTC peer and returns it with the ROAP OFFER SDP (ICE gathering complete).
    /// On any failure the audio devices are closed again.
    pub(super) fn prepare_media(&mut self, c: &audio::Choice) -> Result<(Media, String), String> {
        let r = self.open_media(c);
        if r.is_err() { self.release_audio(); }
        r
    }

    fn open_media(&mut self, c: &audio::Choice) -> Result<(Media, String), String> {
        let engine = self.calls.engine.get_or_insert_with(audio::Engine::new);
        let info = engine.open(&c.input, &c.output).inspect_err(|e| { dbg_conn(&format!("call: audio devices failed: {}", scrub(e))); })?;
        engine.io.set_volume(c.volume);
        c.apply_smart(&engine.io);
        engine.io.set_call(true); // echo cancellation and gain control on the call microphone
        dbg_conn(&format!("call: audio open ({} chars)", info.len()));
        self.new_media()
    }

    /// A new media leg (a connection per line: ICE, DTLS) on the open audio devices, and its OFFER (all four lines,
    /// every candidate): the join's, and each media reconnect's. Remembers where the system routes to Webex from
    /// (`Calls::route`), for the network-change check.
    fn new_media(&mut self) -> Result<(Media, String), String> {
        // ICE binds only where the system routes to Webex (the locus host stands in for the media servers)
        let host = self.url("locus", "").split("://").nth(1).and_then(|r| r.split(['/', ':']).next()).unwrap_or_default().to_string();
        let io = self.calls.engine.as_ref().map(|e| e.io.clone()).ok_or("no audio devices")?;
        let target = route_target(&host);
        let ip = route_ip(target);
        self.calls.route = (target, target.and_then(route_probe));
        dbg_conn(&format!("call: route interface {}", ip.map_or("unknown (all interfaces)", |i| if i.is_ipv4() { "found (IPv4)" } else { "found (IPv6)" })));
        let m = Media::new(io, None, Net::Route(ip)).inspect_err(|e| { dbg_conn(&format!("call: media setup failed: {}", scrub(e))); })?;
        m.muted.store(self.calls.muted, Ordering::Relaxed);
        let offer = m.offer().inspect_err(|e| { dbg_conn(&format!("call: offer failed: {}", scrub(e))); })?;
        dbg_conn(&format!("call: offer ready ({} bytes) {}", offer.len(), crate::cloud::sdp::summary(&offer)));
        Ok((m, offer))
    }

    pub(super) fn dial(&mut self, addr: &str, choice: &audio::Choice) -> Result<(), String> {
        let addr = addr.trim().to_lowercase();
        call_allowed(&addr, std::env::var(GUARD_ENV).ok().as_deref())?; // before any network request
        if self.calls.cur.is_some() { return Err(crate::trq!("A call is already in progress.").into_owned()); }
        if self.calls.last_dial.is_some_and(|t| t.elapsed() < REDIAL_COOLDOWN) { return Err(crate::trq!("Please wait a moment before calling again.").into_owned()); }
        if self.calls.device_type.is_empty() || self.device.is_empty() { return Err(crate::trq!("This device isn't registered yet.").into_owned()); }
        // The media offer comes first: a call is only ever created WITH an offer (a join without media leaves the callee "connecting").
        let (media, offer) = self.prepare_media(choice)?;
        self.calls.last_dial = Some(Instant::now());
        let corr = jose::uuid();
        let body = join_body(self.device_body(), &corr, &offer, self.calls.muted, Some(&addr));
        let url = self.url("locus", "/loci/call?alternateRedirect=true");
        dbg_conn("call: POST /loci/call (with ROAP offer)");
        let r = match self.http("POST", &url, Some(body)) {
            Ok(r) => r,
            Err(e) if super::can_call::is_refusal(&e) => {
                media.close(); self.release_audio();
                dbg_conn("call: dial refused (403): calling hidden for this person for the session");
                super::can_call::refuse(&addr);
                return Err(crate::trq!("Calling isn't available in this space.").into_owned());
            }
            Err(e) => { media.close(); self.release_audio(); return Err(crate::trq!("Call failed: {{0}}", scrub(&e))); }
        };
        self.adopt(&r, media, corr, true, None)
    }

    /// Answer an incoming call: join the locus with our OFFER (the same ROAP flow as dialling).
    pub(super) fn answer(&mut self, choice: &audio::Choice) -> Result<(), String> {
        let Some(c) = self.calls.cur.as_ref().filter(|c| !c.outgoing && !c.answered) else { return Ok(()) };
        let url = c.url.clone();
        if !webex_host(&url) { return Err(crate::trq!("Invalid call address.").into_owned()); }
        let (media, offer) = self.prepare_media(choice)?;
        let corr = jose::uuid();
        let body = join_body(self.device_body(), &corr, &offer, self.calls.muted, None);
        dbg_conn("call: POST /participant (answer, with ROAP offer)");
        let r = match self.http("POST", &format!("{url}/participant"), Some(body)) {
            Ok(r) => r,
            Err(e) => { dbg_conn(&format!("call: answer failed: {}", scrub(&e))); media.close(); self.release_audio(); return Err(crate::trq!("Answering failed: {{0}}", scrub(&e))); }
        };
        self.adopt(&r, media, corr, false, None)
    }

    /// "Meet" / "Join" in a group space: like the official client, the space's meeting is a Webex meeting tied to the
    /// space (`space_meeting.rs`): `spaceInstant` on the user's Webex site gives it (created by the first member, the same
    /// one for everybody after), then it is joined on its locus or called on its Locus cluster with its `permissionToken`.
    /// No Webex site found: "Couldn't find your Webex Meetings site", and the log lists every lookup that failed. Only a
    /// space without a known conversation url tries the old Spark space meeting: the space's locus
    /// (`POST {locusUrl}/participant`). Audio only: the server mixes everyone into our single audio line (`preferTranscoding`).
    pub(super) fn join_space(&mut self, id: &str, choice: &audio::Choice) -> Result<(), String> {
        // the test guard allows calls to one address only: a space meeting reaches everyone in the space
        if std::env::var(GUARD_ENV).ok().is_some_and(|g| !g.trim().is_empty()) { return Err(crate::trq!("Test guard active: no space meetings.").into_owned()); }
        if self.calls.cur.is_some() { return Err(crate::trq!("A call is already in progress.").into_owned()); }
        if self.calls.last_dial.is_some_and(|t| t.elapsed() < REDIAL_COOLDOWN) { return Err(crate::trq!("Please wait a moment before calling again.").into_owned()); }
        if self.calls.device_type.is_empty() || self.device.is_empty() { return Err(crate::trq!("This device isn't registered yet.").into_owned()); }
        let Some(sp) = self.spaces.get(id).filter(|s| !s.direct).cloned() else { return Err(crate::trq!("Meetings are only available in group spaces.").into_owned()) };
        let conv = self.typing.conv_url.get(id).cloned().unwrap_or_default();
        let (on_locus, conv) = space_join_target(&sp.locus_url, &conv).ok_or_else(|| crate::trq!("No meeting address is known for this space.").into_owned())?;
        // the meeting is asked for before the microphone opens
        let meeting = match conv.is_empty() {
            true => None,
            false => {
                // never the retired way when the site is unknown: it only fails (403 2403134 / 2409118)
                let site = self.webex_site().map_err(|fails| {
                    dbg_conn(&format!("call: space meeting: no Webex site found, lookups failed: {fails}"));
                    crate::trq!("Couldn't find your Webex Meetings site.").into_owned()
                })?;
                // the catalog's site-less host knows only accounts without a site of their own: 404 99009 "Cannot find the data"
                let site_less = super::space_meeting::catalog_site(&self.svc).as_deref() == Some(site.as_str());
                Some(self.space_instant(&site, &conv).map_err(|e| {
                    dbg_conn(&format!("call: space meeting: spaceInstant failed{}: {}", if site_less { " on the catalog's site-less host" } else { "" }, scrub(&e)));
                    match site_less && http_status(&e) == Some(404) {
                        true => crate::trq!("Couldn't find your Webex Meetings site.").into_owned(),
                        false => crate::trq!("Starting the meeting failed: {{0}}", scrub(&e)),
                    }
                })?)
            }
        };
        let (media, offer) = self.prepare_media(choice)?;
        self.calls.last_dial = Some(Instant::now());
        let corr = jose::uuid();
        let create = |s: &Self| {
            dbg_conn("call: space meeting: POST /loci/call (space as invitee, with ROAP offer)");
            s.http("POST", &s.url("locus", "/loci/call?alternateRedirect=true"), Some(join_body(s.device_body(), &corr, &offer, s.calls.muted, Some(&conv))))
        };
        let r = match (meeting, on_locus) {
            (Some(m), _) => self.join_meeting(&m, join_body(self.device_body(), &corr, &offer, self.calls.muted, None)),
            (None, Some(l)) => {
                dbg_conn("call: space meeting: POST /participant on the space's locus (with ROAP offer)");
                match self.http("POST", &format!("{l}/participant"), Some(join_body(self.device_body(), &corr, &offer, self.calls.muted, None))) {
                    Err(e) if http_status(&e).is_some_and(|c| (400..500).contains(&c)) && !conv.is_empty() => {
                        dbg_conn(&format!("call: space meeting: locus join refused, creating it: {}", scrub(&e)));
                        create(self)
                    }
                    r => r,
                }
            }
            (None, None) => create(self),
        };
        let r = match r {
            Ok(r) => r,
            // Webex does not allow a meeting here (the self space answers 403 to both): say so and hide the button. The
            // retired Spark space meeting's 403s are no refusal (`can_call::is_refusal`): the button stays.
            Err(e) if super::can_call::is_refusal(&e) => {
                media.close(); self.release_audio();
                dbg_conn(&format!("call: space meeting refused, calling hidden in this space for the session: {}", scrub(&e)));
                super::can_call::refuse(id);
                return Err(crate::trq!("Calling isn't available in this space.").into_owned());
            }
            Err(e) => { media.close(); self.release_audio(); return Err(crate::trq!("Joining the meeting failed: {{0}}", scrub(&e))); }
        };
        self.adopt(&r, media, corr, true, Some((id.to_string(), sp.title)))
    }

    /// Takes the join answer (new call or answered call): remembers locus / self / media ids and any ready ROAP answer.
    /// `space`: a group space's meeting (id, title), named after the space and kept while others come and go.
    pub(super) fn adopt(&mut self, r: &Value, media: Media, corr: String, new_call: bool, space: Option<(String, String)>) -> Result<(), String> {
        let l = locus_of(r);
        let v = parse_locus(l, &self.my_email);
        let lurl = if v.url.is_empty() { locus_url_of(r) } else { v.url.clone() };
        if lurl.is_empty() || !webex_host(&lurl) {
            media.close();
            self.release_audio();
            let keys = r.as_object().map(|m| m.keys().cloned().collect::<Vec<_>>().join(",")).unwrap_or_default();
            return Err(crate::trq!("Call: unexpected answer (keys: {{0}})", keys));
        }
        let media_id = media_id_of(r, &self.device);
        let keep = keep_alive_of(r, &self.device);
        dbg_conn(&format!("call: join answer keep-alive {}", keep.as_ref().map_or("none".into(), |k| format!("every {} s (keepAliveSecs)", k.secs))));
        dbg_conn(&format!("call: joined {} media_id={} (top level {})", describe(&v), !media_id.is_empty(), r["mediaConnections"][0]["mediaId"].is_string()));
        if space.is_some() { self.space_meeting_locus(l, &lurl); }
        if new_call {
            let (name, email) = match &space {
                Some((_, title)) => (title.clone(), String::new()),
                None => (v.others.first().map(|p| p.name.clone()).unwrap_or_default(), v.others.first().map(|p| p.email.clone()).unwrap_or_default()),
            };
            let mut a = Active::new(lurl, v.self_id.clone(), v.self_url.clone(), true, name, email);
            a.space = space.map(|(id, _)| id);
            self.calls.cur = Some(a);
        }
        if let Some(c) = self.calls.cur.as_mut() {
            c.self_id = v.self_id.clone(); c.self_url = v.self_url.clone(); c.media_id = media_id; c.correlation_id = corr; c.answered = true; c.media = Some(media); c.roap_seq = 1; c.roap_done = false;
            c.media_warned = false; c.offer_at = Some(Instant::now()); c.joined_at = None; c.media_up_at = None; c.keep_alive = keep; c.keep_alive_at = None;
            // the join answer carries the locus: it counts as read
            c.view = Some(v.clone()); c.seq = locus_seq(l); c.read_at = Some(Instant::now()); c.locus = l.clone();
        }
        self.start_ticker();
        self.mute_sync(Some(&v));
        if let Some(m) = remote_roap(r) { self.handle_roap(m); }
        self.evaluate(&v)
    }

    /// PUT {self.url}/media with a ROAP message (OK / ANSWER / a reconnect's OFFER).
    pub(super) fn send_roap(&mut self, message_type: &str, sdp: Option<&str>, seq: u32) -> Result<(), String> { self.send_roap_v(message_type, sdp, seq).map(|_| ()) }

    /// `send_roap` with Locus' answer.
    fn send_roap_v(&mut self, message_type: &str, sdp: Option<&str>, seq: u32) -> Result<Value, String> {
        let (url, media_id, corr) = match &self.calls.cur { Some(c) => (c.self_url.clone(), c.media_id.clone(), c.correlation_id.clone()), None => return Ok(Value::Null) };
        if !webex_host(&url) { return Err(crate::trq!("Invalid media address.").into_owned()); }
        if media_id.is_empty() { return Err("no media id".into()); } // like the original client: no ROAP message without it
        let body = json!({"device": self.device_body(), "correlationId": corr, "clientMediaPreferences": {"preferTranscoding": true},
            "localMedias": [{"localSdp": roap_local_sdp_av(message_type, sdp, seq, self.calls.muted, self.video_muted()), "mediaId": media_id}]});
        self.http_signal("PUT", &format!("{url}/media"), Some(body))
    }

    /// A ROAP message from the server (mercury event or inline in a response).
    pub(super) fn handle_roap(&mut self, (kind, seq, sdp): (String, u32, Option<String>)) {
        dbg_conn(&format!("call: roap {kind} seq={seq} sdp={}", sdp.is_some()));
        match kind.as_str() {
            "ANSWER" => {
                let Some(c) = self.calls.cur.as_ref() else { return };
                let (done, ours) = (c.roap_done, c.roap_seq);
                if done && seq == ours && c.roap_applied == seq {
                    // the server repeats its ANSWER when our OK got lost: OK again (the state machine waits for it)
                    let r = self.send_roap("OK", None, seq);
                    dbg_conn(&format!("call: repeated ANSWER seq={seq}, OK sent again -> {}", if r.is_ok() { "ok" } else { "failed" }));
                    return;
                }
                if done || seq != ours { dbg_conn(&format!("call: ANSWER seq={seq} does not match our OFFER seq={ours}, ignored")); return; }
                let (Some(sdp), Some(m)) = (sdp, c.media.as_ref()) else { dbg_conn("call: ANSWER without SDP or media"); return };
                match m.apply_answer(sdp) {
                    Ok(()) => {
                        dbg_conn(&format!("call: roap ANSWER seq={seq} applied{}", if c.recovery.attempt_at.is_some() { " (media reconnect)" } else { "" }));
                        if let Some(c) = self.calls.cur.as_mut() { c.roap_done = true; c.roap_applied = seq; c.offer_at = None; }
                        let r = self.send_roap("OK", None, seq);
                        dbg_conn(&format!("call: roap OK seq={seq} sent -> {}", r.as_ref().map_or_else(|e| format!("failed: {}", scrub(e)), |_| "ok".into())));
                        // the lines are answered: a share or camera waiting for them goes on
                        self.share_tick();
                        self.video_tick();
                    }
                    Err(e) => {
                        dbg_conn(&format!("call: roap ANSWER seq={seq} not applied: {}", scrub(&e)));
                        // the round is over either way; a media reconnect's attempt failed
                        if let Some(c) = self.calls.cur.as_mut() { (c.roap_done, c.offer_at) = (true, None); if c.recovery.attempt_at.is_some() { c.recovery.attempt_failed = true; } }
                        self.media_trouble(&crate::trq!("Media negotiation failed: the media server's answer wasn't accepted."));
                    }
                }
            }
            "OFFER" => { // the server renegotiating: answer it
                let (Some(sdp), Some(m)) = (sdp, self.calls.cur.as_ref().and_then(|c| c.media.as_ref())) else { return };
                match m.answer(sdp) {
                    Ok(a) => {
                        // ROAP numbers both sides' offers in one sequence: our next OFFER must be newer than this one
                        if let Some(c) = self.calls.cur.as_mut() { c.roap_seq = c.roap_seq.max(seq); }
                        let r = self.send_roap("ANSWER", Some(&a), seq);
                        dbg_conn(&format!("call: roap ANSWER sent -> {}", if r.is_ok() { "ok" } else { "failed" }));
                    }
                    Err(e) => {
                        // No reply at all leaves Locus waiting and can drop the media leg: a ROAP ERROR lets it retry.
                        dbg_conn(&format!("call: answer failed: {}", scrub(&e)));
                        let r = self.send_roap("ERROR", None, seq);
                        dbg_conn(&format!("call: roap ERROR sent -> {}", if r.is_ok() { "ok" } else { "failed" }));
                    }
                }
            }
            // like the original client: an error report (glare, sequence) is logged, the call stays
            "ERROR" => {
                dbg_conn("call: roap ERROR, call kept");
                if let Some(c) = self.calls.cur.as_mut().filter(|c| !c.roap_done && c.roap_seq == seq) {
                    // our own OFFER refused: the round is over; a media reconnect's attempt failed
                    (c.roap_done, c.offer_at) = (true, None);
                    if c.recovery.attempt_at.is_some() { c.recovery.attempt_failed = true; dbg_conn(&format!("call: media reconnect: roap ERROR for OFFER seq={seq}, attempt failed")); }
                }
            }
            _ => {} // OK, TURN_DISCOVERY_RESPONSE, SHUTDOWN: nothing to do
        }
    }

    /// Media trouble keeps the call (ICE may still recover, the user hangs up): logged, one notice per call.
    pub(super) fn media_trouble(&mut self, why: &str) {
        let Some(c) = self.calls.cur.as_mut() else { return };
        if std::mem::replace(&mut c.media_warned, true) { return; }
        dbg_conn(&format!("call: media trouble, call kept: {why}"));
        let _ = self.out.send(Resp::Error(why.into()));
    }

    /// Every tick once the call's media was up: the official media reconnect (`recover_step`). A media connection that
    /// failed, stays down `MEDIA_RECONNECT_AFTER`, or whose local network address changed is torn down and a new one is
    /// built (`media_rebuild`), at most `MEDIA_RECONNECT_MAX` times, then the call ends (`media_lost_end`). Offline it
    /// waits, and reconnects once the network is back. The network check (`route_probe`) asks the routing table only.
    pub(super) fn recovery_tick(&mut self) {
        let now = Instant::now();
        let (target, base) = self.calls.route;
        let Some(c) = self.calls.cur.as_mut().filter(|c| c.answered && c.was_up) else { return };
        // no media connection: the last reconnect couldn't build one (it counts as failed)
        let (state, held) = (c.media.as_ref().map_or(MediaState::Failed, |m| m.state()), false); // Webox has no hold yet (call-parity-audit Batch 6)
        let connected = state == MediaState::Connected;
        if connected {
            if let Some(d) = c.media_down_at.take() { dbg_conn(&format!("call: media up again after {} s", now.saturating_duration_since(d).as_secs())); }
        } else { c.media_down_at.get_or_insert(now); }
        let probe = target.map(route_probe);
        let route = match probe {
            Some(None) => Route::Offline,
            Some(Some(ip)) if base.is_some_and(|b| b != ip) => Route::Changed,
            _ => Route::Same,
        };
        match recover_step(&c.recovery, now, c.was_up, connected, state == MediaState::Failed, c.media_down_at, route, held) {
            Recover::Nothing => {}
            Recover::Recovered => {
                dbg_conn(&format!("call: media reconnect: connected again after attempt {}/{MEDIA_RECONNECT_MAX}, counter cleared", c.recovery.attempts));
                c.recovery = Recovery::default();
            }
            Recover::WaitOffline => if !std::mem::replace(&mut c.recovery.offline_wait, true) {
                dbg_conn("call: media reconnect: network is offline, waiting for it before reconnecting the media");
            },
            Recover::Rebuild(t) => {
                if route == Route::Changed { dbg_conn("call: media reconnect: the local network address changed"); }
                if t == Trigger::NetworkRestored { dbg_conn("call: media reconnect: network is available again"); }
                // The re-ROAP OFFER must not go over a keep-alive connection from before the change (it would hang until its
                // timeout and the attempt would count as failed): new connections now, even if the monitor hasn't looked yet.
                if matches!(t, Trigger::NetworkChanged | Trigger::NetworkRestored) {
                    crate::cloud::net::reset_pools("call media: the network changed");
                    self.agent = crate::cloud::net::session_agent();
                }
                self.media_rebuild(t);
            }
            Recover::End => self.media_lost_end(),
        }
    }

    /// One official media reconnect: the counter goes up, the current media connection is removed ("remove media
    /// connection"), a new one (new peer connection, ICE and DTLS) sends its OFFER with the next ROAP seq on the same
    /// participant (`PUT {self.url}/media`, the join's `mediaId`), and its ANSWER comes like the join's (`handle_roap`). The
    /// call's mute state, the camera the user wants and a running share stay: the camera and the share feed into the new
    /// connection once its lines are answered (`video_tick`, `share_tick`).
    fn media_rebuild(&mut self, why: Trigger) {
        let now = Instant::now();
        let Some(c) = self.calls.cur.as_mut() else { return };
        c.recovery.attempts += 1;
        let n = c.recovery.attempts;
        (c.recovery.attempt_at, c.recovery.attempt_failed, c.recovery.offline_wait) = (Some(now), false, false);
        let down = c.media_down_at.map_or(0, |d| now.saturating_duration_since(d).as_secs());
        dbg_conn(&format!("call: media reconnect attempt {n}/{MEDIA_RECONNECT_MAX} ({}, media down {down} s): remove media connection, new peer connection, ICE and DTLS", why.text()));
        // the camera's and the share's feeds write into the old connection's tracks
        c.video.feed = None;
        if let Some(s) = c.share.as_mut() { s.detach(); }
        let old = c.media.take();
        (c.roap_done, c.offer_at, c.media_up_at) = (false, None, None);
        if let Some(m) = old { m.close(); }
        let (media, offer) = match self.new_media() {
            Ok(x) => x,
            Err(e) => {
                dbg_conn(&format!("call: media reconnect attempt {n}/{MEDIA_RECONNECT_MAX}: new media connection failed: {}", scrub(&e)));
                if let Some(c) = self.calls.cur.as_mut() { (c.recovery.attempt_failed, c.roap_done) = (true, true); }
                return;
            }
        };
        let Some(c) = self.calls.cur.as_mut() else { return media.close() };
        c.media = Some(media);
        c.roap_seq += 1;
        let seq = c.roap_seq;
        let r = self.send_roap_v("OFFER", Some(&offer), seq);
        dbg_conn(&format!("call: media reconnect attempt {n}/{MEDIA_RECONNECT_MAX}: roap OFFER seq={seq} sent -> {}", r.as_ref().map_or_else(|e| format!("failed: {}", scrub(e)), |_| "ok".into())));
        let device = self.device.clone();
        let Some(c) = self.calls.cur.as_mut() else { return };
        match r {
            Ok(r) => {
                c.offer_at = Some(Instant::now());
                // a new media connection id in the answer replaces the join's (ROAP OK needs the current one)
                let id = media_id_of(&r, &device);
                if !id.is_empty() && id != c.media_id { dbg_conn("call: media reconnect: Locus gave the new connection a new media id"); c.media_id = id; }
                if let Some(m) = remote_roap(&r) { self.handle_roap(m); }
            }
            Err(_) => (c.recovery.attempt_failed, c.roap_done) = (true, true),
        }
    }

    /// `MEDIA_RECONNECT_MAX` media reconnects failed: like the official client ("Media fail to reconnect after Terminated
    /// for 5 times, end meeting/call and report media drop events", end reason `MediaReconnectMaxRetry`) the call ends:
    /// we leave the locus and say why.
    fn media_lost_end(&mut self) {
        let Some(c) = self.calls.cur.as_ref() else { return };
        let (url, id) = (c.url.clone(), c.self_id.clone());
        dbg_conn(&format!("call: media reconnect failed {MEDIA_RECONNECT_MAX} times, ending the call (end reason why=media-lost MediaReconnectMaxRetry)"));
        let _ = self.out.send(Resp::Error(crate::trq!("The call was terminated because of a lost connection.").into_owned()));
        self.end_call("media-lost");
        if !webex_host(&url) { return; }
        let leave = json!({"device": self.device_body(), "usingResource": null, "correlationId": jose::uuid()});
        let r = self.http_signal("PUT", &format!("{url}/participant/{id}/leave"), Some(leave));
        dbg_conn(&format!("call: leave after media loss -> {}", r.as_ref().map_or_else(|e| format!("failed: {}", scrub(e)), |_| "ok".into())));
    }

    /// Every `MEDIA_REPORT` while joined: one call-log line per media connection (`Media::report`), so a dropped call shows
    /// which line had no checks or no media.
    pub(super) fn media_report_tick(&mut self) {
        // a line whose DTLS stalls: the server would release the call about 10 s after ICE connected, so the media is
        // rebuilt well before that (a new connection per line, the official media reconnect)
        let stalled = self.calls.cur.as_ref().filter(|c| c.answered && c.roap_done && c.recovery.attempts < MEDIA_RECONNECT_MAX)
            .and_then(|c| c.media.as_ref()).and_then(|m| m.stalled_line());
        if let Some(name) = stalled {
            if let Some(m) = self.calls.cur.as_ref().and_then(|c| c.media.as_ref()) { for l in m.report() { dbg_conn(&l); } }
            dbg_conn(&format!("call: {name}: DTLS not done {} s after ICE connected, rebuilding the media", crate::cloud::media::DTLS_STALL.as_secs()));
            return self.media_rebuild(Trigger::DtlsStalled);
        }
        let Some(c) = self.calls.cur.as_mut().filter(|c| c.answered) else { return };
        let every = if c.media.as_ref().is_some_and(|m| m.age() < Duration::from_secs(20)) { MEDIA_REPORT_EARLY } else { MEDIA_REPORT };
        if c.report_at.is_some_and(|t| t.elapsed() < every) { return; }
        c.report_at = Some(Instant::now());
        if let Some(m) = c.media.as_ref() { for l in m.report() { dbg_conn(&l); } }
    }

    /// Every tick while joined without connected media: the Locus keep-alive of this device (`GET keepAliveUrl`) every
    /// `keep_alive_every(keepAliveSecs)`, so Locus keeps us in the call while ICE / DTLS are not up (or recover). Without
    /// it Locus drops the participant after keepAliveSecs (20 s). Each send and its result go to the call log.
    pub(super) fn locus_keepalive_tick(&mut self) {
        let now = Instant::now();
        let Some(c) = self.calls.cur.as_mut().filter(|c| c.answered) else { return };
        let Some(k) = c.keep_alive.clone() else { return };
        // like the official client (`LocusKeepAlive<CallJoined>` / `<CallWaiting>`, none once connected): only while our
        // media is not connected; the media itself tells Locus we are alive after that
        if c.media.as_ref().is_some_and(|m| m.state() == MediaState::Connected) {
            if c.keep_alive_at.take().is_some() { dbg_conn("call: keep-alive stops, media connected"); }
            return;
        }
        if c.keep_alive_at.is_some_and(|t| now.saturating_duration_since(t) < keep_alive_every(k.secs)) { return; }
        if c.keep_alive_at.is_none() { c.keep_alive_at = Some(now); return; } // the first one after one interval
        c.keep_alive_at = Some(now);
        if !webex_host(&k.url) { return; }
        let r = self.http_signal(KEEPALIVE_VERB, &k.url, None);
        dbg_conn(&format!("call: keep-alive {KEEPALIVE_VERB} -> {}", r.as_ref().map_or_else(|e| format!("failed: {}", http_status(e).map_or("transport".into(), |s| s.to_string())), |_| "ok".into())));
    }

    /// Cancel (outgoing) / leave (connected) / decline (incoming, not answered).
    pub(super) fn hang_up(&mut self) -> Result<(), String> {
        let Some(c) = self.calls.cur.as_ref() else { return Ok(()) };
        let (url, id, incoming_pending) = (c.url.clone(), c.self_id.clone(), !c.outgoing && !c.answered);
        dbg_conn(&format!("call: end reason why={} by the user on this device", if incoming_pending { "declined" } else { "left" }));
        if !webex_host(&url) { self.end_call("left"); return Err(crate::trq!("Invalid call address.").into_owned()); }
        // Local media stops first and whatever the server answers (stalled request, network error, back-off, expired
        // token): the other side must never keep hearing us. The request error is still shown.
        self.end_call(if incoming_pending { "declined" } else { "left" });
        let send = |s: &Self| if incoming_pending {
            s.http_signal("PUT", &format!("{url}/participant/decline"), Some(json!({"device": s.device_body()})))
        } else {
            let leave = json!({"device": s.device_body(), "usingResource": null, "correlationId": jose::uuid()});
            s.http_signal("PUT", &format!("{url}/participant/{id}/leave"), Some(leave))
        };
        let mut r = send(self);
        // A lost leave keeps us "in the call" on the other side's screen: one more try unless Locus said the
        // participant / locus is gone already (404 / 409 / 410).
        if let Err(e) = &r {
            dbg_conn(&format!("call: {} failed: {}", if incoming_pending { "decline" } else { "leave" }, scrub(e)));
            if !matches!(http_status(e), Some(404 | 409 | 410)) { std::thread::sleep(Duration::from_millis(500)); r = send(self); }
        }
        dbg_conn(&format!("call: {} -> {}", if incoming_pending { "decline" } else { "leave" }, if r.is_ok() { "ok" } else { "failed" }));
        r.map(|_| ()).map_err(|e| crate::trq!("Hanging up failed: {{0}}", scrub(&e)))
    }

    /// Maps the locus + our media state to what the UI shows; Connected only with real media.
    pub(super) fn evaluate(&mut self, v: &LocusView) -> Result<(), String> {
        let now = Instant::now();
        let Some(c) = self.calls.cur.as_mut() else { return Ok(()) };
        let (outgoing, answered) = (c.outgoing, c.answered);
        // Ringing here, but I am JOINED: answered on another of my devices (the official client's `joinedOnThisDevice`).
        // This device must stop ringing and never show the call as its own.
        if !outgoing && !answered && v.self_state == "JOINED" {
            dbg_conn("call: answered on another device, ringing stops here");
            self.end_call("elsewhere");
            return Ok(());
        }
        let media = c.media.as_ref().map(|m| m.state());
        let rx = c.media.as_ref().map_or(0, |m| m.rx_packets.load(Ordering::Relaxed));
        let state = if c.space.is_some() { group_state(v) } else { call_state(v, outgoing || answered) };
        let Some(mut s) = state else { return Ok(()) };
        // The other side shows only LEFT devices but is still JOINED: in passing far more often than not. Keep the call,
        // re-read the locus, and end only when it is still so after the grace time.
        if c.space.is_none() && matches!(s, CallState::Ended(_)) && v.active && v.self_state == "JOINED" && peer_devices_gone(v) {
            let since = *c.gone_since.get_or_insert(now);
            // a cached view (a failed read, a tick between reads) never ends the call: a locus applied after the grace does
            let fresh = c.fresh_at.is_some_and(|t| t >= since + DEVICES_GONE_GRACE);
            if now.saturating_duration_since(since) < DEVICES_GONE_GRACE || !fresh {
                if since == now { dbg_conn("call: the other side's devices all show LEFT while still joined, waiting before ending"); }
                c.stale = true;
                return Ok(());
            }
            dbg_conn("call: the other side's devices stayed LEFT, ending");
        } else if !matches!(s, CallState::Ended(_)) { c.gone_since = None; }
        if s == CallState::Connected { c.joined_at.get_or_insert(now); }
        if media == Some(MediaState::Connected) { c.media_up_at.get_or_insert(now); c.was_up = true; }
        // once the media was up, only the "no RTP on a connected media" notice is left: drops are `recovery_tick`'s
        let stall = match (answered, c.was_up) {
            (false, _) => None,
            (true, false) => media_stall(now, c.offer_at, c.joined_at, c.media_up_at, rx, media),
            (true, true) => media_stall(now, None, None, c.media_up_at, rx, media).filter(|_| media == Some(MediaState::Connected)),
        };
        let recovering = c.was_up;
        let down_at = c.media_down_at;
        let (end_locus, roap_error) = if matches!(s, CallState::Ended(_)) { (c.locus.clone(), c.roap_error.clone()) } else { (Value::Null, String::new()) };
        if let Some(why) = stall { self.media_trouble(&crate::trq!(why)); }
        // "Connected" only with the peer connection up (ICE + DTLS); before that "Connecting…". A call
        // whose media was up stays "Connected" while it is reconnected (`recovery_tick`), until that gives up.
        if s == CallState::Connected && media != Some(MediaState::Connected) && !recovering { s = CallState::Connecting; }
        // connected, but the media is down a while: the call window says "Reconnecting…" instead of a silent "Connected"
        let reconnecting = s == CallState::Connected && media != Some(MediaState::Connected)
            && down_at.is_some_and(|d| now.saturating_duration_since(d) >= RECONNECTING_AFTER);
        if let Some(c) = self.calls.cur.as_mut().filter(|c| c.reconnecting != reconnecting) {
            c.reconnecting = reconnecting;
            dbg_conn(&format!("call: {}", if reconnecting { "reconnecting (media down)" } else { "media back, reconnected" }));
            let _ = self.out.send(Resp::CallReconnecting(reconnecting));
        }
        if let CallState::Ended(w) = &s {
            // the end came from Locus (our own hang-up ends the call before any locus is read): say why, in the log and to the user
            let l = end_locus;
            dbg_conn(&format!("call: end reason why={w} {} {} last_roap_error={}", reasons(&l), self_reason_fields(&l), if roap_error.is_empty() { "none" } else { &roap_error }));
            if let Some(t) = end_notice(&l, w) { dbg_conn(&format!("call: end notice: {t}")); let _ = self.out.send(Resp::Error(t)); }
            // The other side left but Locus still has us in the call: leave it, or we stay JOINED until the service releases
            // our media seconds later (self LEFT, MEDIA_RELEASED), and a call back in that time joins the old locus and never rings.
            let leave = self.calls.cur.as_ref().filter(|c| leave_due(v, c.outgoing || c.answered) && webex_host(&c.url))
                .map(|c| (format!("{}/participant/{}/leave", c.url, c.self_id), json!({"device": self.device_body(), "usingResource": null, "correlationId": jose::uuid()})));
            self.end_call(w); // the media stops first, as in `hang_up`
            if let Some((url, body)) = leave {
                let r = self.http_signal("PUT", &url, Some(body));
                dbg_conn(&format!("call: leave after the other side left -> {}", if r.is_ok() { "ok" } else { "failed" }));
            }
        } else { self.emit(s); }
        Ok(())
    }

    /// Mercury `locus.*` events and our own ticks while a call exists. An event's own full locus is applied as it is, a
    /// delta is merged into the locus we hold when its `baseSequence` is ours (`apply_event`); a GET happens for an
    /// event without enough (no locus, or a delta we can't apply: missed / out-of-order event), at most every 2 s, and as
    /// the slow fallback poll (`poll_due`). The official client caches an out-of-order event and syncs the locus when the
    /// missing one doesn't come in time; the next tick's GET (≤ 2 s) plays that part here.
    pub(crate) fn locus_event(&mut self, d: &Value) -> Result<(), String> {
        if let Some(m) = roap_in(d) {
            let ours = self.calls.cur.as_ref().is_some_and(|c| d["correlationId"].as_str().is_none_or(|x| x == c.correlation_id));
            if m.0 == "ERROR" {
                let e = roap_error(&d["message"]);
                dbg_conn(&format!("call: roap ERROR ours={ours} {e}"));
                if let Some(c) = self.calls.cur.as_mut().filter(|_| ours) { c.roap_error = e; }
            }
            if ours { self.handle_roap(m); } else { dbg_conn(&format!("call: roap {} for another correlation id, ignored", m.0)); }
            return Ok(());
        }
        let (tick, now) = (d["tick"].as_bool() == Some(true), Instant::now());
        if tick { self.calls.tick_queued.store(false, Ordering::SeqCst); self.share_tick(); self.share_rx_tick(); self.video_tick(); self.recovery_tick(); self.locus_keepalive_tick(); self.media_report_tick(); }
        // any locus event with its state: a group space's meeting starting / ending shows on the space
        else if full_locus(d).is_some() { self.space_meeting_locus(locus_of(d), &locus_url_of(d)); }
        let (url, carried) = match self.calls.cur.as_mut() {
            Some(c) if tick => {
                // the call statistics panel is open: a reading every 2 s (nothing while it is closed)
                if let Some(m) = c.media.as_ref().filter(|_| crate::cloud::media_stats::due(now)) { crate::cloud::media_stats::publish(m.stats()); }
                if c.stats_at.is_none_or(|t| now.saturating_duration_since(t) >= STATS_EVERY) {
                    c.stats_at = Some(now);
                    if let Some(m) = c.media.as_ref() {
                        let share = c.share.as_ref().map_or(String::new(), |s| format!(" share_pictures={}", s.sent()));
                        let cam = c.video.sent().map_or(String::new(), |n| format!(" camera_pictures={n}"));
                        dbg_conn(&format!("call: media {:?} rx={} tx={} rx_video={} rx_camera={} camera_decoded={}{share}{cam}", m.state(), m.rx_packets.load(Ordering::Relaxed), m.tx_frames.load(Ordering::Relaxed),
                            m.rx_video.load(Ordering::Relaxed), m.rx_main.load(Ordering::Relaxed), m.decoded_main.load(Ordering::Relaxed)));
                    }
                }
                if !poll_due(c.read_at, now, c.last == Some(CallState::Connected), c.stale) {
                    let v = c.view.clone();
                    return v.map_or(Ok(()), |v| self.evaluate(&v)); // the known state again: media may have connected meanwhile
                }
                (c.url.clone(), None)
            }
            Some(c) => {
                let u = locus_url_of(d);
                if !(u.is_empty() || same_locus(&u, &c.url)) { return Ok(()) }
                let ev = d["eventType"].as_str().unwrap_or("?").chars().filter(|c| c.is_ascii_graphic()).take(48).collect::<String>();
                match apply_event(&c.locus, c.seq, d) {
                    Apply::Discard => { dbg_conn(&format!("call: {ev} seq={} not newer than held seq={}, discarded", locus_seq(locus_of(d)), c.seq)); return Ok(()) }
                    Apply::Use(l) => (c.url.clone(), Some(l)),
                    Apply::Read => {
                        let l = locus_of(d);
                        if is_delta(l) { dbg_conn(&format!("call: {ev} delta base={} held seq={}: out of sync, re-reading the locus", seq_of(&l["baseSequence"]), c.seq)); }
                        if c.read_at.is_some_and(|t| now.saturating_duration_since(t) < MIN_READ_GAP) { c.stale = true; return Ok(()) } // the next tick reads
                        (c.url.clone(), None)
                    }
                }
            }
            None => {
                let u = locus_url_of(d);
                if tick || u.is_empty() { return Ok(()) }
                // No call of ours: only a locus that can be an incoming 1:1 call is read (meetings and others are not).
                if !idle_event_needs_read(d, &self.my_email) { return Ok(()) }
                (u, if is_delta(locus_of(d)) { None } else { full_locus(d).cloned() }) // a delta alone is no whole locus
            }
        };
        if !webex_host(&url) { return Ok(()); }
        let (l, how) = match carried {
            Some(l) => (l, "event"),
            None => {
                // marked read before the request: a failing GET (stalled network, 30 s timeout) waits for the next
                // poll instead of being retried on every tick
                if let Some(c) = self.calls.cur.as_mut() { c.read_at = Some(now); }
                let r = self.http("GET", &url, None)?;
                if let Some(c) = self.calls.cur.as_mut() { c.read_at = Some(now); c.stale = false; }
                (locus_of(&r).clone(), "read")
            }
        };
        if how == "read" { self.space_meeting_locus(&l, &url); }
        let seq = locus_seq(&l);
        if let Some(c) = self.calls.cur.as_mut() {
            if seq != 0 && seq < c.seq { dbg_conn("call: older locus ignored"); return Ok(()); }
            c.seq = c.seq.max(seq);
            c.locus = l.clone();
            c.fresh_at = Some(now);
        }
        let v = parse_locus(&l, &self.my_email);
        let v = LocusView { url: if v.url.is_empty() { url.clone() } else { v.url }, ..v };
        dbg_conn(&format!("call: {how} {} seq={seq} {} {}", d["eventType"].as_str().filter(|_| how == "event").unwrap_or(""), describe(&v), reasons(&l)));
        if let Some(c) = self.calls.cur.as_mut() {
            c.view = Some(v.clone());
            self.share_locus(&l);
            self.video_locus(&l);
            self.mute_sync(Some(&v));
            return self.evaluate(&v);
        }
        // A call someone else started: only real 1:1 calls that are ringing for us (never meetings), and never while busy.
        if v.kind == "CALL" && call_state(&v, false) == Some(CallState::Incoming) {
            let p = v.others.iter().find(|p| p.state == "JOINED").cloned().unwrap_or_default();
            let mut a = Active::new(v.url.clone(), v.self_id.clone(), v.self_url.clone(), false, p.name, p.email);
            (a.view, a.seq, a.read_at, a.locus) = (Some(v.clone()), seq, (how == "read").then_some(now), l.clone());
            self.calls.cur = Some(a);
            self.start_ticker();
            self.emit(CallState::Incoming);
            // Tell Locus this device is ringing (the caller then sees "ringing").
            let alert = json!({"device": self.device_body(), "correlationId": jose::uuid()});
            let _ = self.http("PUT", &format!("{}/participant/alert", v.url), Some(alert));
        }
        Ok(())
    }

    /// Reads the user's loci and reports how many active calls this account is still joined to (status line, no names).
    /// With `leave`, leaves those that THIS device is joined to (our own leftovers); anyone else's calls are left alone.
    pub(super) fn audit(&mut self, leave: bool) -> Result<(), String> {
        let v = self.http("GET", &self.url("locus", "/loci"), None)?;
        let loci = v["loci"].as_array().cloned().unwrap_or_default();
        let (mut active, mut left) = (0, 0);
        for l in &loci {
            let p = parse_locus(l, &self.my_email);
            if !(p.active && p.kind == "CALL" && p.self_state == "JOINED") { continue; }
            active += 1;
            let ours = p.self_devices.iter().any(|(u, s)| *u == self.device && s == "JOINED");
            if leave && ours && webex_host(&p.url) {
                let body = json!({"device": self.device_body(), "usingResource": null, "correlationId": jose::uuid()});
                if self.http("PUT", &format!("{}/participant/{}/leave", p.url, p.self_id), Some(body)).is_ok() { left += 1; }
            }
        }
        self.say(&format!("calls: {} loci, {active} active call(s) joined, {left} left (this device)", loci.len()));
        Ok(())
    }

    /// Follows a group space's meeting from any locus we see (event, read, join answer, the meetings list): a locus that
    /// belongs to a known group space (its `conversationUrl`; the official client's "Found conversation for locus url")
    /// marks the space "meeting in progress" while it runs. The UI hears only changes (`ListPatch::Meeting`).
    pub(crate) fn space_meeting_locus(&mut self, l: &Value, url: &str) {
        if st(&l["fullState"], "type").is_empty() { return } // a delta: says nothing about the meeting as a whole
        let url = Some(if url.is_empty() { locus_url_of(l) } else { url.to_string() }).filter(|u| webex_host(u)).unwrap_or_default();
        let conv = locus_conv_url(l);
        let Some(id) = space_of_locus(self.spaces.values().map(|s| (s.id.as_str(), s.locus_url.as_str(), s.direct)), &conv, &url) else { return };
        let running = meeting_running(&parse_locus(l, &self.my_email));
        let Some(sp) = self.spaces.get_mut(&id) else { return };
        if sp.meeting == running && (url.is_empty() || sp.locus_url == url) { return }
        sp.meeting = running;
        if !url.is_empty() { sp.locus_url = url.clone(); }
        dbg_conn(&format!("call: space meeting {}", if running { "in progress" } else { "over" }));
        let _ = self.out.send(Resp::List(crate::cloud::live_list::ListPatch::Meeting { space: id, locus_url: url, active: running }));
    }
}

/// The join body of every Locus join (`POST /loci/call` and `POST {locusUrl}/participant`): our device, the ROAP OFFER,
/// and for `/loci/call` whom to call (`invitee.address`: a person's address, or a space's conversation url).
pub fn join_body(device: Value, correlation_id: &str, offer: &str, muted: bool, invitee: Option<&str>) -> Value {
    let mut b = json!({"device": device, "usingResource": null, "moveMediaToResource": false, "correlationId": correlation_id,
        "respOnlySdp": true, "allowMultiDevice": true, "ensureConversation": false, "supportsNativeLobby": 1,
        "clientMediaPreferences": {"preferTranscoding": true}, "localMedias": [{"localSdp": roap_local_sdp("OFFER", Some(offer), 1, muted)}]});
    if let Some(a) = invitee { b["invitee"] = json!({"address": a}); }
    b
}

/// Where a space meeting is joined: on the space's locus (`Some(locus url)`, the conversation url kept as the fallback
/// invitee), or created with the conversation url as the invitee (`None`). Webex https urls only; None when neither is known.
pub fn space_join_target(locus_url: &str, conv_url: &str) -> Option<(Option<String>, String)> {
    let ok = |u: &str| (u.starts_with("https://") && webex_host(u)).then(|| u.to_string());
    let conv = ok(conv_url).unwrap_or_default();
    match ok(locus_url) {
        Some(l) => Some((Some(l), conv)),
        None if !conv.is_empty() => Some((None, conv)),
        None => None,
    }
}

/// The conversation a locus belongs to (`conversationUrl`, or `info.conversationUrl`).
pub fn locus_conv_url(l: &Value) -> String {
    [st(l, "conversationUrl"), st(&l["info"], "conversationUrl")].into_iter().find(|u| !u.is_empty()).unwrap_or_default()
}

/// The conversation id at the end of a conversation url (`…/conversations/{id}`); a space's id is that id.
pub fn conv_id(url: &str) -> Option<&str> {
    url.split("/conversations/").nth(1).map(|r| r.split(['/', '?']).next().unwrap_or("")).filter(|s| !s.is_empty())
}

/// The group space (id) a locus belongs to: its conversation url names the space, or the space's known locus url is this
/// locus. Never a direct space (its calls are 1:1 calls). `spaces`: (id, locus url, direct).
pub fn space_of_locus<'a>(mut spaces: impl Iterator<Item = (&'a str, &'a str, bool)>, conv_url: &str, locus_url: &str) -> Option<String> {
    let cid = conv_id(conv_url);
    spaces.find(|(id, lu, direct)| !direct && (cid.is_some_and(|c| c.eq_ignore_ascii_case(id)) || (!lu.is_empty() && !locus_url.is_empty() && same_locus(lu, locus_url))))
        .map(|(id, _, _)| id.to_string())
}

/// A space meeting is in progress: its locus is active and someone (me included) is in it.
pub fn meeting_running(v: &LocusView) -> bool {
    v.active && (v.self_state == "JOINED" || v.others.iter().any(|p| p.state == "JOINED" && !p.left()))
}

/// Our state in a group space's meeting: in it (self JOINED) = connected, whoever else is there yet; before that
/// connecting (lobby, join in flight). It ends only when we left / were removed or the meeting ended, never because the
/// others left (a 1:1 call's `call_state` ends then).
pub fn group_state(v: &LocusView) -> Option<CallState> {
    match v.self_state.as_str() {
        "LEFT" | "DECLINED" => Some(CallState::Ended("left".into())),
        _ if !v.active && !v.kind.is_empty() => Some(CallState::Ended("left".into())),
        "JOINED" => Some(CallState::Connected),
        _ => Some(CallState::Connecting),
    }
}

#[cfg(test)]
mod join_tests {
    use super::*;

    const CONV: &str = "https://conv-a.wbx2.com/conversation/api/v1/conversations/5e1d2c3b-aaaa-bbbb-cccc-0123456789ab";
    const LOCUS: &str = "https://locus-a.wbx2.com/locus/api/v1/loci/9f8e7d6c-1111-2222-3333-444455556666";

    /// A space meeting's locus in the recorded shape (Mercury `locus.difference` / GET): `conversationUrl`, `fullState`,
    /// `self`, `participants` with person and devices.
    fn space_locus(active: bool, me: &str, others: &[(&str, &str)]) -> Value {
        let mut ps = vec![json!({"id": "p-me", "type": "USER", "state": me, "person": {"email": "me@example.com", "name": "Ich"}, "devices": [{"url": "https://wdm-a.wbx2.com/wdm/api/v1/devices/d1", "state": me}]})];
        for (i, (email, state)) in others.iter().enumerate() {
            ps.push(json!({"id": format!("p{i}"), "type": "USER", "state": state, "person": {"email": email, "name": email}, "devices": [{"url": format!("https://wdm-a.wbx2.com/wdm/api/v1/devices/o{i}"), "state": state}]}));
        }
        json!({"url": LOCUS, "conversationUrl": CONV,
            "fullState": {"type": "MEETING", "active": active, "state": if active { "ACTIVE" } else { "INACTIVE" }},
            "self": {"id": "p-me", "state": me, "url": format!("{LOCUS}/participant/p-me"), "devices": [{"url": "https://wdm-a.wbx2.com/wdm/api/v1/devices/d1", "state": me}]},
            "participants": ps, "sequence": {"entries": [5], "rangeStart": 0, "rangeEnd": 0}})
    }

    /// The space join reuses the call / answer body; only `/loci/call` names the invitee (the space's conversation url).
    #[test]
    fn space_join_body_is_the_call_body_with_the_conversation_as_invitee() {
        let dev = json!({"url": "https://wdm-a.wbx2.com/wdm/api/v1/devices/d1", "deviceType": "DESKTOP"});
        let b = join_body(dev.clone(), "corr-1", "v=0\r\n", false, Some(CONV));
        assert_eq!(b["invitee"]["address"], CONV);
        assert_eq!(b["correlationId"], "corr-1");
        assert_eq!(b["clientMediaPreferences"]["preferTranscoding"], true);
        assert_eq!(b["supportsNativeLobby"], 1);
        let sdp: Value = serde_json::from_str(b["localMedias"][0]["localSdp"].as_str().unwrap()).unwrap();
        assert_eq!(sdp["roapMessage"]["messageType"], "OFFER");
        assert_eq!(sdp["roapMessage"]["sdps"][0], "v=0\r\n");
        let p = join_body(dev, "corr-1", "v=0\r\n", true, None);
        assert!(p.get("invitee").is_none(), "a locus join names nobody");
        let sdp: Value = serde_json::from_str(p["localMedias"][0]["localSdp"].as_str().unwrap()).unwrap();
        assert_eq!(sdp["audioMuted"], true);
    }

    /// Known locus: join it (conversation as the fallback); none: create it with the conversation; foreign urls never.
    #[test]
    fn space_join_target_prefers_the_spaces_locus() {
        assert_eq!(space_join_target(LOCUS, CONV), Some((Some(LOCUS.to_string()), CONV.to_string())));
        assert_eq!(space_join_target("", CONV), Some((None, CONV.to_string())));
        assert_eq!(space_join_target("https://evil.example.com/loci/1", CONV), Some((None, CONV.to_string())));
        assert_eq!(space_join_target("", "http://conv-a.wbx2.com/conversation/api/v1/conversations/x"), None);
        assert_eq!(space_join_target("", ""), None);
    }

    /// A locus maps to its group space by conversation id, or by the space's known locus url (another Locus host too).
    #[test]
    fn a_locus_finds_its_group_space() {
        let id = "5e1d2c3b-aaaa-bbbb-cccc-0123456789ab";
        let spaces = [("dm", "", true), (id, "", false), ("other", "", false)];
        assert_eq!(space_of_locus(spaces.iter().copied(), CONV, LOCUS).as_deref(), Some(id));
        assert_eq!(conv_id(CONV), Some(id));
        let by_locus = [("s2", "https://locus-b.wbx2.com/locus/api/v1/loci/9f8e7d6c-1111-2222-3333-444455556666", false)];
        assert_eq!(space_of_locus(by_locus.iter().copied(), "", LOCUS).as_deref(), Some("s2"));
        // a direct space with that conversation is no space meeting; an unknown conversation neither
        assert_eq!(space_of_locus([(id, "", true)].into_iter(), CONV, LOCUS), None);
        assert_eq!(space_of_locus(spaces.iter().copied(), "https://conv-a.wbx2.com/conversation/api/v1/conversations/zzz", ""), None);
        assert_eq!(locus_conv_url(&json!({"info": {"conversationUrl": CONV}})), CONV);
    }

    /// "Meeting in progress": active with someone joined; not before anyone is in it, not once it is over.
    #[test]
    fn meeting_in_progress_needs_an_active_locus_with_someone_in_it() {
        let v = |l: &Value| parse_locus(l, "me@example.com");
        assert!(meeting_running(&v(&space_locus(true, "IDLE", &[("a@example.com", "JOINED")]))));
        assert!(meeting_running(&v(&space_locus(true, "JOINED", &[]))));
        assert!(!meeting_running(&v(&space_locus(true, "IDLE", &[("a@example.com", "IDLE")]))));
        assert!(!meeting_running(&v(&space_locus(false, "LEFT", &[("a@example.com", "LEFT")]))));
    }

    /// In a space meeting we are connected as soon as we are in it, alone too, and stay when the others leave; it ends
    /// when we leave or the meeting ends. A 1:1 call ends when the other side leaves (the contrast).
    #[test]
    fn a_space_meeting_survives_others_leaving() {
        let v = |l: &Value| parse_locus(l, "me@example.com");
        assert_eq!(group_state(&v(&space_locus(true, "JOINED", &[]))), Some(CallState::Connected));
        assert_eq!(group_state(&v(&space_locus(true, "JOINED", &[("a@example.com", "JOINED"), ("b@example.com", "JOINED")]))), Some(CallState::Connected));
        let after = v(&space_locus(true, "JOINED", &[("a@example.com", "LEFT"), ("b@example.com", "LEFT")]));
        assert_eq!(group_state(&after), Some(CallState::Connected));
        assert_eq!(call_state(&after, true), Some(CallState::Ended("left".into())));
        assert_eq!(group_state(&v(&space_locus(true, "IDLE", &[("a@example.com", "JOINED")]))), Some(CallState::Connecting));
        assert_eq!(group_state(&v(&space_locus(true, "LEFT", &[("a@example.com", "JOINED")]))), Some(CallState::Ended("left".into())));
        assert_eq!(group_state(&v(&space_locus(false, "JOINED", &[]))), Some(CallState::Ended("left".into())));
    }

    /// The join answer of `/loci/call` for a space (recorded shape: `locus` + `mediaConnections`): its locus url, our ids
    /// and the media id are found as for a 1:1 call.
    #[test]
    fn the_space_join_answer_is_read_like_a_call() {
        let mut l = space_locus(true, "JOINED", &[("a@example.com", "JOINED")]);
        l["self"]["devices"][0]["mediaConnections"] = json!([{"mediaId": "m-1", "type": "SDP"}]);
        let r = json!({"locus": l, "mediaConnections": [{"mediaId": "m-1", "type": "SDP"}]});
        let v = parse_locus(locus_of(&r), "me@example.com");
        assert_eq!(v.url, LOCUS);
        assert_eq!(v.self_url, format!("{LOCUS}/participant/p-me"));
        assert_eq!(media_id_of(&r, "https://wdm-a.wbx2.com/wdm/api/v1/devices/d1"), "m-1");
        assert_eq!(locus_conv_url(locus_of(&r)), CONV);
        assert!(full_locus(&r).is_some(), "the event / answer carries the whole locus");
    }
}
