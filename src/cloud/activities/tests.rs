use serde_json::json;
#[test]
fn friendly_messages() {
    assert_eq!(super::friendly_failure(&json!({"verb": "add", "object": {"objectType": "reaction2"}})), "Couldn't send the reaction");
    assert_eq!(super::friendly_failure(&json!({"verb": "post", "object": {"objectType": "comment"}})), "Couldn't send the message");
}

/// The posted `object` for `# 😀`, plain text, and mentions; `ENC(..)` stands for the JWE.
#[test]
fn posted_comment_objects() {
    use crate::richtext::{render, MentionRef};
    let mut enc = |t: &str| -> Result<String, String> { Ok(format!("ENC({t})")) };
    // Formatted: displayName = text content, content = HTML, no mentions key.
    let o = super::comment_object(&render("# 😀", true, &[]), "# 😀", &mut enc).unwrap();
    assert_eq!(o, json!({"objectType": "comment", "displayName": "ENC(😀)", "content": "ENC(<h1>😀</h1>)"}));
    // Plain text: displayName only (real plain messages have no `content`).
    let o = super::comment_object(&render("hello\nworld", true, &[]), "hello\nworld", &mut enc).unwrap();
    assert_eq!(o, json!({"objectType": "comment", "displayName": "ENC(hello\nworld)"}));
    // Markdown off: the syntax is literal.
    let o = super::comment_object(&render("# x", false, &[]), "# x", &mut enc).unwrap();
    assert_eq!(o, json!({"objectType": "comment", "displayName": "ENC(# x)"}));
    // Mentions: content + mentions.items[{id uuid, objectType person}], @all as a group.
    let ms = [MentionRef { id: "uuid-1".into(), name: "Mara Lind".into(), all: false }, MentionRef { id: String::new(), name: "all".into(), all: true }];
    let o = super::comment_object(&render("@Mara Lind @all hi", false, &ms), "@Mara Lind @all hi", &mut enc).unwrap();
    assert_eq!(o["displayName"], "ENC(Mara Lind all hi)");
    let c = o["content"].as_str().unwrap();
    assert!(c.contains("data-object-id=\"uuid-1\"") && c.contains(">Mara Lind</spark-mention>"), "{c}");
    assert_eq!(o["mentions"]["items"], json!([{"id": "uuid-1", "objectType": "person"}]));
    assert_eq!(o["groupMentions"], json!({"items": [{"groupType": "all", "objectType": "groupMention"}]}));
    assert!(o["mentions"].get("groups").is_none());
    // @all alone: groupMentions only, no empty `mentions`.
    let o = super::comment_object(&render("@all hi", false, &ms[1..]), "@all hi", &mut enc).unwrap();
    assert!(o.get("mentions").is_none() && o["groupMentions"]["items"][0]["groupType"] == "all", "{o}");
    // A mention whose text was deleted is not announced.
    let o = super::comment_object(&render("no mention", false, &ms), "no mention", &mut enc).unwrap();
    assert!(o.get("mentions").is_none() && o.get("content").is_none());
}

/// A Giphy share in the shape real ones have; `SCR(..)` stands for the JWE of the scr JSON.
/// The Giphy share as the desktop client sends it (UploadContentManager in spark-windows-desktop-ui.dll 46.11.0.36194).
#[test]
fn gif_share_has_the_official_shape() {
    // One endpoint only (no /activities attempt, no personRefresh).
    assert_eq!(super::GIF_SHARE_PATH, "/content?transcode=true&async=false");
    use serde_json::Value;
    let mut enc = |t: &str| -> Result<String, String> { Ok(format!("ENC({t})")) };
    let mut scr = |v: &Value| -> Result<String, String> { Ok(format!("SCR{v}")) };
    let gif = "https://media3.giphy.com/media/abc/giphy.gif";
    let still = "https://media3.giphy.com/media/abc/giphy_s.gif";
    let b = super::gif_share_body("kms://k/keys/1", "Happy Cat", gif, still, 480, 270, 123456, &mut enc, &mut scr).unwrap();
    assert_eq!(b["verb"], "share");
    assert_eq!(b["encryptionKeyUrl"], "kms://k/keys/1");
    let o = &b["object"];
    assert_eq!((o["objectType"].as_str(), o["contentCategory"].as_str()), (Some("content"), Some("images")));
    let f = &o["files"]["items"][0];
    let mut keys: Vec<&str> = f.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["displayName", "fileSize", "image", "mimeType", "objectType", "scr", "url"], "no id, no per-file key url");
    assert_eq!((f["objectType"].as_str(), f["mimeType"].as_str(), f["url"].as_str()), (Some("file"), Some("image/gif"), Some("https://giphy.com")));
    assert_eq!((f["displayName"].as_str(), f["fileSize"].as_u64()), (Some("ENC(Happy Cat.gif)"), Some(123456)));
    assert_eq!((f["image"]["width"].as_u64(), f["image"]["height"].as_u64(), f["image"]["url"].as_str()), (Some(480), Some(270), Some("https://giphy.com")));
    // Each scr is the JWE of {"loc": address} only (EncryptionUtils::encodeLoc): the GIF for the file, the still for the image.
    let plain = |s: &Value| -> Value { serde_json::from_str(s.as_str().unwrap().strip_prefix("SCR").unwrap()).unwrap() };
    assert_eq!(plain(&f["scr"]), serde_json::json!({"loc": gif}));
    assert_eq!(plain(&f["image"]["scr"]), serde_json::json!({"loc": still}));
    // The name always ends in ".gif", once.
    let b = super::gif_share_body("k", "Cat.GIF", gif, still, 1, 1, 0, &mut enc, &mut scr).unwrap();
    assert_eq!(b["object"]["files"]["items"][0]["displayName"], "ENC(Cat.GIF)");
    // No title: a file name.
    let b = super::gif_share_body("k", "  ", "https://media.giphy.com/x.gif", "https://media.giphy.com/x.gif", 1, 1, 0, &mut enc, &mut scr).unwrap();
    assert_eq!(b["object"]["files"]["items"][0]["displayName"], "ENC(giphy.gif)");
}

