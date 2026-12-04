use super::*;

/// Offline sample data so the app is usable (and checkable) without an account: spaces, order, presence and teams
/// of a typical workspace.
pub fn sample() -> (Person, Vec<Space>, Vec<Team>, Vec<Person>, Vec<Meeting>) {
    let me = Person { id: "me".into(), name: "Alex Muster".into(), email: "you@example.com".into(), status: "active".into() };
    let sp = |id: &str, t: &str, d: bool, team: &str, last: &str, unread: bool, fav: bool| Space {
        id: id.into(), title: t.into(), direct: d, team: team.into(), last: last.into(), unread, favorite: fav, ..Default::default() };
    let mut s1 = sp("s1", "Alex's Webex space", false, "", "17:05", false, true);
    s1.participants = vec![me.clone()];
    s1.last_seen = format!("{}T09:35:00.000Z", crate::system::today()); // sample: "New messages" line before the 09:40 message
    let spaces = vec![
        s1,
        sp("s2", "Jonas Weber", true, "", "16:20", false, true),
        sp("s3", "Timo Steiner", true, "", "15:58", false, true),
        Space { public: true, ..sp("s4", "Onboarding Kickoff", false, "", "Mo", false, true) },
        sp("s5", "Nina Huber", true, "", "15:10", false, false),
        Space { meeting: true, ..sp("s6", "Development", false, "", "Mo", false, false) }, // sample: a space meeting in progress ("Join")
        sp("s7", "General", false, "t3", "Mo", false, false),
        sp("s8", "Status Update", false, "", "Mo", false, false),
        sp("s9", "Mara Lind", true, "", "Mo", false, false),
        sp("s10", "Lina Roth", true, "", "Mo", false, false),
        sp("s11", "Project Alpha", false, "", "Mo", false, false),
        sp("s12", "Marketing", false, "", "Mo", false, false),
        // s13: an empty direct chat (the welcome item); s14: a closed direct chat whose other person is gone (no participant,
        // only its own name; the read-only notice).
        sp("s13", "Eva Sommer", true, "", "Mo", false, false),
        Space { closed: true, ..sp("s14", "Paul Graber", true, "", "Mo", false, false) },
        Space { announcement: true, ..sp("s15", "Announcements", false, "", "Mo", false, false) }, // announcement space, not a moderator
    ];
    let teams = vec![Team { id: "t3".into(), name: "Product Team".into(), color: Some((0x2E, 0x8B, 0xE6)) }];
    let pp = |n: &str, e: &str, s: &str| Person { id: e.into(), name: n.into(), email: e.into(), status: s.into() };
    let people = vec![
        pp("Jonas Weber", "jonas@example.com", "inactive"), pp("Timo Steiner", "timo@example.com", "inactive"),
        pp("Nina Huber", "nina@example.com", "inactive"), pp("Mara Lind", "mara@example.com", "active"), pp("Lina Roth", "lina@example.com", "active"),
        pp("Eva Sommer", "eva@example.com", "active"),
    ];
    let meetings = vec![
        Meeting { title: "Weekly Sync".into(), start: "11:00".into(), link: "https://example.com/meet/weekly".into() },
        Meeting { title: "Design Review".into(), start: "14:30".into(), link: "https://example.com/meet/design".into() },
    ];
    (me, spaces, teams, people, meetings)
}

