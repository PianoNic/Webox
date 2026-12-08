//! Whether a call or a space meeting can be started from a space: one decision (`can_call`) for every entry point (the
//! chat header in all layouts, a theme's `chat.can_call`, `call.start_in` / `call.join`, the person popouts). Where it says
//! no, the buttons are hidden, not disabled, as in the official client.
//!
//! The rules, first match wins:
//!   1. the account lacks the call-initiation entitlement (`squared-call-initiation` is `false` among the device's
//!      entitlement toggles; absent = not known, allowed);
//!   2. Webex already refused a call or meeting here this session (`refuse`, a 403 on join / create / dial; not the 403s
//!      that only say the retired Spark space meeting was asked for, `space_meeting::retired`);
//!   3. the space is closed (`Space::closed`: a read-only 1:1, or the other person has left);
//!   4. I am the only participant: a group space with nobody else (the "Webex space for <name>" self space, where the
//!      locus join and `POST /loci/call` both answer 403) or a 1:1 whose partner is gone;
//!   5. an announcement space where I am not a moderator (`Space::announcement`) and no meeting runs: members there may
//!      only read and join meetings, so "Join" stays while one runs.
//!
//! Locked (moderated) and external spaces still allow meetings: Webex gives no sign that they don't.
use crate::cloud::{Person, Space};
use std::collections::HashSet;
use std::sync::Mutex;

/// The device's entitlement toggle that allows starting calls and meetings.
pub const CALL_ENTITLEMENT: &str = "squared-call-initiation";

/// Why calling is not offered in a space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoCall { NotEntitled, Refused, Closed, Alone, Announcement }

impl NoCall {
    /// The reason in the log (no names, no ids).
    pub fn reason(self) -> &'static str {
        match self {
            NoCall::NotEntitled => "no call-initiation entitlement",
            NoCall::Refused => "Webex refused a call here this session",
            NoCall::Closed => "closed space",
            NoCall::Alone => "nobody else in the space",
            NoCall::Announcement => "announcement space, not a moderator",
        }
    }
}

/// The account's calling entitlement: `Some(false)` only when Webex says so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entitlements { pub call: Option<bool> }

impl Entitlements {
    /// From the device registration's toggles.
    pub fn current() -> Self { Entitlements { call: crate::cloud::features::feature(CALL_ENTITLEMENT).and_then(|v| v.as_bool()) } }
}

/// Spaces (by id) and addresses (lower case) Webex refused a call for this session.
static REFUSED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Remembers that Webex refused calling for `key` (a space id or a dialled address) until Webox quits.
pub fn refuse(key: &str) {
    if let Ok(mut r) = REFUSED.lock() { r.get_or_insert_with(HashSet::new).insert(key.trim().to_lowercase()); }
}
fn refused(key: &str) -> bool {
    !key.trim().is_empty() && REFUSED.lock().ok().is_some_and(|r| r.as_ref().is_some_and(|r| r.contains(&key.trim().to_lowercase())))
}

/// Whether `p` is me (by id, else by address).
fn is_me(p: &Person, me: &Person) -> bool {
    (!p.id.is_empty() && p.id == me.id) || (!p.email.is_empty() && p.email.eq_ignore_ascii_case(&me.email))
}

/// Whether a call (1:1) or a meeting (group space) can be started, or a running one joined, from `space`.
pub fn can_call(space: &Space, me: &Person, ent: Entitlements) -> Result<(), NoCall> {
    if ent.call == Some(false) { return Err(NoCall::NotEntitled); }
    let peer = space.direct.then(|| space.participants.iter().find(|p| !is_me(p, me))).flatten();
    if refused(&space.id) || peer.is_some_and(|p| refused(&p.email)) { return Err(NoCall::Refused); }
    if space.closed { return Err(NoCall::Closed); }
    // An empty list is not known yet (not loaded), not "alone".
    if !space.participants.is_empty() && space.participants.iter().all(|p| is_me(p, me)) { return Err(NoCall::Alone); }
    if !space.direct && space.announcement && !space.meeting { return Err(NoCall::Announcement); }
    Ok(())
}

/// Whether a 1:1 call to `p` can be started from a person's card: never to myself, never without the entitlement or after
/// Webex refused calls to them this session.
pub fn can_call_person(p: &Person, me: &Person, ent: Entitlements) -> bool {
    ent.call != Some(false) && !is_me(p, me) && !refused(&p.email)
}

/// `can_call`, with the reason logged once per space and reason.
pub fn can_call_logged(space: &Space, me: &Person, ent: Entitlements) -> bool {
    static SAID: Mutex<Option<HashSet<(u64, NoCall)>>> = Mutex::new(None);
    match can_call(space, me, ent) {
        Ok(()) => true,
        Err(why) => {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            space.id.hash(&mut h);
            let id = h.finish();
            if SAID.lock().ok().is_some_and(|mut s| s.get_or_insert_with(HashSet::new).insert((id, why))) {
                crate::cloud::dbg_conn(&format!("call: no calling in space #{:04x}: {}", id as u16, why.reason()));
            }
            false
        }
    }
}