/// The still is Giphy's `original_still` next to the GIF on the same host; the GIF itself when there is no id.
#[test]
fn giphy_stills() {
    assert_eq!(super::giphy_still("https://media3.giphy.com/media/abc/giphy.gif?cid=1&rid=giphy.gif"), "https://media3.giphy.com/media/abc/giphy_s.gif");
    assert_eq!(super::giphy_still("https://media.giphy.com/media/v1.Y2lk/xyz/200.gif"), "https://media.giphy.com/media/v1.Y2lk/xyz/giphy_s.gif");
    assert_eq!(super::giphy_still("https://i.giphy.com/x.gif"), "https://i.giphy.com/x.gif");
}

/// Paging boundaries: the older page repeats the boundary activity (dedupe), arrives out of order, and the reaction summary
/// for a message that only exists in the older page lives in the newer page.
#[test]
fn older_pages_merge_and_refold() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: String::new(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    let post = |id: &str, t: &str| json!({"id": id, "verb": "post", "object": {"displayName": id, "objectType": "comment"}, "actor": {"id": "x"}, "published": format!("2026-01-01T{t}.000Z")});
    let summary = json!({"id": "s1", "verb": "add", "published": "2026-01-01T10:04:00.000Z", "parent": {"id": "m1", "type": "reactionSummary"},
        "object": {"objectType": "reaction2Summary", "reactions": [{"displayName": "thumbsup", "count": 1, "users": [{"id": "u1"}]}]}, "actor": {"id": "x"}});
    // Newest page first: m3 and the summary of m1 (m1 itself isn't loaded yet).
    assert_eq!(s.merge_acts("sp", vec![summary.clone(), post("m3", "10:03:00")]), 2);
    let ids = |s: &mut super::Session| -> Vec<String> { let a = s.hist.acts["sp"].clone(); s.fold(&a, "").iter().map(|m| m.id.clone()).collect() };
    assert_eq!(ids(&mut s), ["m3"]);
    // The older page, newest first as the service sends it, repeating the boundary activity m3.
    assert_eq!(s.merge_acts("sp", vec![post("m3", "10:03:00"), post("m2", "10:02:00"), post("m1", "10:01:00")]), 2);
    let a = s.hist.acts["sp"].clone();
    let msgs = s.fold(&a, "");
    assert_eq!(msgs.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m1", "m2", "m3"]); // chronological, no duplicate
    assert_eq!(msgs[0].reactions.len(), 1); // the summary from the newer page attached to the older message
    assert_eq!((msgs[0].reactions[0].name.as_str(), msgs[0].reactions[0].count), ("thumbsup", 1));
    assert_eq!(msgs.iter().position(|m| m.id == "m3"), Some(2)); // = prepended count when m3 was the first message before
    // An empty page adds nothing (the caller then reports reached_start).
    assert_eq!(s.merge_acts("sp", vec![]), 0);
    assert_eq!(s.merge_acts("sp", vec![post("m1", "10:01:00")]), 0);
}

/// GIF files are fetched as the file itself (animated) with the still as fallback; other pictures keep using the thumbnail.
#[test]
fn gifs_use_the_file_not_the_still() {
    let gif = json!({"mimeType": "image/gif", "url": "https://giphy.com", "scr": "FILE", "image": {"url": "https://files/thumb", "scr": "STILL"}});
    assert_eq!(super::image_source(&gif, "x.gif"), ("https://giphy.com".into(), "FILE".into(), Some("STILL".into())));
    // Detected by name or by the thumbnail's own mime type as well.
    let by_name = json!({"mimeType": "application/octet-stream", "url": "u", "scr": "F", "image": {"url": "t", "scr": "S"}});
    assert_eq!(super::image_source(&by_name, "Party.GIF").2, Some("S".into()));
    let png = json!({"mimeType": "image/png", "url": "https://files/f", "scr": "FILE", "image": {"url": "https://files/thumb", "scr": "STILL"}});
    assert_eq!(super::image_source(&png, "a.png"), ("https://files/thumb".into(), "STILL".into(), None));
    let bare = json!({"mimeType": "image/png", "url": "https://files/f", "scr": "FILE"});
    assert_eq!(super::image_source(&bare, "a.png"), ("https://files/f".into(), "FILE".into(), None));
    let gif_no_still = json!({"mimeType": "image/gif", "url": "u", "scr": "FILE"});
    assert_eq!(super::image_source(&gif_no_still, "a.gif").2, None);
}

#[test]
fn team_colours() {
    assert_eq!(super::super::parse_team_color("#FE8216"), Some((0xFE, 0x82, 0x16)));
    assert_eq!(super::super::parse_team_color("#FF2E8BE6"), Some((0x2E, 0x8B, 0xE6)));
    assert_eq!(super::super::parse_team_color("orange"), None);
}

/// Giphy shares all carry url "https://giphy.com": different messages (or scr) must still get different keys.
#[test]
fn attachment_keys_are_unique() {
    let k = |a: &str, i: usize, u: &str, s: &str| super::attachment_key(a, i, u, s);
    assert_ne!(k("m1", 0, "https://giphy.com", "scrA"), k("m2", 0, "https://giphy.com", "scrA")); // other message
    assert_ne!(k("m1", 0, "https://giphy.com", "scrA"), k("m1", 0, "https://giphy.com", "scrB")); // other scr
    assert_ne!(k("m1", 0, "https://giphy.com", "scrA"), k("m1", 1, "https://giphy.com", "scrA")); // other file in the message
    assert_eq!(k("m1", 0, "u", "s"), k("m1", 0, "u", "s")); // stable
}

/// Anonymized shapes of the non-message activities in a real listing.
#[test]
fn notices() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: "me@example.com".into(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me-uuid".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    let call = |id: &str, t: &str, secs: u64, init_me: bool| json!({"id": id, "verb": "update", "published": format!("2026-01-01T{t}.000Z"),
        "object": {"objectType": "locusSessionSummary", "duration": secs, "participants": {"items": [
            {"email": "me@example.com", "id": "me-uuid", "isInitiator": init_me, "state": "LEFT"},
            {"email": "a@example.com", "id": "a-uuid", "isInitiator": !init_me, "state": "LEFT", "person": {"displayName": "Anna Beispiel"}}]}},
        "target": {"tags": ["ONE_ON_ONE"]}});
    let acts = [
        call("c1", "16:11:00", 0, true), call("c2", "16:20:00", 0, false), call("c3", "16:30:00", 125, true),
        json!({"id": "l", "verb": "leave", "published": "2026-01-01T17:00:00.000Z", "actor": {"id": "t", "entryUUID": "t"}, "object": {"objectType": "person", "id": "t", "displayName": "Tom Muster"}, "target": {"tags": []}}),
        json!({"id": "cr", "verb": "create", "published": "2026-01-01T09:00:00.000Z", "actor": {"displayName": "Zoe"}, "object": {"objectType": "conversation"}}),
        json!({"id": "ad1", "verb": "add", "published": "2026-01-01T09:00:01.000Z", "actor": {"displayName": "Zoe", "id": "z"}, "object": {"objectType": "person", "id": "x", "displayName": "X"}, "target": {"tags": []}}),
        json!({"id": "ad2", "verb": "add", "published": "2026-01-01T18:00:00.000Z", "actor": {"displayName": "Zoe", "id": "z"}, "object": {"objectType": "person", "id": "y", "displayName": "Yan"}, "target": {"tags": []}}),
        json!({"id": "ad3", "verb": "add", "published": "2026-01-01T18:00:00.000Z", "actor": {"displayName": "Zoe", "id": "z"}, "object": {"objectType": "person", "id": "y", "displayName": "Yan"}, "target": {"tags": ["ONE_ON_ONE"]}}),
    ];
    // The active language pack decides the words: the expectations go through the same QObject strings (in German e.g.
    // "Anna Example was unavailable.", "You missed a call.", "You had a call (2 min)").
    let mut d = super::super::Space { id: "dm".into(), direct: true, ..Default::default() };
    s.spaces.insert("dm".into(), d.clone());
    let calls: Vec<serde_json::Value> = acts[..3].iter().map(|a| { let mut a = a.clone(); a.as_object_mut().unwrap().remove("target"); a }).collect();
    let m = s.fold_in("dm", &calls, "");
    let t: Vec<(String, &str)> = m.iter().map(|x| (x.notice.clone(), x.time.as_str())).collect();
    assert_eq!(t, [(crate::trq!("{{0}} was unavailable.", "Anna Beispiel"), "16:11"), (crate::trq!("You missed a call.").into_owned(), "16:20"),
        (crate::trq!("You had a call ({{0}})", crate::trq!("{{0}} min", 2)), "16:30")]);
    // The same rows as data (chat-app system rows): who called, how long, and whether it was a call to me nobody took.
    use super::super::{SysArg, SysKind};
    let ev: Vec<_> = m.iter().map(|x| x.sys.as_deref().cloned().expect("call rows carry data")).collect();
    assert_eq!(ev.iter().map(|e| e.kind).collect::<Vec<_>>(), [SysKind::Call, SysKind::MissedCall, SysKind::Call]);
    assert_eq!(ev[1].template, "You missed a call from {{0}} that lasted {{1}}.");
    assert!(matches!(&ev[1].args[..], [SysArg::Person(p), SysArg::Duration(0)] if p.name == "Anna Beispiel" && !p.me));
    assert!(matches!(&ev[2].args[..], [SysArg::Person(p), SysArg::Duration(125)] if p.me), "my own call names me: {:?}", ev[2].args);
    // A group space: leave / create / add (the add within 5 s of the creation is not announced).
    d.direct = false; d.id = "g".into(); d.title = "Projekt".into();
    s.spaces.insert("g".into(), d);
    let m = s.fold_in("g", &acts[3..], "");
    let t: Vec<&str> = m.iter().map(|x| x.notice.as_str()).collect();
    assert_eq!(t, [crate::trq!("{{0}} left the space.", "Tom Muster"), crate::trq!("This starts the \"{{0}}\" space, created by {{1}}.", "Projekt", "Zoe"),
        crate::trq!("{{0}} added {{1}} to this space.", "Zoe", "Yan")]);
    let ev: Vec<_> = m.iter().map(|x| x.sys.as_deref().cloned().expect("info rows carry data")).collect();
    assert_eq!(ev.iter().map(|e| e.kind).collect::<Vec<_>>(), [SysKind::Leave, SysKind::Other, SysKind::Join]);
    assert!(matches!(&ev[0].args[..], [SysArg::Person(p)] if p.name == "Tom Muster" && p.id == "t"));
    assert!(matches!(&ev[1].args[..], [SysArg::Text(t), SysArg::Person(p)] if t == "Projekt" && p.name == "Zoe"));
    assert!(matches!(&ev[2].args[..], [SysArg::Person(a), SysArg::Person(b)] if a.name == "Zoe" && b.name == "Yan" && b.id == "y"));
    assert!(m.iter().all(|x| x.date == "2026-01-01"), "info rows carry their day, so the list puts a date separator above them");
}

