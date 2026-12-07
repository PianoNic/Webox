//! What becomes of a job's error. Background work (Mercury events, call state reads, refreshes the app starts by itself)
//! only goes to the debug log; what the user started shows a short message, never a URL, response body or
//! tracking id.
use super::{Job, Req};

/// Whether the user started this job (a click / Enter), so a failure is worth a message.
pub(super) fn user_started(job: &Job) -> bool {
    match job {
        Job::Ui(r) => !matches!(r, Req::Spaces | Req::Messages(_) | Req::Meetings | Req::Ack(..) | Req::FullImage(_) | Req::MessagesBefore(_)
            | Req::DirectorySearch(_) | Req::SearchMessages(_) | Req::Flags | Req::CallHistory | Req::Calendar | Req::Token { .. } | Req::Typing(_) | Req::PersonInfo { .. }),
        _ => false,
    }
}

/// The trace name of a job and its op (`ui.action`: the user started it; `cloud.request`: the app asked by itself;
/// `cloud.event`: a live event). Never the job's data: event names carry only the server's own type words.
pub(super) fn job_name(job: &Job) -> (String, &'static str) {
    // A server-sent type word ("post", "locus.difference"), kept only when it looks like one.
    let word = |v: &serde_json::Value| -> String {
        let s = v.as_str().unwrap_or("");
        if !s.is_empty() && s.len() <= 48 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) { s.to_string() } else { "?".into() }
    };
    let name: String = match job {
        Job::Activity(a) => format!("activity {}", word(&a["verb"])),
        Job::Presence(d) => format!("presence {}", word(&d["eventType"])),
        Job::Locus(d) if d["tick"] == true => "locus keepalive".into(),
        Job::Locus(d) => format!("locus {}", word(&d["eventType"])),
        Job::Directory(_) => "directory search results".into(),
        Job::Search(_) => "message search results".into(),
        Job::Catchup(_) => "catch up after reconnect".into(),
        Job::Typing(_) => "typing event".into(),
        Job::TypingTtl(..) => "typing registration".into(),
        Job::Ui(r) => match r {
            Req::Spaces => "load spaces", Req::Messages(_) => "load messages", Req::Send(..) => "send message", Req::Meetings => "load meetings",
            Req::Delete(..) => "delete message", Req::Ack(..) => "mark read", Req::React(..) => "add reaction", Req::Unreact(..) => "remove reaction",
            Req::ReactorNames(..) => "load reactors", Req::FullImage(_) => "load full image", Req::MessagesBefore(_) => "load older messages",
            Req::Favorite(..) => "favorite space", Req::Hide(_) => "hide space", Req::Leave(_) => "leave space", Req::Rename(..) => "rename space",
            Req::AddPerson(..) => "add person", Req::Call(_) => "call", Req::Direct { .. } => "start direct chat", Req::Group { .. } => "create group space",
            Req::DirectorySearch(_) => "directory search", Req::SearchMessages(_) => "message search", Req::SendGif { .. } => "send gif", Req::Post { .. } => "post message",
            Req::SetPresence { .. } => "set presence", Req::SetDisplayName(_) => "change display name", Req::SetFeature { .. } => "set feature toggle", Req::SendFiles(_) => "send files",
            Req::DownloadFile { .. } => "download file", Req::Flag { .. } => "flag message", Req::Flags => "load flags", Req::MarkUnread { .. } => "mark unread",
            Req::PostQuote { .. } => "post quote", Req::CallHistory => "load call history", Req::DeleteCalls(_) => "delete call history",
            Req::Calendar => "load calendar", Req::Schedule(_) => "schedule meeting", Req::PersonalRoom => "load personal room", Req::PersonInfo { .. } => "load person details",
            Req::SpaceOp(_) => "space operation", Req::Token { .. } => "renew token", Req::Typing(_) => "send typing",
        }.into(),
    };
    let op = match job { Job::Ui(_) if user_started(job) => "ui.action", Job::Ui(_) | Job::Catchup(_) => "cloud.request", _ => "cloud.event" };
    (name, op)
}

/// The message for the UI (`None`: log only), and the log line (no tokens; addresses removed).
pub(super) fn report(user: bool, e: &str) -> (Option<String>, String) {
    let log = format!("{} failed: {}", if user { "request" } else { "background request" }, log_safe(e));
    (user.then(|| friendly(e)), log)
}

/// An error without anything that looks like an address (`failure_log`).
fn log_safe(e: &str) -> String { failure_log(e) }

/// The one form every request failure takes in a log line, breadcrumb or call/file/people trace: addresses lose their query
/// and fragment (tokens and ids travel there), e-mail addresses become `<addr>`, token-like words `<token>`. The service's
/// answer is already short (`session::error_body`: errorCode, then the message cut to 300 characters), so only the whole
/// line is capped, far behind the code.
pub(crate) fn failure_log(e: &str) -> String {
    e.split_whitespace().map(|w| {
        if let Some(at) = w.find("://") {
            let path = &w[..w[at..].find(['?', '#']).map_or(w.len(), |i| at + i)];
            path.split('/').map(|s| if s.contains('@') { "<addr>" } else { s }).collect::<Vec<_>>().join("/")
        }
        else if w.contains('@') { "<addr>".to_string() }
        else if w.len() >= 32 && w.chars().any(|c| c.is_ascii_digit()) && w.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '=' | '+' | '/')) { "<token>".to_string() }
        else { w.to_string() }
    }).collect::<Vec<_>>().join(" ").chars().take(700).collect()
}