/// A join / create / dial error that means Webex does not allow calling there (HTTP 403). The 403s that only say the
/// retired Spark space meeting was asked for (`space_meeting::retired`) are no refusal: the space meeting is still allowed.
pub(super) fn is_refusal(err: &str) -> bool { crate::cloud::http_status(err) == Some(403) && !super::space_meeting::retired(err) }

#[cfg(test)]
mod tests {
    use super::*;

    fn me() -> Person { Person { id: "me".into(), email: "me@example.com".into(), ..Default::default() } }
    fn other(n: &str) -> Person { Person { id: n.into(), email: format!("{n}@example.com"), ..Default::default() } }
    fn space(id: &str, direct: bool, people: Vec<Person>) -> Space { Space { id: id.into(), direct, participants: people, ..Default::default() } }
    const OK: Entitlements = Entitlements { call: Some(true) };

    #[test]
    fn one_to_one_and_group_spaces_allow_calling() {
        assert_eq!(can_call(&space("d", true, vec![me(), other("a")]), &me(), OK), Ok(()));
        assert_eq!(can_call(&space("g", false, vec![me(), other("a"), other("b")]), &me(), OK), Ok(()));
        // the entitlement not known: allowed
        assert_eq!(can_call(&space("g", false, vec![me(), other("a")]), &me(), Entitlements::default()), Ok(()));
        // participants not loaded yet: allowed
        assert_eq!(can_call(&space("g", false, vec![]), &me(), OK), Ok(()));
    }

    #[test]
    fn the_self_space_has_no_calling() {
        // "Webex space for <me>": a group space with only me in it (matched by id or address)
        assert_eq!(can_call(&space("self", false, vec![me()]), &me(), OK), Err(NoCall::Alone));
        let by_mail = Person { id: String::new(), email: "ME@example.com".into(), ..Default::default() };
        assert_eq!(can_call(&space("self", false, vec![by_mail]), &me(), OK), Err(NoCall::Alone));
        // a 1:1 whose partner is gone
        assert_eq!(can_call(&space("d", true, vec![me()]), &me(), OK), Err(NoCall::Alone));
    }

    #[test]
    fn announcement_spaces_allow_only_joining_a_running_meeting() {
        let mut s = Space { announcement: true, ..space("a", false, vec![me(), other("a")]) };
        assert_eq!(can_call(&s, &me(), OK), Err(NoCall::Announcement));
        s.meeting = true;
        assert_eq!(can_call(&s, &me(), OK), Ok(()), "members may join a running meeting");
    }

    #[test]
    fn locked_closed_and_external_spaces() {
        // closed (read-only 1:1 / the partner left)
        let closed = Space { closed: true, ..space("c", true, vec![me(), other("a")]) };
        assert_eq!(can_call(&closed, &me(), OK), Err(NoCall::Closed));
        // a locked (moderated) space and an external person's space: Webex lets members meet there
        assert_eq!(can_call(&space("l", false, vec![me(), other("ext")]), &me(), OK), Ok(()));
    }

    #[test]
    fn no_meeting_entitlement_hides_calling_everywhere() {
        let no = Entitlements { call: Some(false) };
        assert_eq!(can_call(&space("d", true, vec![me(), other("a")]), &me(), no), Err(NoCall::NotEntitled));
        assert_eq!(can_call(&space("g", false, vec![me(), other("a")]), &me(), no), Err(NoCall::NotEntitled));
        assert!(!can_call_person(&other("a"), &me(), no));
    }

    #[test]
    fn a_refusal_is_remembered_for_the_session() {
        let g = space("refused-space-test", false, vec![me(), other("a")]);
        assert_eq!(can_call(&g, &me(), OK), Ok(()));
        refuse("refused-space-test");
        assert_eq!(can_call(&g, &me(), OK), Err(NoCall::Refused));
        // a refused 1:1 address hides the call in the chat with that person and on their card
        let d = space("d-refused", true, vec![me(), other("refused-peer")]);
        refuse("Refused-Peer@example.com");
        assert_eq!(can_call(&d, &me(), OK), Err(NoCall::Refused));
        assert!(!can_call_person(&other("refused-peer"), &me(), OK));
        assert!(!can_call_person(&me(), &me(), OK), "never myself");
        assert!(can_call_person(&other("b"), &me(), OK));
    }

    #[test]
    fn only_a_403_counts_as_a_refusal() {
        assert!(is_refusal("POST https://locus-a.wbx2.com/locus/api/v1/loci/call → 403 {\"message\":\"No permission\"}"));
        assert!(!is_refusal("POST https://locus-a.wbx2.com/x → 500 oops"));
        assert!(!is_refusal("timed out"));
        // the retired Spark space meeting: the wrong way to meet, not "no meetings here"
        assert!(!is_refusal(r#"POST https://locus-a.wbx2.com/locus/api/v1/loci/l/participant → 403 {"errorCode":2403134,"message":"This meeting isn't available because its meeting type is no longer supported"}"#));
        assert!(!is_refusal(r#"POST https://locus-a.wbx2.com/locus/api/v1/loci/call → 403 {"errorCode":2409118,"message":"This user is not eligible to be dial using the space url"}"#));
    }
}