pub fn sample_messages(room: &str) -> Vec<Message> {
    let m = |id: &str, a: &str, e: &str, t: &str, time: &str| Message { id: format!("{room}-{id}"), author: a.into(), email: e.into(),
        text: t.into(), time: time.into(), mine: e == "you@example.com", date: crate::system::today(), ..Default::default() };
    let me = ("Alex Muster", "you@example.com");
    let notice = |id: &str, text: &str, time: &str| Message { id: format!("{room}-{id}"), notice: text.into(), time: time.into(), date: crate::system::today(), ..Default::default() };
    // A system row as data too (chat-app layouts word it themselves): kind, English sentence, fillers.
    let named = |name: &str, email: &str| SysArg::Person(SysPerson { name: name.into(), id: email.into(), email: email.into(), me: email == "you@example.com" });
    let sys = |id: &str, text: &str, time: &str, kind: SysKind, template: &'static str, args: Vec<SysArg>| {
        Message { sys: Some(Box::new(SysEvent { kind, template, args })), ..notice(id, text, time) }
    };
    let img = |key: &str, name: &str, w: u32, h: u32| Attachment { name: name.into(), mime: "image/png".into(), size: 0, key: key.into(), width: w, height: h, giphy: None };
    match room {
        // Everything the message list can show: yesterday/today separators, own and other messages, grouping, a reaction row,
        // a link and a mention, a file chip, an inline image with a caption, an edited message, one collapsed thread
        // (3 replies) and one open thread (2 replies).
        "s1" => {
            let mut first = m("1", me.0, me.1, "Here are the architecture notes for the Crane portal.", "16:48");
            first.date = crate::system::days_ago(1);
            first.reactions = vec![Reaction { name: "thumbsup".into(), count: 1, mine: None, users: vec![Reactor { id: "mara@example.com".into(), ..Default::default() }] }];
            let mut second = m("2", me.0, me.1, "Looks good, I'll take another look tomorrow.", "16:49");
            second.date = crate::system::days_ago(1);
            let mut link = m("4", "Mara Lind", "mara@example.com", "The docs are at https://docs.example.com/crane-portal/overview (and the status at www.example.com/status). @Alex Muster could you quickly check whether the description is right and whether we should adjust the wording for the release notes again?", "09:02");
            // Reactors (made-up people): six on the 👏 so its popover scrolls past five rows.
            let who = |l: &[(&str, &str)]| l.iter().map(|(id, t)| Reactor { id: id.to_string(), published: format!("{}T{t}:00.000Z", crate::system::today()), ..Default::default() }).collect::<Vec<_>>();
            link.reactions = vec![
                Reaction { name: "thumbsup".into(), count: 2, mine: Some("local".into()), users: who(&[("lina@example.com", "09:03"), ("me", "09:05")]) },
                Reaction { name: "heart".into(), count: 1, mine: None, users: who(&[("jonas@example.com", "09:04")]) },
                Reaction { name: "clap".into(), count: 6, mine: None, users: who(&[("mara@example.com", "09:03"), ("jonas@example.com", "09:04"), ("lina@example.com", "09:06"),
                    ("nina@example.com", "09:07"), ("timo@example.com", "09:12"), ("eva@example.com", "09:20")]) }];
            // Rich text (object.content): the link keeps %20, <br> is a hard break, a mention, formatting, a list and a quote.
            let url = "https://dev.azure.com/contoso/Contoso%20Apps/_git/Portal/pullrequest/4711";
            let mut rich = m("9", "Jonas Weber", "jonas@example.com", &format!("{url}\nPlease take a look by Friday."), "09:08");
            rich.html = format!("<a href=\"{url}\">{url}</a><br/>Please take a look by Friday.<br/><b>bold</b> <i>italic</i> <code>code</code> <spark-mention data-object-type=\"person\" data-object-id=\"x\">@Alex</spark-mention><ul><li>one</li><li>two</li></ul><blockquote>quoted</blockquote>");
            let mut head = m("12", "Jonas Weber", "jonas@example.com", "😀", "09:09");
            head.html = "<h1>\u{1F600}</h1>".into();
            let mut head2 = m("13", "Jonas Weber", "jonas@example.com", "Title 😀", "09:09");
            head2.html = "<h2>Title \u{1F600}</h2><h3>smaller</h3>normal \u{1F600}".into();
            let mut old = m("11", "Jonas Weber", "jonas@example.com", "Older message", "16:48");
            old.date = "2026-11-13".into();
            let mut cat = m("14", "Lina Roth", "lina@example.com", "", "09:11");
            cat.images = vec![Attachment { name: "Happy Cat".into(), mime: "image/gif".into(), size: 0, key: "sample-gif".into(), width: 480, height: 270,
                giphy: Some(Giphy { id: "xT9IgzoKnwFNmISR8I".into(), url: "https://media3.giphy.com/media/xT9IgzoKnwFNmISR8I/giphy.gif".into(), title: "Happy Cat".into() }) }];
            let mut card = m("8", "Jonas Weber", "jonas@example.com", "https://gitlab.com/example-group/filedrop", "09:10");
            card.previews = vec![LinkPreview { url: "https://gitlab.com/example-group/filedrop".into(), title: "example-group / filedrop · GitLab".into(), site: "GitLab".into(),
                description: "Send files between your paired devices over the local network. Desktop app and CLI for Linux and Windows.".into(), image_key: "sample-img-3".into() }];
            // Three files side by side (the gallery view's Flow): a long name (middle elision), a key file without extension and a
            // template (the "other" folder glyph), sizes in Byte / KB / MB wording.
            let mut file = m("5", "Lina Roth", "lina@example.com", "📎 Quarterly-report-Q3-final-version-2.pdf\n📎 deploy-key\n📎 Travel_expenses_template_2026.xltx", "09:15");
            file.files = vec![Attachment { name: "Quarterly-report-Q3-final-version-2.pdf".into(), mime: "application/pdf".into(), size: 1_200_000, ..Default::default() },
                Attachment { name: "deploy-key".into(), size: 399, ..Default::default() },
                Attachment { name: "Travel_expenses_template_2026.xltx".into(), size: 129_400, ..Default::default() }];
            file.date = crate::system::today();
            let mut shot = m("6", "Lina Roth", "lina@example.com", "Here's the screenshot for it", "09:16");
            shot.images = vec![img("sample-img-1", "screenshot.png", 800, 500)];
            // a shared video without thumbnail: the inline video card; the clip itself is made on this machine (media::video::synth)
            let mut clip = m("15", "Mara Lind", "mara@example.com", "📎 Demo-Clip.mp4", "09:18");
            clip.files = vec![Attachment { name: "Demo-Clip.mp4".into(), mime: "video/mp4".into(), size: 1_450_000, key: crate::media::video::synth::SAMPLE_KEY.into(), ..Default::default() }];
            let mut edited = m("7", me.0, me.1, "ok thanks, will do", "09:20");
            edited.edited = true;
            let mut r1 = m("10", "Mara Lind", "mara@example.com", "Who takes the review?", "09:30");
            r1.parent = String::new();
            let reply = |id: &str, a: &str, e: &str, t: &str, time: &str, parent: &str| { let mut x = m(id, a, e, t, time); x.parent = format!("{room}-{parent}"); x };
            vec![old, first, second, m("3", "Mara Lind", "mara@example.com", "Welcome to the space.", "09:00"), link, rich, head, head2, cat, card, file, shot, clip, edited, r1,
                reply("11", "Lina Roth", "lina@example.com", "I can do it tomorrow morning.", "09:31", "10"),
                reply("12", "Alex Muster", me.1, "Great, thank you!", "09:33", "10"),
                reply("13", "Mara Lind", "mara@example.com", "Perfect, then Lina reviews it.", "09:35", "10"),
                sys("19", "Mara Lind left the space.", "09:38", SysKind::Leave, "{{0}} left the space.", vec![named("Mara Lind", "mara@example.com")]), m("20", "Lina Roth", "lina@example.com", "Standup at 10?", "09:40"),
                reply("21", "Alex Muster", me.1, "Works for me.", "09:41", "20"),
                reply("22", "Mara Lind", "mara@example.com", "Same here.", "09:42", "20"),
                m("30", "Mara Lind", "mara@example.com", "Build passed", "09:44"),
                // Replies with a quote (object.content: <blockquote> with the author line); each one gets its own header.
                { let mut x = m("31", me.0, me.1, "That's something", "09:45");
                    x.html = "<blockquote><span>Mara Lind</span><br/>Build passed</blockquote>That's something".into(); x },
                { let mut x = m("32", me.0, me.1, "Please not at 10:30, that's the daily", "09:46");
                    x.html = "<blockquote><span>Mara Lind</span><br/>Build passed</blockquote>Please not at 10:30, that's the daily".into(); x }]
        }
        // Screenshot with caption, short own messages, a screenshot, "Seen by".
        "s2" => {
            let mut weekly = m("1", "Jonas Weber", "jonas@example.com", "Hmm", "15:22");
            weekly.images = vec![img("sample-img-2", "limit.png", 800, 190)];
            let mut shot = m("6", me.0, me.1, "", "16:09");
            shot.images = vec![img("sample-img-1", "screenshot.png", 800, 510)];
            vec![m("0", "Jonas Weber", "jonas@example.com", "perfect", "15:12"), weekly,
                m("2", me.0, me.1, "oh", "15:23"), m("3", me.0, me.1, "hahaha", "15:23"),
                m("4", me.0, me.1, "Coffee? Otherwise I'll go ahead", "15:52"), sys("9", "Jonas Weber was unavailable.", "15:55", SysKind::Call, "{{0}} started a call that lasted {{1}}.", vec![named(me.0, me.1), SysArg::Duration(0)]), shot,
                m("7", me.0, me.1, "lol", "16:09"), m("8", me.0, me.1, "not quite done yet", "16:09"),
                // Quotes of shared files as the official client sends them ("Shared a file: <name>"): my picture (a thumbnail of
                // the loaded original) and a file that isn't loaded here (the summary in the UI's words).
                { let mut x = m("10", "Jonas Weber", "jonas@example.com", "What window is that?", "16:12");
                    x.html = format!("<blockquote class='messageQuote'>{}<br/>Shared a file: screenshot.png</blockquote><p>What window is that?</p>", me.0); x },
                { let mut x = m("11", "Jonas Weber", "jonas@example.com", "And this one?", "16:13");
                    x.html = "<blockquote class='messageQuote'>Jonas Weber<br/>Shared a file: Minutes.pdf<br/>The minutes from yesterday</blockquote><p>And this one?</p>".into(); x }]
        }
        // A portrait screenshot taller than the message area, then several of my own messages in a row.
        "s3" => {
            let mut tall = m("1", "Timo Steiner", "timo@example.com", "Have a look:", "15:50");
            tall.images = vec![img("sample-img-tall", "tall.png", 600, 1200)];
            vec![m("0", "Timo Steiner", "timo@example.com", "Have you seen the new layout yet?", "15:49"), tall,
                m("2", me.0, me.1, "yes, looks good", "15:55"), m("3", me.0, me.1, "only the spacing at the top is still too big", "15:55"),
                m("4", me.0, me.1, "xD", "15:56"), m("5", me.0, me.1, "I'll post it in the space", "15:58"),
                m("6", me.0, me.1, "and then we'll see", "15:58"),
                { let mut dup = m("8", "Timo Steiner", "timo@example.com", "😀\n😀", "16:02");
                    dup.reactions = vec![Reaction { name: "smiley".into(), count: 1, mine: None, ..Default::default() }, Reaction { name: "smiley".into(), count: 2, mine: None, ..Default::default() }];
                    dup },
                m("7", "Timo Steiner", "timo@example.com", "Haha true 🫠 and also 👍🏽 ❤️ 🇨🇭 🥹 1️⃣ 👨‍💻 🙌 😀", "16:01")]
        }
        "s13" | "s14" => vec![], // empty chats (welcome item / closed chat)
        // System rows of every kind (WebCord's scenes `night_chat_system*`): the start of the space days ago, a call of mine
        // yesterday, then today a run of an add, a missed call, a rename and a removal, a join between two messages of the same
        // person (the system row breaks their group) after reactions, and a deleted message after a thread.
        "s8" => {
            let day = |mut x: Message, d: String| { x.date = d; x };
            let (lina, mara, jonas, timo) = (("Lina Roth", "lina@example.com"), ("Mara Lind", "mara@example.com"), ("Jonas Weber", "jonas@example.com"), ("Timo Steiner", "timo@example.com"));
            vec![
                day(sys("1", "This starts the \"Status Update\" space, created by Lina Roth.", "22:17", SysKind::Other, "This starts the \"{{0}}\" space, created by {{1}}.",
                    vec![SysArg::Text("Status Update".into()), named(lina.0, lina.1)]), crate::system::days_ago(4)),
                day(sys("2", "You had a meeting (16 min)", "19:54", SysKind::Call, "{{0}} started a call that lasted {{1}}.", vec![named(me.0, me.1), SysArg::Duration(16 * 60 + 5)]), crate::system::days_ago(1)),
                sys("3", "Lina Roth added Jonas Weber to this space.", "08:40", SysKind::Join, "{{0}} added {{1}} to this space.", vec![named(lina.0, lina.1), named(jonas.0, jonas.1)]),
                sys("4", "You missed a call.", "08:42", SysKind::MissedCall, "You missed a call from {{0}} that lasted {{1}}.", vec![named(jonas.0, jonas.1), SysArg::Duration(3)]),
                sys("5", "Mara Lind renamed this space to \"Status Update\".", "08:45", SysKind::Rename, "{{0}} renamed this space to \"{{1}}\".", vec![named(mara.0, mara.1), SysArg::Text("Status Update".into())]),
                sys("6", "Lina Roth removed Timo Steiner from this space.", "08:48", SysKind::Leave, "{{0}} removed {{1}} from this space.", vec![named(lina.0, lina.1), named(timo.0, timo.1)]),
                // A system row after a message with reactions, and one after a thread.
                { let mut x = m("7", lina.0, lina.1, "Morning!", "08:50");
                    x.reactions = vec![Reaction { name: "celebrate".into(), count: 2, mine: None, ..Default::default() }]; x },
                sys("8", "Eva Sommer joined this space.", "08:51", SysKind::Join, "{{0}} joined this space.", vec![named("Eva Sommer", "eva@example.com")]),
                m("9", lina.0, lina.1, "Standup in five", "08:52"),
                m("11", jonas.0, jonas.1, "Who is presenting today?", "08:53"),
                { let mut x = m("12", mara.0, mara.1, "I am", "08:54"); x.parent = format!("{room}-11"); x },
                sys("13", "Lina Roth deleted their own message.", "08:55", SysKind::Deleted, "{{0}} deleted their own message.", vec![named(lina.0, lina.1)]),
                m("10", mara.0, mara.1, "Welcome to the space.", "09:00"),
            ]
        }
        _ => vec![m("1", "Mara Lind", "mara@example.com", "Welcome to the space.", "09:00")],
    }
}
