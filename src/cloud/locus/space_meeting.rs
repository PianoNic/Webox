//! A group space's meeting, started and joined the way current Webex clients do it.
//!
//! The old Spark "space meeting" (a locus bound to the conversation: `POST {conversation's locusUrl}/participant`, or
//! `POST /loci/call` with the conversation url as the invitee) is retired: Locus answers 403 2403134 "its meeting type is
//! no longer supported" and 2409118 "not eligible to be dial using the space url", and meeting info for a conversation
//! url answers 403 403060 "v0 Spark or v1 Space is no longer supported". Webex now ties an ad-hoc Webex meeting to the
//! space (a "unified space meeting"; the device policy `support-adhoc-usm`). webex-js-sdk (plugin-meetings,
//! `MeetingInfoV2.createAdhocSpaceMeeting`, `Meetings.fetchUserPreferredWebexSite`, `MeetingUtil.joinMeeting`):
//!   1. the user's Webex site: `GET {hydra}/meetingPreferences` (`sites[]`, the `default` one, else the first), else
//!      `GET {conversation}/users` (`userPreferences.userPreferencesItems.preferredWebExSite`). Webox asks the second
//!      first: it needs no meeting scope on the token, the first one answers 403 without it;
//!   2. `GET {conversationUrl}?includeParticipants=true`, then `POST https://{site}/wbxappapi/v2/meetings/spaceInstant`
//!      (`title` = the conversation's `displayName`, `spaceUrl`, `keyUrl` = its `encryptionKeyUrl`, `kroUrl` = its
//!      `kmsResourceObjectUrl`, `invitees[{email, ciUserUuid}]`, `schedule: false`). Every member gets the same meeting:
//!      the first one creates it (host), the others get it as cohosts. The answer is the meeting info (`locusClusterUrl`,
//!      `sipUri`, `meetingJoinUrl`, `meetingNumber`, `permissionToken`, `locusUrl` once it runs);
//!   3. the join: `POST {locusUrl}/participant` when the answer names the meeting's locus, else
//!      `POST https://{locusClusterUrl}/locus/api/v1/loci/call?alternateRedirect=true` with
//!      `invitee.address` = `meetingJoinUrl` (else `sipUri`, else `wbxmn:{meetingNumber}`); both with the
//!      `permissionToken` and the usual ROAP OFFER.
//!
//! Without a Webex site the SDK falls back to the old way, and so does Webox (`session::join_space`).
use super::*;

/// Locus / meeting-info error codes that say "this is the retired way to meet in a space", not "you may not meet here".
pub const RETIRED_SPACE_MEETING: [u64; 3] = [2403134, 2409118, 403060];

/// The service's error code in a `http()` error ("POST <url> → 403 {\"errorCode\":…}"): Locus says `errorCode`,
/// wbxappapi says `code`.
pub fn error_code(err: &str) -> Option<u64> {
    let body = err.split(" → ").nth(1)?.split_once(' ')?.1;
    let v: Value = serde_json::from_str(body.trim()).ok()?;
    let num = |c: &Value| c.as_u64().or_else(|| c.as_str().and_then(|s| s.trim().parse().ok()));
    num(&v["errorCode"]).or_else(|| num(&v["code"]))
}

/// The answer said the old space meeting is gone: the wrong method, not a refusal (calling stays offered).
pub fn retired(err: &str) -> bool { error_code(err).is_some_and(|c| RETIRED_SPACE_MEETING.contains(&c)) }

/// A Webex site host name ("example.webex.com"): only hosts below Webex's own domains, so the bearer never leaves Webex.
fn site_host(s: &str) -> Option<String> {
    let s = s.trim().trim_start_matches("https://").trim_end_matches('/').to_ascii_lowercase();
    let plain = !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    (plain && webex_host(&format!("https://{s}/"))).then_some(s)
}

/// The preferred site from `GET {conversation}/users`.
pub fn preferred_site(user: &Value) -> Option<String> {
    site_host(user["userPreferences"]["userPreferencesItems"]["preferredWebExSite"].as_str()?)
}

/// The site from `GET {hydra}/meetingPreferences`: the default one, else the first (`parseDefaultSiteFromMeetingPreferences`).
pub fn default_site(prefs: &Value) -> Option<String> {
    let sites = prefs["sites"].as_array()?;
    let s = sites.iter().find(|s| s["default"].as_bool() == Some(true)).or(sites.first())?;
    site_host(s["siteUrl"].as_str()?)
}

pub fn space_instant_url(site: &str) -> String { format!("https://{site}/wbxappapi/v2/meetings/spaceInstant") }

/// The `spaceInstant` body from the conversation (read with its participants), as `createAdhocSpaceMeetingOrEnableStaticMeetingLink`.
pub fn space_instant_body(conv: &Value) -> Value {
    let invitees: Vec<Value> = conv["participants"]["items"].as_array().into_iter().flatten()
        .map(|p| json!({"email": p["emailAddress"], "ciUserUuid": p["entryUUID"]})).collect();
    json!({"title": conv["displayName"], "spaceUrl": conv["url"], "keyUrl": conv["encryptionKeyUrl"],
        "kroUrl": conv["kmsResourceObjectUrl"], "invitees": invitees, "schedule": false})
}