/// Repeated `create` rows in a 1:1 ("Someone created the space."): the service invents a `create` with a new id, a
/// nameless actor and empty `object.tags` on every `maxDate` request for an old 1:1; only one may show.
#[test]
fn synthetic_creates_of_a_direct_chat() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: String::new(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    s.spaces.insert("dm".into(), super::super::Space { id: "dm".into(), direct: true, ..Default::default() });
    let made_up = |id: &str| json!({"id": id, "verb": "create", "objectType": "activity", "published": "2025-03-04T08:20:00.000Z",
        "actor": {"id": "u-1", "entryUUID": "u-1", "objectType": "person"}, "object": {"objectType": "conversation", "tags": []}});
    let post = json!({"id": "p1", "verb": "post", "published": "2026-08-24T12:32:00.000Z", "object": {"objectType": "comment", "displayName": "x"}, "actor": {"id": "me"}});
    assert_eq!(s.merge_acts("dm", vec![post]), 1);
    assert_eq!(s.merge_acts("dm", vec![made_up("c1")]), 1);
    for i in 2..10 { assert_eq!(s.merge_acts("dm", vec![made_up(&format!("c{i}"))]), 0, "a second create is never kept"); }
    let a = s.hist.acts["dm"].clone();
    let m = s.fold_in("dm", &a, "");
    assert_eq!(m.iter().filter(|x| !x.notice.is_empty()).count(), 0, "a 1:1 has no start sentence");
    assert_eq!(m.len(), 1);
    // A group space's start with a nameless creator: the sentence without a name, never a made-up "Jemand".
    s.spaces.insert("g".into(), super::super::Space { id: "g".into(), ..Default::default() });
    let m = s.fold_in("g", &[made_up("c1")], "");
    assert_eq!(m[0].notice, crate::trq!("This starts the space."));
    assert!(!m[0].notice.contains("Jemand"));
    // The creator is found among the space's participants by uuid.
    s.uuids.insert("ann@example.com".into(), "u-1".into());
    s.spaces.get_mut("g").unwrap().participants.push(super::super::Person { id: "ann@example.com".into(), name: "Ann Bell".into(), ..Default::default() });
    assert_eq!(s.fold_in("g", &[made_up("c1")], "")[0].notice, crate::trq!("This starts the space, created by {{0}}.", "Ann Bell"));
    // A create tagged ONE_ON_ONE is a 1:1 even without the space.
    let tagged = json!({"id": "c", "verb": "create", "published": "2025-03-04T08:20:00.000Z", "actor": {"displayName": "Ann"}, "object": {"objectType": "conversation", "tags": ["ONE_ON_ONE"]}});
    assert!(s.fold_in("", &[tagged], "").is_empty());
}

