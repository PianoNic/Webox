//! A group space's meeting, started and joined the way current Webex clients do it.
//!
//! The old Spark "space meeting" (a locus bound to the conversation: `POST {conversation's locusUrl}/participant`, or
//! `POST /loci/call` with the conversation url as the invitee) is retired: Locus answers 403 2403134 "its meeting type is
//! no longer supported" and 2409118 "not eligible to be dial using the space url", and meeting info for a conversation
//! url answers 403 403060 "v0 Spark or v1 Space is no longer supported". Webex now ties an ad-hoc Webex meeting to the
//! space (a "unified space meeting"; the device policy `support-adhoc-usm`). webex-js-sdk (plugin-meetings,
//! `MeetingInfoV2.createAdhocSpaceMeeting`, `Meetings.fetchUserPreferredWebexSite`, `MeetingUtil.joinMeeting`):
//!   1. the user's Webex site (`Session::webex_site`, the first source that names one; see `SITE_SOURCES`). The SDK asks
//!      `GET {hecate}/meetingPreferences`, then `GET {conversation}/users`; the official desktop client, when the user has
//!      no preferred site ("Prefer site is empty, try to get from U2C", "Param site is empty, will find
//!      webex-appapi-service in U2C"), takes the host of the catalog's `webex-appapi-service` (`https://<host>/wbxappapi/v1`):
//!      the account has no Meetings site of its own then (no Meetings license). That host answers `spaceInstant` for an
//!      account with a site of its own with 404 99009 "Cannot find the data", so it is the last source, and its 404 reads
//!      as "no site";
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
//! Without a Webex site the SDK falls back to the old way. That way is retired (above), so Webox says "Couldn't find your
//! Webex Meetings site" instead and logs every lookup that failed, with the service's error code.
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

/// The site from `GET {hecate}/meetingPreferences` or the public `GET /meetingPreferences/sites`: the default one, else the
/// first (`parseDefaultSiteFromMeetingPreferences`).
pub fn default_site(prefs: &Value) -> Option<String> {
    let sites = prefs["sites"].as_array()?;
    let s = sites.iter().find(|s| s["default"].as_bool() == Some(true)).or(sites.first())?;
    site_host(s["siteUrl"].as_str()?)
}

/// The site from identity's `GET Users/me`: `userPreferences` holds `"preferredWebExSite":"<host>"` as a string (a list of
/// them, or an object), else the sites the user has a license on (`trainSiteNames`, then `linkedTrainSiteNames`).
pub fn identity_site(me: &Value) -> Option<String> {
    let pref = |s: &str| s.split_once("preferredWebExSite").and_then(|(_, r)| r.split('"').map(str::trim).find(|p| !p.is_empty() && *p != ":")).and_then(site_host);
    let prefs = &me["userPreferences"];
    let from_prefs = match prefs {
        Value::Array(a) => a.iter().filter_map(Value::as_str).find_map(pref),
        Value::String(s) => pref(s),
        Value::Object(_) => prefs["preferredWebExSite"].as_str().and_then(site_host),
        _ => None,
    };
    let first = |k: &str| me[k].as_array().into_iter().flatten().filter_map(Value::as_str).find_map(site_host);
    // a Meetings license names its site last: "MC_<id>_<site>"
    let licensed = || me["licenseID"].as_array().into_iter().flatten().filter_map(Value::as_str).find_map(|l| site_host(l.rsplit('_').next()?));
    from_prefs.or_else(|| first("trainSiteNames")).or_else(|| first("linkedTrainSiteNames")).or_else(licensed)
}

/// The site from the device registration's answer: a `preferredWebExSite` anywhere in it (`userPreferences`, settings).
pub fn device_site(dev: &Value) -> Option<String> {
    match dev {
        Value::Object(m) => m.get("preferredWebExSite").and_then(Value::as_str).and_then(site_host).or_else(|| m.values().find_map(device_site)),
        Value::Array(a) => a.iter().find_map(device_site),
        _ => None,
    }
}

/// The catalog services whose host serves `wbxappapi` without a site of the user's own: what the official client uses when
/// the preferred site is empty.
pub const APPAPI_SERVICES: [&str; 3] = ["webex-appapi-service", "wbxappapi", "meetingsapi"];

/// The `wbxappapi` host the u2c catalog names (`APPAPI_SERVICES`, in order).
pub fn catalog_site(svc: &std::collections::HashMap<String, String>) -> Option<String> {
    APPAPI_SERVICES.iter().filter_map(|k| svc.get(*k)).find_map(|u| site_host(u.trim_start_matches("https://").split('/').next()?))
}

/// The session's cache of the site found (`svc` key): looked up once per sign-in.
pub const SITE_KEY: &str = "@webexSite";
/// The device registration's site (`svc` key, set at sign-in when the answer names one).
pub const DEVICE_SITE_KEY: &str = "@deviceWebexSite";

