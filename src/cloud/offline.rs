//! The user's writes that failed because the network was gone: they wait in the job loop (cloud/net.rs `Pending`) and go out
//! again in their order once the network or the socket is back; only after `net::GIVE_UP` do they fail as before.
//! A write only waits when it provably never reached the service, so sending it again can't duplicate it.
use super::*;

/// A write waiting for the network and the error it last failed with (reported if it never goes out).
pub(super) struct Parked { pub req: Req, pub err: String }

/// Marks an error of what follows a write that went out (`after_write`): it is logged, and the write is never repeated for it.
pub(super) const AFTER_WRITE: &str = "after write: ";

/// A copy of a write that may wait for the network; None for everything else (reads repeat on their own, space creation is
/// not repeated).
pub(super) fn copy(r: &Req) -> Option<Req> {
    Some(match r {
        Req::Send(a, b) => Req::Send(a.clone(), b.clone()),
        Req::Post { space, text, markdown, mentions, kind } => Req::Post { space: space.clone(), text: text.clone(), markdown: *markdown, mentions: mentions.clone(), kind: kind.clone() },
        Req::SendGif { space, url, title, width, height } => Req::SendGif { space: space.clone(), url: url.clone(), title: title.clone(), width: *width, height: *height },
        Req::React(a, b, c) => Req::React(a.clone(), b.clone(), c.clone()),
        Req::Unreact(a, b) => Req::Unreact(a.clone(), b.clone()),
        Req::Delete(a, b) => Req::Delete(a.clone(), b.clone()),
        Req::PostQuote { space, text, markdown, mentions, quoted_html, quoted_text, quoted_files, author, author_email, parent } => Req::PostQuote {
            space: space.clone(), text: text.clone(), markdown: *markdown, mentions: mentions.clone(), quoted_html: quoted_html.clone(), quoted_text: quoted_text.clone(),
            quoted_files: quoted_files.clone(), author: author.clone(), author_email: author_email.clone(), parent: parent.clone() },
        Req::SendFiles(f) => Req::SendFiles(f.clone()),
        _ => return None,
    })
}

/// Whether a write that failed with `err` waits for the network: the request never reached the service (`Fail::unsent`), or
/// nothing answered at all while the socket is down (the key service answers over the socket). An upload's preparation
/// (space urls, key) creates nothing, so any transient failure of it waits.
pub(super) fn waits(r: &Req, err: &str, socket_up: bool) -> bool {
    if err.starts_with(AFTER_WRITE) { return false }
    match net::class_of(err) {
        Some(f) if matches!(r, Req::SendFiles(_)) => f.transient(),
        Some(f) => f.unsent(),
        None => !socket_up,
    }
}

/// The upload strip of a waiting upload says so; one that gives up shows "Failed" with Retry, as before.
pub(super) fn show(r: &Req, waiting: Option<&str>) {
    let Req::SendFiles(f) = r else { return };
    let p = match waiting { None => crate::app::files::Phase::Waiting, Some(e) => crate::app::files::Phase::Failed(super::report::friendly(e)) };
    crate::app::files::upload_phase(&f.upload, p);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post() -> Req { Req::Post { space: "s".into(), text: "hi".into(), markdown: false, mentions: vec![], kind: PostKind::New } }

    #[test]
    fn only_writes_that_never_arrived_wait() {
        let offline = "POST https://conv-a.wbx2.com/x → net:offline Dns Failed";
        let dropped = "POST https://conv-a.wbx2.com/x → net:dropped Network Error";
        assert!(waits(&post(), offline, true));
        assert!(!waits(&post(), dropped, true), "it may have arrived: never sent twice");
        assert!(!waits(&post(), "POST https://conv-a.wbx2.com/x → 400 {}", false), "a refusal is reported");
        assert!(!waits(&post(), &format!("{AFTER_WRITE}{offline}"), true), "the write went out");
        assert!(waits(&post(), "KMS: no answer", false), "no answer while the socket is down");
        assert!(!waits(&post(), "Message too long", true));
        let files = Req::SendFiles(SendFiles { space: "s".into(), upload: "u".into(), files: vec![], text: String::new(), markdown: false, mentions: vec![], parent: None });
        assert!(waits(&files, dropped, true), "an upload's preparation creates nothing: it waits");
        assert!(!waits(&files, "PUT https://conv-a.wbx2.com/x → 403 {}", true));
        assert!(copy(&post()).is_some() && copy(&files).is_some());
        assert!(copy(&Req::Spaces).is_none() && copy(&Req::Group { title: None, who: vec![], text: String::new() }).is_none());
    }
}