/// Read receipts: only when unseen, never for an info row, never twice.
#[test]
fn read_receipt_rules() {
    assert!(super::ack_due("2026-01-01T10:00:00.000Z", "2026-01-01T10:00:00.001Z"));
    assert!(!super::ack_due("2026-01-01T10:00:00.000Z", "2026-01-01T10:00:00.000Z"));
    assert!(!super::ack_due("", ""));
    assert!(super::ack_due("", "2026-01-01T10:00:00.000Z"));
    assert!(super::super::device_gone("PUT https://wdm-a.wbx2.com/wdm/api/v1/devices/x → 404 {\"message\":\"not found\"}"));
    assert!(!super::super::device_gone("PUT https://wdm-a.wbx2.com/wdm/api/v1/devices/x → 401 {}"));
    assert!(!super::super::device_gone("timed out"));
    // Nothing unseen: no request at all (the session has no network here, so a request would fail the call).
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: String::new(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    s.spaces.insert("sp".into(), super::super::Space { id: "sp".into(), last_seen: "2026-01-01T10:05:00.000Z".into(), ..Default::default() });
    let post = |id: &str, t: &str, who: &str| json!({"id": id, "verb": "post", "published": format!("2026-01-01T{t}.000Z"), "actor": {"id": who}, "object": {"objectType": "comment"}});
    s.merge_acts("sp", vec![post("a", "10:01:00", "x"), json!({"id": "n", "verb": "update", "published": "2026-01-01T10:09:00.000Z", "object": {"objectType": "locusSessionSummary"}})]);
    assert!(s.ack("sp", "n").is_ok(), "the info row is newer, but the newest readable message was seen already");
    // My own newer message: seen without a receipt, last_seen moves on.
    s.merge_acts("sp", vec![post("m", "10:10:00", "me")]);
    assert!(s.ack("sp", "m").is_ok());
    assert_eq!(s.spaces["sp"].last_seen, "2026-01-01T10:10:00.000Z");
}

/// Tombstones (same id as the deleted message; actor = who deleted, object.actor = who wrote it; the `delete` that made it
/// points at the tombstone) and the team sentences of a team's own space.
#[test]
fn deleted_messages_and_team_rows() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: String::new(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me-uuid".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    s.spaces.insert("g".into(), super::super::Space { id: "g".into(), title: "Sandbox Room".into(), ..Default::default() });
    let me = json!({"id": "me-uuid", "entryUUID": "me-uuid", "displayName": "Ich"});
    let ann = json!({"id": "a-uuid", "entryUUID": "a-uuid", "displayName": "Ann"});
    let tomb = |id: &str, by: &serde_json::Value, of: &serde_json::Value, parent: serde_json::Value| json!({"id": id, "verb": "tombstone", "published": "2025-12-15T14:08:00.000Z",
        "actor": by, "parent": parent, "object": {"id": id, "objectType": "activity", "verb": "post", "actor": of, "object": {"objectType": "comment"}}});
    let acts = vec![
        tomb("t1", &me, &me, serde_json::Value::Null),
        json!({"id": "d1", "verb": "delete", "published": "2025-12-15T14:08:01.000Z", "actor": me, "object": {"id": "t1", "objectType": "activity", "verb": "tombstone"}}),
        tomb("t2", &ann, &me, serde_json::Value::Null),
        tomb("t3", &ann, &ann, json!({"id": "root", "type": "reply"})),
        tomb("t4", &me, &me, json!({"id": "x", "type": "edit"})),
    ];
    let m = s.fold_in("g", &acts, "");
    let t: Vec<&str> = m.iter().map(|x| x.notice.as_str()).collect();
    assert_eq!(t, [crate::trq!("You deleted your message.").into_owned(), crate::trq!("{{0}} deleted {{1}}'s message.", "Ann", "Ich"), crate::trq!("{{0}} deleted their own reply", "Ann")]);
    assert_eq!((m[0].date.as_str(), m[0].time.as_str()), ("2025-12-15", "14:08"));
    // A team's own space (id == team id): the "team" sentences.
    s.spaces.insert("T".into(), super::super::Space { id: "T".into(), team: "T".into(), title: "Product Team".into(), ..Default::default() });
    let acts = vec![
        json!({"id": "c", "verb": "create", "published": "2025-01-01T08:00:00.000Z", "actor": ann, "object": {"objectType": "conversation", "tags": ["TEAM"]}}),
        json!({"id": "l", "verb": "leave", "published": "2025-02-01T08:00:00.000Z", "actor": ann, "object": {"objectType": "person", "id": "a-uuid", "entryUUID": "a-uuid", "displayName": "Ann"}}),
        json!({"id": "a", "verb": "add", "published": "2025-03-01T08:00:00.000Z", "actor": me, "object": {"objectType": "person", "id": "a-uuid", "displayName": "Ann"}}),
    ];
    let t: Vec<String> = s.fold_in("T", &acts, "").into_iter().map(|x| x.notice).collect();
    assert_eq!(t, [crate::trq!("This starts the \"{{0}}\" team, created by {{1}}.", "Product Team", "Ann"), crate::trq!("{{0}} left the team.", "Ann"), crate::trq!("You added {{0}} to this team.", "Ann")]);
    // A team's other spaces keep the "space" sentences.
    s.spaces.insert("S".into(), super::super::Space { id: "S".into(), team: "T".into(), ..Default::default() });
    assert_eq!(s.fold_in("S", &acts[1..2], "")[0].notice, crate::trq!("{{0}} left the space.", "Ann"));
    assert_eq!(super::super::http_status("GET https://x → 401 {\"message\":\"\"}"), Some(401));
    assert_eq!(super::super::http_status("timed out"), None);
}

/// Join/leave collapsing pair rules: same actor adding several → one row; people joining themselves → one row;
/// another row in between, another day or a single row → no collapse.
#[test]
fn join_leave_collapsing() {
    use std::collections::HashMap;
    let jl = |add: bool, own: bool, actor: &str, me: bool, who: &str| super::JoinLeave { add, own, actor: actor.into(), actor_name: "Ann".into(), actor_me: me,
        person: super::super::Person { id: who.into(), name: who.into(), ..Default::default() } };
    let row = |id: &str, date: &str| super::super::Message { id: id.into(), notice: format!("row {id}"), date: date.into(), ..Default::default() };
    let mut j: HashMap<String, super::JoinLeave> = HashMap::new();
    j.insert("a1".into(), jl(true, false, "ann", false, "X")); j.insert("a2".into(), jl(true, false, "ann", false, "Y")); j.insert("a3".into(), jl(true, false, "ann", false, "Z"));
    j.insert("b1".into(), jl(true, false, "bob", false, "Q"));
    j.insert("s1".into(), jl(false, true, "p", false, "P")); j.insert("s2".into(), jl(false, true, "r", false, "R"));
    j.insert("d1".into(), jl(true, true, "k", false, "K")); j.insert("d2".into(), jl(true, true, "l", false, "L"));
    let list = vec![row("a1", "2026-01-01"), row("a2", "2026-01-01"), row("a3", "2026-01-01"), row("b1", "2026-01-01"),
        row("s1", "2026-01-01"), row("s2", "2026-01-01"), row("m", "2026-01-01"), row("d1", "2026-01-01"), row("d2", "2026-01-02")];
    let mut list = list;
    let ann = super::super::SysArg::Person(super::super::SysPerson { name: "Ann".into(), id: "ann".into(), ..Default::default() });
    list[0].sys = Some(Box::new(super::super::SysEvent { kind: super::super::SysKind::Join, template: "{{0}} added {{1}} to this space.", args: vec![ann.clone(), ann.clone()] }));
    let out = super::collapse_join_leave(list, &j);
    let ids: Vec<&str> = out.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["a1", "b1", "s1", "m", "d1", "d2"]);
    assert_eq!(out[0].notice, crate::trq!("{{0}} added {{1}} people to this space.", "Ann", 3));
    assert_eq!(out[0].group.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["X", "Y", "Z"]);
    assert!(out[1].group.is_empty(), "another actor starts a new run; alone it stays a plain row");
    assert_eq!(out[2].notice, crate::trq!("{{0}} people left this space.", 2));
    // As data: the merged add keeps its actor, the merged leave only counts.
    let ev = |i: usize| out[i].sys.as_deref().cloned().expect("merged rows carry data");
    assert_eq!((ev(0).template, ev(0).args), ("{{0}} added {{1}} people to this space.", vec![ann, super::super::SysArg::Text("3".into())]));
    assert_eq!((ev(2).kind, ev(2).template, ev(2).args), (super::super::SysKind::Leave, "{{0}} people left this space.", vec![super::super::SysArg::Text("2".into())]));
    assert!(out[4].group.is_empty() && out[5].group.is_empty(), "different days never merge");
    // personRefresh is sent while the account doesn't set the key.
    assert!(super::activity_flags().starts_with("&personRefresh=true"));
}