/// The site lookups, in the order they are tried: what needs no request first, the user's own preferred site before the
/// sites the user is licensed on, and the catalog's site-less `wbxappapi` host last.
pub const SITE_SOURCES: [&str; 6] = ["device registration", "conversation users", "identity me", "hecate meetingPreferences", "public API meetingPreferences/sites", "catalog webex-appapi-service"];

/// Reads the site out of a lookup's answer.
type SiteOf = fn(&Value) -> Option<String>;

/// One lookup's outcome for the log: why it gave no site (`failure_log` form for a refused request).
pub fn lookup_failure(source: &str, r: &Result<Value, String>) -> String {
    match r {
        Err(e) => format!("{source}: {}", crate::cloud::report::failure_log(e)),
        Ok(_) => format!("{source}: answered without a site"),
    }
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
    /// The user's Webex site: the first of `SITE_SOURCES` that names one, kept for the session. `Err`: none did; the text
    /// lists every lookup and why it gave nothing (the service's whole error code and message for a refused request).
    pub(super) fn webex_site(&mut self) -> Result<String, String> {
        if let Some(s) = self.svc.get(SITE_KEY).filter(|s| !s.is_empty()) { return Ok(s.clone()) }
        let mut fails = Vec::new();
        let mut found = None;
        for (i, source) in SITE_SOURCES.iter().enumerate() {
            let none = |why: &str| format!("{source}: {why}");
            let (r, site): (Result<Value, String>, SiteOf) = match i {
                0 => match self.svc.get(DEVICE_SITE_KEY).filter(|s| !s.is_empty()) {
                    Some(s) => { found = Some(s.clone()); break }
                    None => { fails.push(none("no preferredWebExSite")); continue }
                },
                1 => (self.http("GET", &self.url("conversation", "/users"), None), preferred_site),
                2 => {
                    let base = self.svc.get("identity").cloned().unwrap_or_else(|| "https://identity.webex.com".into());
                    (self.http("GET", &format!("{base}/identity/scim/v1/Users/me"), None), identity_site)
                }
                3 => match self.svc.get("hecate").cloned() {
                    Some(h) => (self.http("GET", &format!("{h}/meetingPreferences"), None), default_site),
                    None => { fails.push(none("not in the service catalog")); continue }
                },
                4 => (self.http("GET", &format!("{}/meetingPreferences/sites", crate::cloud::meetcall::HYDRA), None), default_site),
                _ => match catalog_site(&self.svc) {
                    Some(s) => { found = Some(s); break }
                    None => { fails.push(none("not in the service catalog")); continue }
                },
            };
            match r.as_ref().ok().and_then(site) {
                Some(s) => { found = Some(s); break }
                None => fails.push(lookup_failure(source, &r)),
            }
        }
        let Some(s) = found else { return Err(fails.join("; ")) };
        // every source before the one that named the site left one line
        let from = SITE_SOURCES[fails.len().min(SITE_SOURCES.len() - 1)];
        dbg_conn(&format!("call: space meeting: Webex site from {from}{}", if fails.is_empty() { String::new() } else { format!(" (before it: {})", fails.join("; ")) }));
        self.svc.insert(SITE_KEY.into(), s.clone());
        Ok(s)
    }

    /// The space's meeting (`spaceInstant` on `site`): created when none exists yet, else the running one.
    pub(super) fn space_instant(&self, site: &str, conv_url: &str) -> Result<Value, String> {
        let conv = self.http("GET", &format!("{conv_url}?includeParticipants=true&activitiesLimit=0"), None)?;
        dbg_conn(&format!("call: space meeting: POST spaceInstant ({} invitee(s))", conv["participants"]["items"].as_array().map_or(0, |a| a.len())));
        let info = self.http("POST", &space_instant_url(site), Some(space_instant_body(&conv)))?;
        dbg_conn(&format!("call: space meeting: {} meeting, status {}, role {}, locus {}", if info["unifiedSpaceMeeting"].as_bool() == Some(true) { "unified space" } else { "other" },
            st(&info, "status"), st(&info, "roleType"), if st(&info, "locusUrl").is_empty() { "not running yet" } else { "known" }));
        Ok(info)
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

    /// Identity's `Users/me` as it answers (made-up values): `userPreferences` is a list of `"key":"value"` strings.
    #[test]
    fn the_site_comes_from_identity_me() {
        let me = json!({"userName": "a@example.com", "entitlements": ["basic-meeting", "spark"],
            "licenseID": ["MC_00000000-0000-4000-8000-000000000001_lic.webex.com"],
            "userPreferences": ["\"someOther\":\"x\"", "\"preferredWebExSite\":\"Pref.webex.com\""],
            "trainSiteNames": ["train.webex.com"], "linkedTrainSiteNames": ["linked.webex.com"]});
        assert_eq!(identity_site(&me).as_deref(), Some("pref.webex.com"));
        // no preferred site: the licensed site, then the linked one
        let mut m = me.clone();
        m["userPreferences"] = json!(["\"preferredWebExSite\":\"\""]);
        assert_eq!(identity_site(&m).as_deref(), Some("train.webex.com"));
        m["trainSiteNames"] = json!([]);
        assert_eq!(identity_site(&m).as_deref(), Some("linked.webex.com"));
        m["linkedTrainSiteNames"] = json!([]);
        assert_eq!(identity_site(&m).as_deref(), Some("lic.webex.com"), "the Meetings license names the site last");
        // the other shapes of userPreferences
        assert_eq!(identity_site(&json!({"userPreferences": {"preferredWebExSite": "obj.webex.com"}})).as_deref(), Some("obj.webex.com"));
        assert_eq!(identity_site(&json!({"userPreferences": "\"preferredWebExSite\" : \"str.webex.com\""})).as_deref(), Some("str.webex.com"));
        // a basic account: nothing
        assert_eq!(identity_site(&json!({"userName": "a@example.com", "entitlements": ["basic-meeting"], "userPreferences": []})), None);
        assert_eq!(identity_site(&json!({"userPreferences": ["\"preferredWebExSite\":\"evil.example.com\""]})), None);
    }

    /// The device registration's answer (made-up values): a `preferredWebExSite` anywhere in it.
    #[test]
    fn the_site_comes_from_the_device_registration() {
        let dev = json!({"url": "https://wdm-a.wbx2.com/wdm/api/v1/devices/d1", "services": {"conversationServiceUrl": "https://conv-a.wbx2.com/conversation/api/v1"},
            "userPreferences": {"preferredWebExSite": "dev.webex.com"}});
        assert_eq!(device_site(&dev).as_deref(), Some("dev.webex.com"));
        assert_eq!(device_site(&json!({"settings": [{"preferredWebExSite": "set.webex.com"}]})).as_deref(), Some("set.webex.com"));
        assert_eq!(device_site(&json!({"url": "https://wdm-a.wbx2.com/wdm/api/v1/devices/d1", "features": {"user": []}})), None);
        assert_eq!(device_site(&json!({"userPreferences": {"preferredWebExSite": ""}})), None);
    }

    /// `GET {hecate}/meetingPreferences` and the public API's `/meetingPreferences/sites` (made-up values).
    #[test]
    fn the_site_comes_from_the_meeting_preferences_services() {
        let hecate = json!({"sites": [{"siteUrl": "a.webex.com", "default": false, "siteType": "MC"}, {"siteUrl": "b.webex.com", "default": true, "siteType": "MC"}],
            "personalMeetingRoom": {"sipAddress": "x@a.webex.com"}});
        assert_eq!(default_site(&hecate).as_deref(), Some("b.webex.com"));
        let public = json!({"sites": [{"siteUrl": "pub.webex.com", "default": true}]});
        assert_eq!(default_site(&public).as_deref(), Some("pub.webex.com"));
        assert_eq!(default_site(&json!({"message": "missing required scopes"})), None);
    }

    /// The u2c catalog's site-less `wbxappapi` host, what the official client uses when the user has no preferred site.
    #[test]
    fn the_site_comes_from_the_catalog() {
        let svc: std::collections::HashMap<String, String> = [("hecate", "https://hecate-a.wbx2.com/hecate/api/v1"),
            ("webex-appapi-service", "https://appapi.webex.com/wbxappapi/v1"), ("webex-site-service", "https://appapi.webex.com/wbxsiteservice/siteservice/v1")]
            .into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(catalog_site(&svc).as_deref(), Some("appapi.webex.com"));
        assert_eq!(space_instant_url(&catalog_site(&svc).unwrap()), "https://appapi.webex.com/wbxappapi/v2/meetings/spaceInstant");
        let other: std::collections::HashMap<String, String> = [("meetingsapi".to_string(), "https://m.webex.com/x".to_string())].into();
        assert_eq!(catalog_site(&other).as_deref(), Some("m.webex.com"));
        let evil: std::collections::HashMap<String, String> = [("webex-appapi-service".to_string(), "https://evil.example.com/wbxappapi/v1".to_string())].into();
        assert_eq!(catalog_site(&evil), None);
        assert_eq!(catalog_site(&Default::default()), None);
    }

    /// A lookup that gave nothing says why, with the service's whole error code and message.
    #[test]
    fn a_failed_lookup_keeps_its_error_code() {
        let e = r#"GET https://webexapis.com/v1/meetingPreferences/sites → 403 {"errorCode":403,"message":"missing required scopes"}"#.to_string();
        let l = lookup_failure("public API meetingPreferences/sites", &Err(e));
        assert!(l.starts_with("public API meetingPreferences/sites: GET https://webexapis.com/v1/meetingPreferences/sites"), "{l}");
        assert!(l.contains(r#"403 {"errorCode":403,"message":"missing required scopes"}"#), "{l}");
        assert_eq!(lookup_failure("conversation users", &Ok(json!({}))), "conversation users: answered without a site");
        assert_eq!(SITE_SOURCES.last(), Some(&"catalog webex-appapi-service"), "the site-less host only when the user has no site");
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