/// A short text for an error. Our own messages stay; a raw HTTP / transport error ("GET https://… → 429 {…}")
/// becomes a sentence, after whatever prefix the message had ("Call failed: …").
pub(super) fn friendly(e: &str) -> String {
    let raw_at = ["GET ", "POST ", "PUT ", "DELETE ", "PATCH ", "https://", "http://"].iter().filter_map(|p| e.find(p)).min();
    let Some(at) = raw_at else { return e.chars().take(160).collect() };
    let prefix = e[..at].trim().trim_end_matches(':').trim();
    let code = e[at..].split(" → ").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|c| c.parse::<u16>().ok());
    let text = match code {
        Some(429 | 503) => crate::trq!("Webex is busy right now. Please try again in a moment.").into_owned(),
        Some(401 | 403) => crate::trq!("Don’t have permission").into_owned(),
        Some(404) => crate::trq!("Not found.").into_owned(),
        Some(c) => crate::trq!("Webex answered with error {{0}}.", c),
        None => crate::trq!("No connection to Webex.").into_owned(),
    };
    if prefix.is_empty() { text } else { format!("{prefix}: {text}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THROTTLED: &str = "GET https://locus-a.example.com/locus/api/v1/loci/123 → 429 {\"message\":\"Too Many Requests\",\"trackingId\":\"CLIENT_abc\"}";

    #[test]
    fn a_background_429_is_logged_not_shown() {
        let jobs = [Job::Locus(serde_json::json!({"tick": true})), Job::Activity(serde_json::Value::Null), Job::Ui(Req::Spaces), Job::Ui(Req::CallHistory)];
        for j in &jobs {
            assert!(!user_started(j));
            let (ui, log) = report(user_started(j), THROTTLED);
            assert!(ui.is_none());
            assert!(log.starts_with("background request failed: GET") && !log.contains("Bearer"));
        }
    }

    #[test]
    fn jobs_get_readable_trace_names_without_data() {
        use serde_json::json;
        assert_eq!(job_name(&Job::Ui(Req::Send("space".into(), "secret text".into()))), ("send message".into(), "ui.action"));
        assert_eq!(job_name(&Job::Ui(Req::Spaces)), ("load spaces".into(), "cloud.request"));
        assert_eq!(job_name(&Job::Activity(json!({"verb": "post", "object": {"displayName": "secret"}}))), ("activity post".into(), "cloud.event"));
        assert_eq!(job_name(&Job::Locus(json!({"eventType": "locus.difference"}))).0, "locus locus.difference");
        assert_eq!(job_name(&Job::Locus(json!({"tick": true}))).0, "locus keepalive");
        assert_eq!(job_name(&Job::Presence(json!({"eventType": "a b.com"}))).0, "presence ?", "odd values are not passed on");
    }

    /// A failure line keeps the whole service answer (code and message, even behind a long address) and loses queries,
    /// e-mail addresses and tokens.
    #[test]
    fn a_failure_line_keeps_the_code_and_message() {
        let msg = "This user is not allowed to join this meeting because the host locked it ".repeat(4);
        let e = format!("PUT https://locus-k.wbx2.com/locus/api/v1/loci/{}/participant?alternateRedirect=true&token=abc#x \u{2192} 403 {}",
            "9f3c2d1e-0000-4000-8000-123456789abc", crate::cloud::session::error_body(&format!(r#"{{"errorCode":2409118,"message":"{msg}","trackingId":"CLIENT_1"}}"#)));
        let l = failure_log(&format!("{e} for a@b.example key eyJhbGciOiJkaXIiLCJlbmMiOiJBMjU2R0NNIn0123456"));
        assert!(l.contains(r#"403 {"errorCode":2409118,"message":"This user is not allowed"#), "{l}");
        assert!(l.contains(msg.trim_end()) || l.contains(&msg[..250]), "the message is whole up to its cap: {l}");
        assert!(!l.contains("alternateRedirect") && !l.contains("token=") && !l.contains("a@b") && !l.contains("eyJhb") && !l.contains("trackingId"), "{l}");
        assert!(l.contains("<addr>") && l.contains("<token>"));
    }

    #[test]
    fn a_user_action_shows_a_short_text() {
        assert!(user_started(&Job::Ui(Req::Send("s".into(), "t".into()))));
        let ui = report(true, THROTTLED).0.unwrap();
        assert_eq!(ui, crate::trq!("Webex is busy right now. Please try again in a moment."));
        let ui = friendly("Call failed: POST https://locus-a.example.com/locus/api/v1/loci/call → 400 {\"trackingId\":\"x\"}");
        assert_eq!(ui, format!("Call failed: {}", crate::trq!("Webex answered with error {{0}}.", 400)));
        assert_eq!(friendly("https://conv-a.example.com/x: Connection Failed: tls"), crate::trq!("No connection to Webex."));
        assert_eq!(friendly("A call is already in progress."), "A call is already in progress.");
        assert!(!ui.contains("http") && !ui.contains("tracking"));
        assert!(log_safe("GET https://x/people/a@example.com → 404").contains("<addr>"));
    }
}