#[test]
fn older_page_query_is_the_sdks() {
    assert_eq!(super::older_query("c", "1970-01-01T00:00:01.000Z"), format!("/conversations/c/activities?limit={}&maxDate=999&personRefresh=true&uuidEntryFormat=true&includeChildren=true", super::HISTORY_PAGE));
    assert_eq!(super::catchup_query(1794821536396), "/conversations/catchup?sinceDate=1794821536396");
    assert_eq!(super::newest_query("c", 1000), format!("/conversations/c/activities?limit={}&maxDate=604801000&personRefresh=true&uuidEntryFormat=true&includeChildren=true", super::super::ACTIVITY_PAGE));
    assert!(super::older_query("c", "garbage").contains("&maxDate=garbage&"));
    assert_eq!(super::call_duration(5), crate::trq!("{{0}} sec", 5));
    assert_eq!(super::call_duration(125), crate::trq!("{{0}} min", 2));
    assert_eq!(super::call_duration(3720), crate::trq!("{{0}} hr {{1}} min", 1, 2));
    assert_eq!(crate::i18n::args("{{0}} hr {{1}} min", &[&1, &2]), "1 hr 2 min");
}

/// Anonymized shape of a real listing: reactions only appear as cumulative reaction2Summary activities.
#[test]
fn reaction_summaries() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: String::new(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    
    let post = json!({"id": "m1", "verb": "post", "object": {"displayName": "hello", "objectType": "comment"}, "actor": {"id": "x"}, "published": "2026-01-01T10:00:00.000Z"});
    let summary = |t: &str, reactions: serde_json::Value| json!({"id": format!("s{t}"), "verb": "add", "published": format!("2026-01-01T{t}.000Z"),
        "parent": {"id": "m1", "type": "reactionSummary", "actorId": "x", "published": "2026-01-01T10:00:00.000Z"},
        "object": {"objectType": "reaction2Summary", "reactions": reactions}, "actor": {"id": "x"}});
    let acts = vec![
        post,
        summary("10:05:00", json!([{"displayName": "thumbsup", "count": 1, "hmac": "h", "containsLegacyReaction": true, "users": [{"id": "u1", "published": "p"}]}])),
        summary("10:09:00", json!([
            {"displayName": "thumbsup", "count": 2, "hmac": "h", "containsLegacyReaction": true, "users": [{"id": "u1", "published": "p"}, {"id": "me", "published": "p"}]},
            {"displayName": "👍", "count": 1, "hmac": "h", "containsLegacyReaction": false, "users": [{"id": "u2", "published": "p"}],
             "modifiers": [{"displayName": "🏽", "hmac": "h", "modifiedUsersIndex": [0]}]},
            {"displayName": "😀", "count": 1, "hmac": "h", "containsLegacyReaction": false, "users": [{"id": "u3", "published": "p"}],
             "modifiers": [{"displayName": "yellow", "hmac": "h", "modifiedUsersIndex": [0]}]}])),
    ];
    let m = s.fold(&acts, "");
    assert_eq!(m.len(), 1);
    let r = &m[0].reactions;
    assert_eq!(r.len(), 3); // the older snapshot is ignored
    assert_eq!((r[0].name.as_str(), r[0].count, r[0].mine.as_deref()), ("thumbsup", 2, Some("m1|thumbsup")));
    assert_eq!((r[1].name.as_str(), r[1].count, r[1].mine.as_deref()), ("👍🏽", 1, None));
    assert_eq!((r[2].name.as_str(), r[2].count), ("😀", 1)); // the \"yellow\" modifier is not part of the name
    let ids: Vec<&str> = r[0].users.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(ids, ["u1", "me"]); // the reactors, in the summary's order
    assert_eq!(r[0].users[0].published, "p");
}

