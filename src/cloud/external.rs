//! External chats (a plugin's `chats.*` spaces, extras/plugins/chats.rs) never reach the Webex service. Their space, message
//! and person ids all start with [`PREFIX`]; [`Client::req`](super::Client::req), the one way requests enter the cloud thread,
//! drops a request that names such an id.
use super::{locus, spaces_ext::SpaceOp, PostKind, Req};

/// How every id of an external chat starts. Webex ids are UUIDs, so no real id does.
pub const PREFIX: &str = "external:";
/// Whether `id` (a space, message or person) belongs to an external chat.
pub fn is_external(id: &str) -> bool { id.starts_with(PREFIX) }

/// Whether `r` names an external chat anywhere. The matches have no `_` arm and no `..`: a new request or field does not
/// compile until it is listed here.
pub(super) fn blocked(r: &Req) -> bool {
    let any = |ids: &[&str]| ids.iter().any(|i| is_external(i));
    let list = |ids: &[String]| ids.iter().any(|i| is_external(i));
    let mentions = |l: &[crate::richtext::MentionRef]| l.iter().any(|m| is_external(&m.id));
    match r {
        Req::Spaces | Req::Meetings | Req::Flags | Req::CallHistory | Req::Calendar | Req::PersonalRoom => false,
        Req::PersonInfo { id, email } => any(&[id, email]),
        Req::Messages(a) | Req::FullImage(a) | Req::MessagesBefore(a) | Req::Hide(a) | Req::Leave(a) | Req::Typing(a) | Req::DirectorySearch(a) => any(&[a]),
        Req::Send(a, _) | Req::Favorite(a, _) | Req::Rename(a, _) => any(&[a]),
        Req::Delete(a, b) | Req::Ack(a, b) | Req::ReactorNames(a, b) | Req::AddPerson(a, b) | Req::React(a, b, _) | Req::Unreact(a, b) => any(&[a, b]),
        Req::Call(c) => match c {
            locus::CallReq::Dial(a, _) | locus::CallReq::JoinSpace(a, _) => any(&[a]),
            locus::CallReq::Control(c) => match c {
                locus::controls::Ctl::Mute(a, _) | locus::controls::Ctl::Hand(a, _) | locus::controls::Ctl::Remove(a) | locus::controls::Ctl::Invite(a) => any(&[a]),
                locus::controls::Ctl::EndAll => false,
            },
            locus::CallReq::Answer(_) | locus::CallReq::HangUp | locus::CallReq::Mute(_) | locus::CallReq::Volume(_) | locus::CallReq::Devices(_) | locus::CallReq::SmartMic(_)
            | locus::CallReq::Audit | locus::CallReq::Cleanup | locus::CallReq::Dtmf(_) | locus::CallReq::Share(_) | locus::CallReq::Video(_) => false,
        },
        Req::SearchMessages(super::SearchQuery { rid: _, text: _, spaces, from, files: _, before: _ }) => list(spaces) || list(from),
        Req::Direct { who, text: _, invite: _ } => any(&[who]),
        Req::Group { title: _, who, text: _ } => list(who),
        Req::SendGif { space, url: _, title: _, width: _, height: _ } => any(&[space]),
        Req::Post { space, text: _, markdown: _, mentions: m, kind } => any(&[space]) || mentions(m) || match kind {
            PostKind::New => false,
            PostKind::Reply(a) | PostKind::Edit(a) => any(&[a]),
        },
        Req::SetPresence { status: _, ttl: _ } | Req::SetDisplayName(_) | Req::SetFeature { key: _, val: _ } | Req::Token { access: _, kms: _ } | Req::DeleteCalls(_) => false,
        Req::SendFiles(f) => any(&[&f.space]) || f.parent.as_deref().is_some_and(is_external) || mentions(&f.mentions),
        Req::DownloadFile { key, path: _, then: _ } => any(&[key]),
        Req::Flag { space, msg, on: _, flag_url: _ } | Req::MarkUnread { space, msg } => any(&[space, msg]),
        Req::PostQuote { space, text: _, markdown: _, mentions: m, quoted_html: _, quoted_text: _, quoted_files: _, author: _, author_email, parent } =>
            any(&[space, author_email]) || mentions(m) || parent.as_deref().is_some_and(is_external),
        Req::Schedule(s) => list(&s.invitees),
        Req::SpaceOp(op) => match op {
            SpaceOp::MarkRead(a) | SpaceOp::MarkUnread(a) | SpaceOp::Notify(a, _, _) | SpaceOp::People(a) | SpaceOp::Archive(a)
            | SpaceOp::TeamLeave(a) | SpaceOp::TeamArchive(a) | SpaceOp::TeamSpaces(a) => any(&[a]),
            SpaceOp::RemovePerson(a, b) | SpaceOp::Moderator(a, b, _) => any(&[a, b]),
            SpaceOp::TeamCreate { name: _, summary: _, people } => list(people),
            SpaceOp::TeamAddSpace { team, space } | SpaceOp::TeamRemoveSpace { team, space } | SpaceOp::TeamJoin { team, space } => any(&[team, space]),
            SpaceOp::TeamAddMember { team, person } => any(&[team, person]),
            SpaceOp::TeamCreateSpace { team, title: _, people } => any(&[team]) || list(people),
            SpaceOp::CreateWith { title: _, people } => list(people),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::{meetcall::ScheduleReq, spaces_ext, Client, Job, SendFiles};
    use crate::richtext::MentionRef;
    use std::sync::mpsc::channel;

    /// Every request that can name a space, a message or a person, with `x` in each of those places in turn.
    fn requests(x: &str) -> Vec<Req> {
        let s = || x.to_string();
        let o = || "other".to_string();
        let ment = || vec![MentionRef { id: s(), ..Default::default() }];
        let post = |space: String, mentions, kind| Req::Post { space, text: "other".into(), markdown: false, mentions, kind };
        let files = |space: String, mentions, parent| Req::SendFiles(SendFiles { space, upload: "u".into(), files: vec![], text: "other".into(), markdown: false, mentions, parent });
        let quote = |space: String, mentions, author_email: String, parent| Req::PostQuote { space, text: "other".into(), markdown: false, mentions, quoted_html: "q".into(),
            quoted_text: "q".into(), quoted_files: vec![], author: "a".into(), author_email, parent };
        use locus::{controls::Ctl, CallReq};
        use SpaceOp::*;
        let mut v = vec![
            Req::Messages(s()), Req::Send(s(), o()), Req::Delete(s(), o()), Req::Delete(o(), s()), Req::Ack(s(), o()), Req::Ack(o(), s()),
            Req::React(s(), o(), o()), Req::React(o(), s(), o()), Req::Unreact(s(), o()), Req::Unreact(o(), s()), Req::ReactorNames(s(), o()), Req::ReactorNames(o(), s()),
            Req::FullImage(s()), Req::MessagesBefore(s()), Req::Favorite(s(), true), Req::Hide(s()), Req::Leave(s()), Req::Rename(s(), o()),
            Req::AddPerson(s(), o()), Req::AddPerson(o(), s()), Req::Typing(s()), Req::DirectorySearch(s()),
            Req::SearchMessages(crate::cloud::SearchQuery { spaces: vec![o(), s()], ..Default::default() }),
            Req::SearchMessages(crate::cloud::SearchQuery { from: vec![o(), s()], ..Default::default() }),
            Req::Direct { who: s(), text: o(), invite: false }, Req::Group { title: None, who: vec![o(), s()], text: o() },
            Req::SendGif { space: s(), url: o(), title: o(), width: 1, height: 1 },
            post(s(), vec![], PostKind::New), post(s(), vec![], PostKind::Reply(o())), post(s(), vec![], PostKind::Edit(o())),
            post(o(), vec![], PostKind::Reply(s())), post(o(), vec![], PostKind::Edit(s())), post(o(), ment(), PostKind::New),
            files(s(), vec![], None), files(o(), vec![], Some(s())), files(o(), ment(), None),
            Req::DownloadFile { key: s(), path: Default::default(), then: crate::app::files::Then::Open },
            Req::Flag { space: s(), msg: o(), on: true, flag_url: o() }, Req::Flag { space: o(), msg: s(), on: true, flag_url: o() },
            Req::MarkUnread { space: s(), msg: o() }, Req::MarkUnread { space: o(), msg: s() },
            quote(s(), vec![], o(), None), quote(o(), ment(), o(), None), quote(o(), vec![], s(), None), quote(o(), vec![], o(), Some(s())),
            Req::Schedule(ScheduleReq { title: o(), start_ms: 0, end_ms: 0, agenda: o(), invitees: vec![s()], timezone: o() }),
            Req::Call(CallReq::Dial(s(), Default::default())), Req::Call(CallReq::JoinSpace(s(), Default::default())),
        ];
        v.extend([Ctl::Mute(s(), true), Ctl::Hand(s(), true), Ctl::Remove(s()), Ctl::Invite(s())].map(|c| Req::Call(CallReq::Control(c))));
        v.extend([MarkRead(s()), MarkUnread(s()), Notify(s(), spaces_ext::Notify::All, false), RemovePerson(s(), o()), RemovePerson(o(), s()), Moderator(s(), o(), true),
            Moderator(o(), s(), true), People(s()), Archive(s()), TeamCreate { name: o(), summary: o(), people: vec![s()] },
            TeamAddSpace { team: s(), space: o() }, TeamAddSpace { team: o(), space: s() }, TeamRemoveSpace { team: s(), space: o() }, TeamRemoveSpace { team: o(), space: s() },
            TeamAddMember { team: s(), person: o() }, TeamAddMember { team: o(), person: s() }, TeamLeave(s()), TeamArchive(s()), TeamSpaces(s()),
            TeamJoin { team: s(), space: o() }, TeamJoin { team: o(), space: s() }, TeamCreateSpace { team: s(), title: o(), people: vec![] },
            TeamCreateSpace { team: o(), title: o(), people: vec![s()] }, CreateWith { title: o(), people: vec![s()] }].map(Req::SpaceOp));
        v
    }

    /// How many of `reqs` reached the cloud thread's queue.
    fn sent(reqs: Vec<Req>) -> usize {
        let ((tx, jobs), (_out, rx)) = (channel::<Job>(), channel());
        let c = Client { tx, rx };
        for r in reqs { c.req(r); }
        drop(c);
        jobs.iter().count()
    }

    #[test]
    fn no_request_about_an_external_chat_enters_the_cloud_thread() {
        let n = requests("x").len();
        for i in 0..n { assert_eq!(sent(vec![requests("external:p:chat1").swap_remove(i)]), 0, "request {i} got through"); }
        // The same requests about Webex spaces do, and so do words that only look like such an id (a message's text).
        assert_eq!(sent(requests("3f2b1c00-1111-2222-3333-444455556666")), n);
        assert_eq!(sent(vec![Req::Send("s1".into(), "external:p:chat1".into()), Req::Spaces]), 2);
    }

    /// `Client::req` stays the only way a request of the window enters the queue: nothing else sends a `Job::Ui` (the cloud
    /// thread itself does, for the calendar, the call history and the reload after an upload).
    #[test]
    fn requests_enter_only_through_the_guard() {
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
            }
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        walk(&src, &mut files);
        let needle = concat!("send(Job", "::Ui(");
        let mut found: Vec<String> = vec![];
        for f in &files {
            let name = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
            for _ in 0..std::fs::read_to_string(f).unwrap().matches(needle).count() { found.push(name.clone()); }
        }
        found.sort();
        assert_eq!(found, ["cloud/files/mod.rs", "cloud/mercury.rs", "cloud/mercury.rs", "cloud/mod.rs"]);
    }
}