/// How the meeting of a `spaceInstant` answer is joined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeetingJoin {
    /// `POST {locus}/participant`: the meeting runs and the answer names its locus.
    Locus(String),
    /// `POST {cluster}/loci/call` with `invitee.address`.
    Call { cluster: String, address: String },
}

/// The join of the meeting in a `spaceInstant` answer, and its `permissionToken` (empty when none). `default_locus` is the
/// catalog's Locus (`…/locus/api/v1`), used when the answer names no cluster. `None`: nothing to join in the answer.
pub fn meeting_join(info: &Value, default_locus: &str) -> Option<(MeetingJoin, String)> {
    let token = st(info, "permissionToken");
    let locus = st(info, "locusUrl");
    if locus.starts_with("https://") && webex_host(&locus) { return Some((MeetingJoin::Locus(locus), token)) }
    let number = st(info, "meetingNumber");
    let address = [st(info, "meetingJoinUrl"), st(info, "sipUri"), st(info, "sipMeetingUri")].into_iter().find(|a| !a.is_empty())
        .or_else(|| (!number.is_empty()).then(|| format!("wbxmn:{number}")))?;
    let cluster = site_host(&st(info, "locusClusterUrl")).map(|h| format!("https://{h}/locus/api/v1")).unwrap_or_else(|| default_locus.trim_end_matches('/').to_string());
    (!cluster.is_empty()).then_some((MeetingJoin::Call { cluster, address }, token))
}

/// A join body with the meeting's `permissionToken` (none: unchanged).
pub fn with_permission(mut body: Value, token: &str) -> Value {
    if !token.is_empty() { body["permissionToken"] = json!(token); }
    body
}

impl Session {
    /// The user's Webex site (`None`: the account has none, or it could not be read).
    fn webex_site(&self) -> Option<String> {
        if let Some(s) = self.http("GET", &self.url("conversation", "/users"), None).ok().and_then(|u| preferred_site(&u)) { return Some(s) }
        let hydra = self.svc.get("hydra").cloned().unwrap_or_else(|| crate::cloud::meetcall::HYDRA.to_string());
        self.http("GET", &format!("{hydra}/meetingPreferences"), None).ok().and_then(|v| default_site(&v))
    }

    /// The space's meeting (`spaceInstant`): created when none exists yet, else the running one. `Ok(None)`: no Webex site.
    pub(super) fn space_instant(&self, conv_url: &str) -> Result<Option<Value>, String> {
        let Some(site) = self.webex_site() else { dbg_conn("call: space meeting: no Webex site known, the old space meeting is used"); return Ok(None) };
        let conv = self.http("GET", &format!("{conv_url}?includeParticipants=true&activitiesLimit=0"), None)?;
        dbg_conn(&format!("call: space meeting: POST spaceInstant ({} invitee(s))", conv["participants"]["items"].as_array().map_or(0, |a| a.len())));
        let info = self.http("POST", &space_instant_url(&site), Some(space_instant_body(&conv)))?;
        dbg_conn(&format!("call: space meeting: {} meeting, status {}, role {}, locus {}", if info["unifiedSpaceMeeting"].as_bool() == Some(true) { "unified space" } else { "other" },
            st(&info, "status"), st(&info, "roleType"), if st(&info, "locusUrl").is_empty() { "not running yet" } else { "known" }));
        Ok(Some(info))
    }