#[test]
fn summary_users_are_parsed_in_order_once() {
    let e = json!({"displayName": "heart", "count": 3, "users": [{"id": "u2", "published": "2026-11-20T09:00:00.000Z"}, {"id": "u1"}, {"id": "u2"}, {"id": ""}]});
    let r = super::fold::reactors(&e);
    let got: Vec<(&str, &str)> = r.iter().map(|u| (u.id.as_str(), u.published.as_str())).collect();
    assert_eq!(got, [("u2", "2026-11-20T09:00:00.000Z"), ("u1", "")]);
    assert!(super::fold::reactors(&json!({"displayName": "heart"})).is_empty());
}
    #[test]
fn folding() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: String::new(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    let p = |id: &str, t: &str, parent: serde_json::Value| json!({"id": id, "verb": "post", "object": {"displayName": t}, "actor": {"id": "x"}, "parent": parent});
    let acts = vec![
        p("a", "hello", json!(null)), p("b", "typo", json!(null)), p("e", "fixed", json!({"id": "b", "type": "edit"})),
        p("c", "gone", json!(null)), json!({"id": "d", "verb": "delete", "object": {"id": "c"}}),
        p("r", "in thread", json!({"id": "a", "type": "reply"})),
        json!({"id": "x1", "verb": "add", "object": {"objectType": "reaction2", "displayName": "heart"}, "parent": {"id": "a"}, "actor": {"id": "me"}}),
        json!({"id": "x2", "verb": "add", "object": {"objectType": "reaction2", "displayName": "heart"}, "parent": {"id": "a"}, "actor": {"id": "y"}}),
    ];
    let m = s.fold(&acts, "");
    let ids: Vec<&str> = m.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "r"]);
    assert_eq!((m[1].text.as_str(), m[1].edited), ("fixed", true));
    assert_eq!(m[2].parent, "a");
    assert_eq!((m[0].reactions[0].count, m[0].reactions[0].mine.as_deref()), (2, Some("x1")));
    let who: Vec<&str> = m[0].reactions[0].users.iter().map(|u| u.id.as_str()).collect();
    assert_eq!(who, ["me", "y"]); // live reactions name their actor
}

/// An edit replaces the rich text too: the list draws `html` before `text`, so a formatted message whose `content` stayed
/// showed its old wording after every edit (the edit looked lost). An edit to plain text drops the old `content`.
#[test]
fn an_edit_replaces_the_rich_text() {
    let (tx, _rx) = std::sync::mpsc::channel();
    let (ktx, krx) = std::sync::mpsc::channel();
    let mut s = super::Session { hist: Default::default(), space_cover_urls: Default::default(), space_covers_done: Default::default(), full_desc: Default::default(), read_marks: Default::default(), covers_done: Default::default(), oracle_done: false, calls: Default::default(), img_jobs: vec![], images_done: Default::default(), uuids: Default::default(), avatars_done: Default::default(), agent: ureq::agent(), token: String::new(), my_email: String::new(), kms_token: String::new(), kms_loop: ktx, svc: Default::default(), device: String::new(),
        user: "me".into(), kms: None, keys: Default::default(), kms_rx: krx, spaces: Default::default(), out: tx, cover: String::new(), keep: Default::default(), live: Default::default(), extra: Default::default(), typing: Default::default(), subs: Default::default() };
    let p = |id: &str, t: &str, html: &str, parent: serde_json::Value| {
        let mut o = json!({"objectType": "comment", "displayName": t});
        if !html.is_empty() { o["content"] = json!(html); }
        json!({"id": id, "verb": "post", "object": o, "actor": {"id": "me"}, "parent": parent})
    };
    let acts = vec![
        p("a", "old bold", "<p><strong>old</strong> bold</p>", json!(null)),
        p("b", "old", "<p><strong>old</strong></p>", json!(null)),
        p("ea", "new plain", "", json!({"id": "a", "type": "edit"})),
        p("eb1", "first", "<p><em>first</em></p>", json!({"id": "b", "type": "edit"})),
        p("eb2", "second", "<p><em>second</em></p>", json!({"id": "b", "type": "edit"})),
    ];
    let m = s.fold(&acts, "");
    assert_eq!(m.len(), 2, "edits are not rows of their own");
    assert_eq!((m[0].id.as_str(), m[0].text.as_str(), m[0].html.as_str(), m[0].edited, m[0].mine), ("a", "new plain", "", true, true));
    assert_eq!((m[1].id.as_str(), m[1].text.as_str(), m[1].html.as_str(), m[1].edited), ("b", "second", "<p><em>second</em></p>", true), "the newest edit wins");
}

/// An edit goes out as a post whose parent is the edited message (its original activity id, type "edit"); a failed edit
/// says so, with the reason.
#[test]
fn an_edit_is_a_post_with_an_edit_parent() {
    let object = json!({"objectType": "comment", "displayName": "ENC(new)"});
    let body = super::send::post_body("kms://k/1", object.clone(), crate::cloud::PostKind::Edit("act-1".into()).parent());
    assert_eq!(body, json!({"verb": "post", "encryptionKeyUrl": "kms://k/1", "object": object, "parent": {"id": "act-1", "type": "edit"}}));
    let reply = super::send::post_body("kms://k/1", object.clone(), crate::cloud::PostKind::Reply("root".into()).parent());
    assert_eq!(reply["parent"], json!({"id": "root", "type": "reply"}));
    assert!(super::send::post_body("kms://k/1", object, crate::cloud::PostKind::New.parent()).get("parent").is_none());
    assert_eq!(super::friendly_failure(&body), "Couldn't edit the message");
    let e = "POST https://conv-a.example.com/conversation/api/v1/activities \u{2192} 403 {\"errorCode\":1}";
    assert_eq!(crate::cloud::report::friendly(&super::send::failure_text(super::friendly_failure(&body), e)),
        format!("{}: {}", crate::trq!("Couldn't edit the message"), crate::trq!("Don\u{2019}t have permission")));
}

/// The edit of a message with a file / image / GIF is a `share` (a `post` edit of it is refused: 400 "Posts of edit of
/// different verb not allowed") without the files (with them: 400 1400102 "Edit activity adding files or links is not
/// permitted"): the original's object kind and category, the new text, posted to `/content`.
#[test]
fn an_edit_of_a_shared_message_is_a_share_without_files() {
    let orig = json!({"id": "s1", "verb": "share", "object": {"id": "o1", "objectType": "content", "contentCategory": "images",
        "displayName": "ENC(old)", "content": "ENC(<p>old</p>)", "files": {"items": [{"objectType": "file", "scr": "x"}]}}});
    let object = json!({"objectType": "comment", "displayName": "ENC(new)"});
    let edit = super::send::post_body("kms://k/1", object, crate::cloud::PostKind::Edit("s1".into()).parent());
    let body = super::send::share_edit_body(edit, &orig);
    assert_eq!(body, json!({"verb": "share", "encryptionKeyUrl": "kms://k/1", "parent": {"id": "s1", "type": "edit"},
        "object": {"objectType": "content", "contentCategory": "images", "displayName": "ENC(new)"}}));
    assert_eq!(super::friendly_failure(&body), "Couldn't edit the message");
    assert_eq!(super::GIF_SHARE_PATH, "/content?transcode=true&async=false");
}

/// A rejected activity keeps the service's whole reason: the errorCode is never cut, the message loses addresses only.
/// The user's text is "Couldn't edit the message: <errorCode> <message>", without the request's address or body.
#[test]
fn a_rejection_keeps_the_error_code_and_message() {
    let e = "POST https://conv-k.wbx2.com/conversation/api/v1/activities \u{2192} 400 {\"errorCode\":1400049,\"message\":\"Encryption key url mismatch see https://x.example/y for a@b.example\"}";
    let r = super::send::rejection(e);
    assert_eq!(r, super::send::Rejection { status: "400".into(), code: "1400049".into(), message: "Encryption key url mismatch see for".into() });
    assert_eq!(super::send::rejection("timed out"), Default::default());
    // The toast text, as `submit` builds it and the job report shows it.
    let edit = json!({"verb": "post", "parent": {"id": "a", "type": "edit"}});
    let shown = crate::cloud::report::friendly(&super::send::failure_text(super::friendly_failure(&edit), e));
    assert_eq!(shown, format!("{}: 1400049 Encryption key url mismatch see for", crate::trq!("Couldn't edit the message")));
    assert!(!shown.contains("https") && !shown.contains('@'));
    // A refusal without an errorCode (the share edit sent as a post): the status stands in for it.
    let e = "POST https://conv-k.wbx2.com/conversation/api/v1/activities \u{2192} 400 {\"message\":\"Posts of edit of different verb not allowed\",\"errors\":[]}";
    assert_eq!(crate::cloud::report::friendly(&super::send::failure_text(super::friendly_failure(&edit), e)),
        format!("{}: 400 Posts of edit of different verb not allowed", crate::trq!("Couldn't edit the message")));
}