    /// Joins the meeting of a `spaceInstant` answer with our OFFER (`body`: `join_body` without an invitee).
    pub(super) fn join_meeting(&self, info: &Value, body: Value) -> Result<Value, String> {
        let (target, token) = meeting_join(info, &self.url("locus", "")).ok_or_else(|| crate::trq!("The meeting has no join address.").into_owned())?;
        let mut body = with_permission(body, &token);
        match target {
            MeetingJoin::Locus(l) => {
                dbg_conn("call: space meeting: POST /participant on the meeting's locus (with ROAP offer)");
                self.http("POST", &format!("{l}/participant"), Some(body))
            }
            MeetingJoin::Call { cluster, address } => {
                dbg_conn("call: space meeting: POST /loci/call (the meeting as invitee, with ROAP offer)");
                body["invitee"] = json!({"address": address});
                self.http("POST", &format!("{cluster}/loci/call?alternateRedirect=true"), Some(body))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_space_meeting_codes_are_no_refusal() {
        let locus = r#"POST https://locus-a.wbx2.com/locus/api/v1/loci/x/participant → 403 {"errorCode":2403134,"message":"This meeting isn't available because its meeting type is no longer supported"}"#;
        let dial = r#"POST https://locus-a.wbx2.com/locus/api/v1/loci/call → 403 {"errorCode":2409118,"message":"This user is not eligible to be dial using the space url"}"#;
        let info = r#"POST https://site.webex.com/wbxappapi/v1/meetingInfo → 403 {"code":403060,"message":"no longer supported"}"#;
        for e in [locus, dial, info] { assert!(retired(e), "{e}"); }
        assert_eq!(error_code(dial), Some(2409118));
        assert_eq!(error_code(info), Some(403060));
        let other = r#"POST https://locus-a.wbx2.com/locus/api/v1/loci/call → 403 {"errorCode":2403001,"message":"no"}"#;
        assert!(!retired(other));
        assert!(!retired("POST https://x.webex.com → 403 not json"));
        assert_eq!(error_code("no arrow"), None);
    }

    #[test]
    fn the_site_comes_from_the_user_or_the_meeting_preferences() {
        let user = json!({"userPreferences": {"userPreferencesItems": {"preferredWebExSite": "Example.webex.com"}}});
        assert_eq!(preferred_site(&user).as_deref(), Some("example.webex.com"));
        assert_eq!(preferred_site(&json!({})), None);
        // never a host outside Webex, nor anything that is not a plain host name
        for bad in ["evil.example.com", "a.webex.com@evil.com", "a.webex.com/x", "webex.com"] {
            assert_eq!(preferred_site(&json!({"userPreferences": {"userPreferencesItems": {"preferredWebExSite": bad}}})), None, "{bad}");
        }
        let prefs = json!({"sites": [{"siteUrl": "one.webex.com"}, {"siteUrl": "two.webex.com", "default": true}]});
        assert_eq!(default_site(&prefs).as_deref(), Some("two.webex.com"));
        assert_eq!(default_site(&json!({"sites": [{"siteUrl": "one.webex.com"}]})).as_deref(), Some("one.webex.com"));
        assert_eq!(default_site(&json!({"sites": []})), None);
        assert_eq!(space_instant_url("one.webex.com"), "https://one.webex.com/wbxappapi/v2/meetings/spaceInstant");
    }

    #[test]
    fn space_instant_body_matches_the_sdk() {
        let conv = json!({"url": "https://conv-k.wbx2.com/conversation/api/v1/conversations/c1", "displayName": "eyJ.title",
            "encryptionKeyUrl": "kms://kms.wbx2.com/keys/k1", "kmsResourceObjectUrl": "kms://kms.wbx2.com/resources/r1",
            "participants": {"items": [{"emailAddress": "a@example.com", "entryUUID": "u1"}, {"emailAddress": "b@example.com", "entryUUID": "u2"}]}});
        assert_eq!(space_instant_body(&conv), json!({"title": "eyJ.title", "spaceUrl": "https://conv-k.wbx2.com/conversation/api/v1/conversations/c1",
            "keyUrl": "kms://kms.wbx2.com/keys/k1", "kroUrl": "kms://kms.wbx2.com/resources/r1",
            "invitees": [{"email": "a@example.com", "ciUserUuid": "u1"}, {"email": "b@example.com", "ciUserUuid": "u2"}], "schedule": false}));
    }

    #[test]
    fn the_meeting_is_joined_on_its_locus_or_called_on_its_cluster() {
        const DEF: &str = "https://locus-k.wbx2.com/locus/api/v1";
        let info = json!({"locusClusterUrl": "locus-b.wbx2.com", "meetingJoinUrl": "https://s.webex.com/s/j.php?MTID=m1",
            "sipUri": "1@s.webex.com", "meetingNumber": "1", "permissionToken": "pt"});
        assert_eq!(meeting_join(&info, DEF), Some((MeetingJoin::Call { cluster: "https://locus-b.wbx2.com/locus/api/v1".into(),
            address: "https://s.webex.com/s/j.php?MTID=m1".into() }, "pt".into())));
        // a running meeting names its locus
        let running = json!({"locusUrl": "https://locus-b.wbx2.com/locus/api/v1/loci/l1", "sipUri": "1@s.webex.com"});
        assert_eq!(meeting_join(&running, DEF), Some((MeetingJoin::Locus("https://locus-b.wbx2.com/locus/api/v1/loci/l1".into()), String::new())));
        // no cluster (or one outside Webex): the catalog's Locus; the SIP address, else the meeting number
        let sip = json!({"locusClusterUrl": "evil.example.com", "sipUri": "1@s.webex.com"});
        assert_eq!(meeting_join(&sip, DEF), Some((MeetingJoin::Call { cluster: DEF.into(), address: "1@s.webex.com".into() }, String::new())));
        assert_eq!(meeting_join(&json!({"meetingNumber": "27"}), DEF).map(|(j, _)| j), Some(MeetingJoin::Call { cluster: DEF.into(), address: "wbxmn:27".into() }));
        assert_eq!(meeting_join(&json!({"locusUrl": "https://evil.example.com/loci/1"}), DEF), None);
        assert_eq!(with_permission(json!({"a": 1}), "pt"), json!({"a": 1, "permissionToken": "pt"}));
        assert_eq!(with_permission(json!({"a": 1}), ""), json!({"a": 1}));
    }
}