/// Manual check, never in CI: edits a message for real between the two throwaway test accounts. `APPDATA` points at a test
/// account's profile (a folder under `webox-test-accounts`), `LIVE_PEER` is the other test account, `LIVE_EDIT_OK=yes`.
/// `LIVE_ROLE=edit` posts a plain and a formatted message in the direct chat (or in the group `LIVE_SPACE`) and edits both
/// through `Req::Post` (`PostKind::Edit`); `LIVE_ROLE=read` (either account) loads the chat and prints the newest messages
/// as they fold. It never writes anywhere else: no chat with the peer and no `LIVE_SPACE` → it creates one with the peer.
/// After both edits show it edits the plain one again (an already edited message) and an older message of mine (history);
/// `LIVE_SPACE_ID` picks a test-account space by its id instead.
#[test]
#[ignore]
fn live_edit() {
    use crate::cloud::{auth, PostKind, Req, Resp};
    use std::time::{Duration, Instant};
    assert_eq!(std::env::var("LIVE_EDIT_OK").as_deref(), Ok("yes"));
    let peer = std::env::var("LIVE_PEER").unwrap();
    assert!(peer.starts_with("webox-test-"), "only between the test accounts");
    let dir = std::path::Path::new(&std::env::var("APPDATA").unwrap()).join("WebOx");
    assert!(dir.to_string_lossy().contains("webox-test-accounts"), "only with a test account's profile");
    let mut s = crate::system::load_settings(&dir);
    let base = auth::saved_broker(s["idbroker_base"].as_str());
    if auth::needs_refresh(s["issued_at"].as_u64().unwrap_or(0), s["expires_at"].as_u64().unwrap_or(0), auth::ttl_refresh_fraction(None)) {
        let t = auth::refresh(s["refresh_token"].as_str().unwrap_or(""), &base, s["oauth_device_id"].as_str().unwrap_or("")).expect("token renewal");
        s["token"] = json!(t.access); s["refresh_token"] = json!(t.refresh); s["expires_at"] = json!(t.expires_at); s["issued_at"] = json!(t.issued_at);
        crate::system::save_settings(&dir, &s);
    }
    let kms = s["refresh_token"].as_str().filter(|r| !r.is_empty()).map(|r| (r.to_string(), base.clone()));
    let c = crate::cloud::start(s["token"].as_str().unwrap_or("").to_string(), s["device"].as_str().map(String::from), kms);
    let edit = std::env::var("LIVE_ROLE").as_deref() == Ok("edit");
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let (plain, bold) = (format!("plain probe {stamp}"), format!("**bold probe** {stamp}"));
    let (mut space, mut step, mut created, t0) = (String::new(), 0, false, Instant::now());
    let (mut plain_id, mut bold_id, mut hist_id) = (String::new(), String::new(), String::new());
    while t0.elapsed() < Duration::from_secs(60) && step < 9 {
        match c.rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Resp::Spaces(l)) if space.is_empty() => {
                // The direct chat with the peer, else (the accounts may not open one) the probe space `LIVE_SPACE` of the test
                // accounts (created with the peer, or alone with `LIVE_ALONE=1`).
                let title = std::env::var("LIVE_SPACE").ok();
                let by_id = std::env::var("LIVE_SPACE_ID").ok(); // a test-account space named by its id
                let d: Vec<_> = l.iter().filter(|x| if let Some(i) = &by_id { &x.id == i } else { match &title {
                    Some(t) => !x.direct && x.title == *t,
                    None => x.direct && x.participants.iter().any(|p| p.email.eq_ignore_ascii_case(&peer)),
                } }).collect();
                println!("spaces: {} direct with the peer: {} {:?}", l.len(), d.len(), d.first().map(|d| &d.id));
                let Some(d) = d.first() else {
                    // No direct chat between the test accounts yet: the plain probe opens it (only ever with the peer).
                    if edit && !created {
                        created = true;
                        match &title {
                            Some(t) => c.req(Req::Group { title: Some(t.clone()), who: if std::env::var("LIVE_ALONE").is_ok() { vec![] } else { vec![peer.clone()] }, text: plain.clone() }),
                            None => c.req(Req::Direct { who: peer.clone(), text: plain.clone(), invite: false }),
                        }
                    }
                    continue
                };
                space = d.id.clone();
                if edit {
                    if !created { c.req(Req::Post { space: space.clone(), text: plain.clone(), markdown: false, mentions: vec![], kind: PostKind::New }); }
                    c.req(Req::Post { space: space.clone(), text: bold.clone(), markdown: true, mentions: vec![], kind: PostKind::New });
                } else { step = 8; }
                c.req(Req::Messages(space.clone()));
            }
            Ok(Resp::Messages(sid, l)) if sid == space => {
                let show = |m: &crate::cloud::Message| println!("  {} mine={} edited={} images={} text={:?} html={:?}", &m.id[..8.min(m.id.len())], m.mine, m.edited, m.images.len(), m.text, m.html);
                if step == 8 { println!("read:"); for m in l.iter().rev().take(4).rev() { show(m) } step = 9; continue }
                if plain_id.is_empty() { if let Some(m) = l.iter().find(|m| m.text == plain) { plain_id = m.id.clone(); println!("posted plain"); show(m) } }
                if bold_id.is_empty() { if let Some(m) = l.iter().find(|m| m.text.contains("bold probe") && !m.html.is_empty()) { bold_id = m.id.clone(); println!("posted bold"); show(m) } }
                if step == 0 && !plain_id.is_empty() && !bold_id.is_empty() {
                    step = 1;
                    c.req(Req::Post { space: space.clone(), text: format!("edited probe {stamp}"), markdown: false, mentions: vec![], kind: PostKind::Edit(plain_id.clone()) });
                    c.req(Req::Post { space: space.clone(), text: format!("**edited bold** {stamp}"), markdown: true, mentions: vec![], kind: PostKind::Edit(bold_id.clone()) });
                } else if step >= 1 {
                    println!("after edits ({} rows):", l.len());
                    for m in l.iter().filter(|m| m.id == plain_id || m.id == bold_id || m.id == hist_id || m.text.contains(&stamp.to_string())) { show(m) }
                    let edited = |id: &str, t: &str| l.iter().any(|m| m.id == id && m.edited && m.text == t);
                    if step == 1 && edited(&plain_id, &format!("edited probe {stamp}")) && edited(&bold_id, &format!("edited bold {stamp}")) {
                        // An already edited message again (its parent stays the original post) and an older message of mine.
                        step = 2;
                        c.req(Req::Post { space: space.clone(), text: format!("edited twice {stamp}"), markdown: false, mentions: vec![], kind: PostKind::Edit(plain_id.clone()) });
                        if let Some(h) = l.iter().find(|m| m.mine && m.notice.is_empty() && !m.text.contains(&stamp.to_string())) {
                            hist_id = h.id.clone();
                            c.req(Req::Post { space: space.clone(), text: format!("history edited {stamp}"), markdown: false, mentions: vec![], kind: PostKind::Edit(hist_id.clone()) });
                        }
                    } else if step == 2 && edited(&plain_id, &format!("edited twice {stamp}")) && (hist_id.is_empty() || edited(&hist_id, &format!("history edited {stamp}"))) {
                        println!("all edits shown (history message: {})", if hist_id.is_empty() { "none" } else { "edited" });
                        step = 9;
                    }
                }
            }
            Ok(Resp::Error(e)) => println!("error {e}"),
            _ => {}
        }
    }
    assert_eq!(step, 9, "timed out");
}
