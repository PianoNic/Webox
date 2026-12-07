//! The importer against made-up client files (there is no Discord data in this repository: the test font is a single square
//! made for the test, the sound Webox's own test tone), and once against the real discord.com (`--ignored`).
use super::*;
use std::collections::HashMap;
use std::path::PathBuf;

const WOFF2: &[u8] = include_bytes!("../../../../tests/fixtures/fonts/square.woff2");
const MP3: &[u8] = include_bytes!("../../../../assets/test_sounds/tone.mp3");

/// A made-up icon component shaped like the ones in Discord's bundle: a secondary shape in a colour that defaults to
/// "transparent", then the icon's own path.
fn component(name: &str, d: &str) -> String {
    format!(r#"{name}:function(e){{let{{size:t="md",secondaryColor:o="transparent",color:c=r.A.colors.X,colorClass:u="",..._}}=e;return(0,i.jsxs)("svg",{{...(0,a.A)(_),xmlns:"http://www.w3.org/2000/svg",width:t,height:t,fill:"none",viewBox:"0 0 24 24",children:[(0,i.jsx)("circle",{{cx:"12",cy:"12",r:"10",fill:"string"==typeof o?o:o.css,className:u}}),(0,i.jsx)("path",{{fill:"string"==typeof c?c:c.css,fillRule:"evenodd",d:"{d}",clipRule:"evenodd",className:u}})]}})}}}})"#)
}

/// Every icon the importer wants, made up: the real export names, with made-up shapes.
/// Each a different small square inside the 24 x 24 box (one outside would draw nothing and be refused).
fn all_icons() -> String {
    ICONS.iter().enumerate().map(|(i, ic)| { let (x, y) = (i % 22, i / 22); component(ic.export, &format!("M{x} {y}h2v2H{x}z")) }).collect::<Vec<_>>().join(",")
}

/// The module map and modules of the sounds, made up.
fn sound_modules(skip: &str) -> String {
    let map: Vec<String> = SOUNDS.iter().enumerate().filter(|(_, s)| **s != skip).map(|(i, s)| format!("\"./{s}.mp3\":\"{}\"", 1000 + i)).collect();
    let mods: Vec<String> = SOUNDS.iter().enumerate().map(|(i, s)| format!("{}(e,t,n){{\"use strict\";e.exports=n.p+\"snd{s}.mp3\"}}", 1000 + i)).collect();
    format!("var m={{{}}};x={{{}}}", map.join(","), mods.join(","))
}

const PAGE: &str = r#"<html><head><link rel="stylesheet" href="/assets/a1.css"><link rel="stylesheet" href="/assets/fonts.css">
<link href="https://evil.example/x.css"><script defer src="/assets/1.js"></script><script defer src="/assets/web.abc.js"></script>
<script src="/assets/../x.js"></script><script defer src="/assets/1.js"></script></head></html>"#;

fn fonts_css() -> String {
    let mut s = String::from("@font-face{font-family:Other;font-weight:400;src:url(/assets/other.woff2) format(\"woff2\")}");
    for (w, _) in FONTS {
        s += &format!("@font-face{{font-family:gg sans;font-style:italic;font-weight:{w};src:url(\"/assets/i{w}.woff2\") format(\"woff2\")}}");
        s += &format!("@font-face{{font-family:\"gg sans\";font-style:normal;font-weight:{w};src:url(\"/assets/n{w}.woff2\") format(\"woff2\")}}");
    }
    s
}

/// A made-up default avatar: a plain square PNG of `w` x `h` pixels.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut b = vec![];
    image::RgbaImage::from_pixel(w, h, image::Rgba([88, 101, 242, 255])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
    b
}

/// A made-up client in memory; counts the requests.
struct Fake { files: HashMap<String, Vec<u8>>, asked: Mutex<Vec<String>> }
impl Fake {
    fn new(main: String, other: String) -> Fake {
        let mut files: HashMap<String, Vec<u8>> = HashMap::new();
        files.insert(APP.into(), PAGE.as_bytes().to_vec());
        files.insert(format!("{ORIGIN}/assets/a1.css"), b".x{color:red}".to_vec());
        files.insert(format!("{ORIGIN}/assets/fonts.css"), fonts_css().into_bytes());
        for (w, _) in FONTS { files.insert(format!("{ORIGIN}/assets/n{w}.woff2"), WOFF2.to_vec()); }
        for s in SOUNDS { files.insert(format!("{ORIGIN}/assets/snd{s}.mp3"), MP3.to_vec()); }
        files.insert(format!("{ORIGIN}/assets/web.abc.js"), main.into_bytes());
        files.insert(format!("{ORIGIN}/assets/1.js"), other.into_bytes());
        for i in 0..AVATARS { files.insert(avatar_url(i), png(64, 64)); }
        Fake { files, asked: Default::default() }
    }
    fn count(&self, u: &str) -> usize { self.asked.lock().unwrap().iter().filter(|x| x.as_str() == u).count() }
}
impl Fetch for Fake {
    fn get(&self, url: &str, max: usize, _: &AtomicBool) -> Result<Vec<u8>, String> {
        assert!(allowed(url), "{url}");
        self.asked.lock().unwrap().push(url.into());
        let b = self.files.get(url).cloned().ok_or_else(|| "HTTP 404".to_string())?;
        if b.len() > max { return Err("too large".into()) }
        Ok(b)
    }
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("webox-discord-import-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}
fn no() -> AtomicBool { AtomicBool::new(false) }

#[test]
fn the_page_gives_scripts_and_styles_on_discords_origin_only() {
    let (js, css) = asset_urls(PAGE);
    assert_eq!(js, [format!("{ORIGIN}/assets/web.abc.js"), format!("{ORIGIN}/assets/1.js")], "the main bundle first, each once");
    assert_eq!(css, [format!("{ORIGIN}/assets/a1.css"), format!("{ORIGIN}/assets/fonts.css")]);
    for bad in ["https://cdn.example/assets/x.js", "/assets/../x", "/assets/", "/app", "//evil.example/assets/x.js", "/assets/a b.js"] { assert_eq!(resolve(bad), None, "{bad}"); }
    for bad in ["http://discord.com/app", "https://discord.com.evil.example/x", "https://discord.com@evil.example/", "https://discord.com//x", "https://discord.comx/"] { assert!(!allowed(bad), "{bad}"); }
    // On the CDN only the six default avatars.
    assert!((0..AVATARS).all(|i| allowed(&avatar_url(i))));
    assert_eq!(avatar_url(5), "https://cdn.discordapp.com/embed/avatars/5.png");
    for bad in ["https://cdn.discordapp.com/embed/avatars/6.png", "https://cdn.discordapp.com/avatars/1/a.png", "http://cdn.discordapp.com/embed/avatars/0.png", "https://cdn.discordapp.com/embed/avatars/0.png?x", "https://cdn.discordapp.com.evil.example/embed/avatars/0.png"] { assert!(!allowed(bad), "{bad}"); }
    assert_eq!(fingerprint(PAGE), fingerprint(&PAGE.replacen("<script defer src=\"/assets/1.js\"></script>", "", 1)), "each file once, in any order");
    assert_ne!(fingerprint(PAGE), fingerprint(&PAGE.replace("web.abc", "web.abd")));
}

#[test]
fn only_upright_gg_sans_faces_count() {
    let faces = font_faces(&fonts_css());
    assert_eq!(faces.len(), FONTS.len());
    for (w, _) in FONTS { assert!(faces.contains(&(*w, format!("{ORIGIN}/assets/n{w}.woff2"))), "{w}"); }
}

#[test]
fn an_icon_becomes_a_one_colour_svg() {
    let js = format!("x={{{},{}}}", component("UserSettingsIcon", "M9 9h1v1H9z"), component("SettingsIcon", "M1 1h2v2H1z"));
    let svg = icon(&js, "SettingsIcon").unwrap();
    assert_eq!(svg, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" fill=\"none\" viewBox=\"0 0 24 24\"><path fill=\"currentColor\" fill-rule=\"evenodd\" d=\"M1 1h2v2H1z\" clip-rule=\"evenodd\"/></svg>\n",
        "the transparent secondary circle is left out, and not the longer name's icon");
    assert!(crate::icons::check_svg(svg.as_bytes()).is_ok());
    assert_eq!(icon(&js, "NoSuchIcon"), None);
    let all = icons(&js);
    assert_eq!(all.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["UserSettingsIcon", "SettingsIcon"]);
    assert_eq!(signature(&svg), signature(&all[1].1));
}

#[test]
fn a_sound_is_found_by_its_name_in_the_module_map() {
    let js = sound_modules("");
    assert_eq!(sound_url(&js, "message1").as_deref(), Some(&*format!("{ORIGIN}/assets/sndmessage1.mp3")));
    assert_eq!(sound_url(&js, "halloween_message1"), None);
    assert_eq!(sound_url(&sound_modules("mute"), "mute"), None);
    // another module id that ends in the same digits is not the sound's module
    assert_eq!(sound_url("\"./a.mp3\":\"12\",112(e,t,n){e.exports=n.p+\"wrong.mp3\"},12(e,t,n){e.exports=n.p+\"right.mp3\"}", "a").as_deref(), Some(&*format!("{ORIGIN}/assets/right.mp3")));
}

#[test]
fn an_import_writes_everything_and_only_when_needed() {
    // One icon renamed (found by its shape), one only in the second script, one sound missing.
    let renamed = ICONS[1].export;
    let main = format!("e={{{}}};{}", all_icons().replace(&format!("{renamed}:function("), "RenamedArrowIcon:function(").replace(&format!("{}:function(", ICONS[2].export), "Gone:function("), sound_modules("reconnect"));
    let other = format!("e={{{}}}", component(ICONS[2].export, "M2 2h1v1H2z"));
    let f = Fake::new(main, other);
    let dir = tmp("ok");
    assert_eq!(plan(&dir, 0), Plan::Import);
    let Done::Imported(o) = update(&f, &dir, false, 1_000, &no()) else { panic!() };
    assert_eq!((o.fonts, o.sounds), (FONTS.len(), SOUNDS.len() - 1));
    assert!(o.missing.contains(&"reconnect.mp3".to_string()) && o.missing.contains(&renamed.to_string()), "{:?}", o.missing);
    assert_eq!((o.icons, o.avatars), (ICONS.len() - 1, AVATARS));
    for i in 0..AVATARS { assert!(avatar_ok(&std::fs::read(dir.join(avatar_file(i))).unwrap()), "{i}"); }
    for (_, file) in FONTS { assert_eq!(&std::fs::read(dir.join(file)).unwrap()[..4], &[0, 1, 0, 0], "{file}: TrueType"); }
    assert!(dir.join(sound_file("message1")).is_file() && !dir.join(sound_file("reconnect")).exists());
    assert!(dir.join(ICONS[2].file).is_file(), "from the second script");
    assert!(f.count(&format!("{ORIGIN}/assets/other.woff2")) == 0 && f.count(&format!("{ORIGIN}/assets/i400.woff2")) == 0, "only the faces it needs");
    // An icon this client does not have is noted: Webox's icon is drawn there, and it is not imported again until Discord's
    // client changes. One that went missing on this computer is.
    assert_eq!(plan(&dir, 2_000), Plan::Nothing, "complete and checked today");
    std::fs::remove_file(dir.join(ICONS[0].file)).unwrap();
    assert_eq!(plan(&dir, 2_000), Plan::Import);
    std::fs::write(dir.join(ICONS[0].file), "<svg/>").unwrap();
    assert_eq!(plan(&dir, 2_000), Plan::Nothing);
    assert_eq!(plan(&dir, 1_000 + CHECK_EVERY_MS), Plan::Check, "once a day");
    // The daily check: the same bundles change nothing (one request), new ones import again.
    let before = f.asked.lock().unwrap().len();
    assert_eq!(update(&f, &dir, false, 1_000 + CHECK_EVERY_MS, &no()), Done::Unchanged);
    assert_eq!(f.asked.lock().unwrap().len(), before + 1);
    assert_eq!(plan(&dir, 1_000 + CHECK_EVERY_MS + 5), Plan::Nothing);
    let mut f2 = Fake::new(String::new(), String::new());
    f2.files = f.files.clone();
    f2.files.insert(APP.into(), PAGE.replace("a1.css", "a2.css").into_bytes());
    f2.files.insert(format!("{ORIGIN}/assets/a2.css"), b"".to_vec());
    assert!(matches!(update(&f2, &dir, false, 3 * CHECK_EVERY_MS, &no()), Done::Imported(_)));
    // Removing takes every file and the record.
    assert_eq!(remove(&dir), FONTS.len() + ICONS.len() - 1 + SOUNDS.len() - 1 + AVATARS, "the renamed icon went with the new import");
    assert!(!dir.join("avatars").exists());
    assert_eq!(plan(&dir, 0), Plan::Import);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn default_avatars_must_be_square_pngs_and_a_bad_one_is_left_out() {
    assert!(avatar_ok(&png(256, 256)));
    assert!(!avatar_ok(&png(256, 128)), "not square");
    assert!(!avatar_ok(&png(16, 16)), "too small");
    assert!(!avatar_ok(b"<svg/>") && !avatar_ok(&png(64, 64)[..40]), "not a whole PNG");
    let mut f = Fake::new(format!("e={{{}}};{}", all_icons(), sound_modules("")), String::new());
    f.files.insert(avatar_url(2), b"GIF89a".to_vec());
    f.files.remove(&avatar_url(4));
    let dir = tmp("avatars");
    // An older import had all six: the ones not usable now must not stay behind.
    for i in 0..AVATARS { write(&dir, &avatar_file(i), &png(64, 64)).unwrap(); }
    let Done::Imported(o) = update(&f, &dir, true, 1, &no()) else { panic!() };
    assert_eq!(o.avatars, AVATARS - 2);
    assert!(o.missing.contains(&avatar_file(2)) && o.missing.contains(&avatar_file(4)), "{:?}", o.missing);
    assert!(!dir.join(avatar_file(2)).exists() && !dir.join(avatar_file(4)).exists() && dir.join(avatar_file(0)).is_file());
    assert_eq!(plan(&dir, 2), Plan::Import, "incomplete: tried again on the next start");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_changed_client_or_no_network_changes_nothing() {
    let f = Fake::new(format!("e={{{}}};{}", all_icons(), sound_modules("")), String::new());
    let mut no_font = Fake::new(String::new(), String::new());
    no_font.files = f.files.clone();
    no_font.files.insert(format!("{ORIGIN}/assets/fonts.css"), b"@font-face{font-family:gg sans;font-weight:400;src:url(/assets/n400.woff2)}".to_vec());
    let dir = tmp("fail");
    match update(&no_font, &dir, false, 0, &no()) { Done::Failed(e) => assert!(e.contains("weight 500") && e.contains("needs an update"), "{e}"), d => panic!("{d:?}") }
    assert!(!dir.exists(), "nothing written");
    let mut offline = Fake::new(String::new(), String::new());
    offline.files.clear();
    assert!(matches!(update(&offline, &dir, false, 0, &no()), Done::Failed(_)));
    assert!(matches!(run(&f, &dir, None, &AtomicBool::new(true)), Err(Fail::Cancelled)));
    assert!(!dir.exists());
}

/// The real thing: `cargo test discord_live -- --ignored --nocapture` (into `DISCORD_ASSETS_OUT` if set). Every icon must
/// match its signature, and every sound must decode within the theme limits.
#[test]
#[ignore]
fn discord_live_import() {
    let dir = std::env::var_os("DISCORD_ASSETS_OUT").map(PathBuf::from).unwrap_or_else(|| tmp("live"));
    let t = std::time::Instant::now();
    let d = update(&Net::new(), &dir, true, 1, &no());
    println!("{d:?} in {:?} -> {}", t.elapsed(), dir.display());
    let Done::Imported(o) = d else { panic!("{d:?}") };
    assert!(o.missing.is_empty(), "{:?}", o.missing);
    let schemes = super::schemes::load(&dir);
    for s in &schemes { println!("scheme {} ({}): {} variables{}", s.id, s.name, s.vars.len(), s.gradient.as_ref().map_or(String::new(), |(g, _)| format!(", {} stops at {} deg", g.stops.len(), g.angle))); }
    assert!(schemes.iter().filter(|s| s.gradient.is_none()).count() == super::schemes::STANDARD.len() && schemes.len() > 10, "{}", schemes.len());
    assert!(schemes.iter().all(|s| s.vars.len() == super::schemes::wanted().len()), "every mapped variable resolved");
    let app = super::app_icons::load(&dir);
    println!("app icons: {}", app.iter().map(|i| format!("{} ({} bytes)", i.name, i.png.len())).collect::<Vec<_>>().join(", "));
    assert!(app.len() > 10, "{}", app.len());
    let changed: Vec<String> = ICONS.iter().filter_map(|ic| {
        let sig = signature(&std::fs::read_to_string(dir.join(ic.file)).unwrap());
        (sig != ic.sig).then(|| format!("{}: {sig}", ic.export))
    }).collect();
    assert!(changed.is_empty(), "signatures to update in ICONS:\n{}", changed.join("\n"));
    assert_eq!(o.avatars, AVATARS);
    for s in SOUNDS {
        let pcm = crate::media::sounds::decode_theme_sound(std::fs::read(dir.join(sound_file(s))).unwrap(), Some("mp3")).unwrap();
        println!("{s}: {:.2} s", pcm.len() as f32 / 48_000.0);
    }
}

/// Icons Webox draws that keep Webox's own (Momentum / Webex) icon in the Discord theme, drawn in the theme's colours like the
/// Discord ones. Every other icon Webox draws has a Discord icon in the manifest ([`every_icon_webox_draws_is_mapped_or_kept`]).
const KEPT: &[&str] = &[
    // The message menu's thread entry: the importer has no Discord thread icon.
    "reply-list-regular",
    // Illustrations, empty states and pictures in their own colours (not one-colour icons).
    "Callhistory_empty_space", "Contacts_empty_space", "call-192-cobalt-lime", "call-voicemail-192-cobalt-lime", "campfire-gather-192-cobalt-lime",
    "cisco-ai-assistant-color-gradient", "color-sparkle-filled", "color-sparkle-regular", "contacts-320", "desert-open-results-192-cobalt-lime",
    "emojipicker_illustration", "empty_voicemail", "files-192-cobalt-lime", "flashlight-search-192-cobalt-lime", "highlights_avatar_120",
    "hide-video-dark", "hide-video-light", "lighthouse-filter-192-cobalt-lime", "meetings-320-cobalt-lime", "message-activity-192-cobalt-lime",
    "message-send-320", "message-send-320-cobalt-lime", "people-chat-320-cobalt-lime", "show-in-floating-window-dark",
    "show-in-floating-window-light", "show-with-others-dark", "show-with-others-light", "whiteboards-192-cobalt-lime",
    // Presence badges (the theme draws presence as Discord's dots).
    "busy-presence-regular", "camera-presence-filled", "dnd-presence-badge-filled", "generic-device-video-filled", "meetings-presence-badge-filled",
    "phone-filled", "pto-presence-filled", "quiet-hours-presence-filled", "recents-presence-badge-filled", "share-screen-badge-filled",
    // File types: Discord shows file pictures, not icons, for these.
    "file-code-regular", "file-pdf-filled", "file-pdf-regular", "file-powerpoint-filled", "file-powerpoint-regular", "file-spreadsheet-filled",
    "file-spreadsheet-regular", "file-text-filled", "file-text-regular", "file-video-filled", "file-video-regular", "file-word-regular",
    "file-zip-filled", "file-zip-regular",
    // Webex calling and meetings features Discord has no icon for.
    "arrow-circle-left-bold", "arrow-circle-right-bold", "arrow-circle-up-bold", "backspace-regular", "calendar-add-bold", "calendar-add-regular",
    "call-incoming-regular", "call-missed-filled", "call-missed-regular", "call-outgoing-regular", "cellular-regular", "device-connection-regular",
    "dialpad-regular", "dock-window-regular", "handset-down-slash-regular", "layout-side-by-side-vertical-regular", "lower-hand-regular",
    "mirror-regular", "pin-muted-bold", "raise-hand-filled", "raise-hand-regular", "recurring-regular", "rotate-content-bold", "selfview_16",
    "side-panel-bold", "voicemail-regular", "waiting-room-regular", "whiteboard-content-filled",
    // Other Webex features and tools Discord has no icon for.
    "accessibility-regular", "adjust-regular", "application-bold", "application-panel-regular", "archive-regular", "arrow-down-filled",
    "arrow-up-filled", "draft-indicator-bold", "heading-one-regular", "heading-three-regular", "heading-two-regular", "horizontal-line-regular",
    "keyboard-regular", "location-regular", "markdown-regular", "markdown_16_em", "open-pages-regular", "participant-remove-regular",
    "schedule-send-bold", "schedule-send-regular", "screenshot-regular", "screenshot_16_em", "select-all-regular", "translate-regular",
    "trending-regular", "webex-teams-remove-regular", "zoom-in-regular", "zoom-out-regular",
    // Quit in the profile popout: Discord has no power icon (its door is Sign out's).
    "power-regular",
    // System rows' join / leave arrow without a theme's own (turned; the theme maps arrow-right-bold / arrow-left-bold instead).
    "arrow-tail-down-bold",
    // Names that are icon names but not drawn as icons where they appear (a layout variant, a test).
    "line", "server-connection",
];

/// Every string literal in `dir` (Rust sources, layout and theme files) that names an icon Webox can draw.
fn icon_names_in(dir: &Path, out: &mut std::collections::BTreeSet<String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() { icon_names_in(&p, out); continue }
        if !p.extension().is_some_and(|x| x == "rs" || x == "json") { continue }
        let s = std::fs::read_to_string(&p).unwrap_or_default();
        for lit in s.split('"').skip(1).step_by(2) {
            if !lit.is_empty() && lit.len() < 64 && lit.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') && crate::icons::known(lit) { out.insert(lit.to_string()); }
        }
    }
}

/// The inventory: every icon Webox draws (named anywhere in its sources or built-in layouts and themes) is either mapped to a
/// Discord icon in the Discord theme or listed in [`KEPT`]; every mapping names a file the importer writes.
#[test]
fn every_icon_webox_draws_is_mapped_or_kept() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let m: serde_json::Value = serde_json::from_str(include_str!("../../../../themes/discord/webox-ui.json")).unwrap();
    let mapped = m["icons"].as_object().unwrap();
    let files = all_files();
    for (name, v) in mapped {
        assert!(crate::icons::known(name), "{name}: not an icon Webox draws");
        let f = v.as_str().unwrap().strip_prefix("user:").unwrap();
        assert!(files.iter().any(|x| x == f), "{name}: {f} is not written by the importer");
        assert!(!KEPT.contains(&name.as_str()), "{name}: both mapped and kept");
    }
    let mut used = std::collections::BTreeSet::new();
    icon_names_in(&root.join("src"), &mut used);
    icon_names_in(&root.join("themes"), &mut used);
    let open: Vec<&String> = used.iter().filter(|n| !mapped.contains_key(n.as_str()) && !KEPT.contains(&n.as_str())).collect();
    assert!(open.is_empty(), "icons drawn but neither mapped to a Discord icon nor listed in KEPT: {open:?}");
    let stale: Vec<&&str> = KEPT.iter().filter(|k| !used.contains(**k)).collect();
    assert!(stale.is_empty(), "KEPT lists icons Webox no longer names: {stale:?}");
    // Every icon the importer looks for is used by the manifest (none fetched for nothing).
    for ic in ICONS { assert!(mapped.values().any(|v| v.as_str() == Some(&format!("user:{}", ic.file))), "{}: not mapped", ic.export); }
}

/// A saved sample in the shape of Discord's bundle (`tests/fixtures/discord/icons-sample.js`, hand-made: its shapes are
/// squares and crosses made for the test, not Discord's): whole export names only, transparent secondary shapes left out,
/// and an icon that fails the SVG checks (a `javascript:` value, nothing drawn) is refused like one that is not there.
#[test]
fn icons_are_extracted_from_a_saved_sample() {
    let js = include_str!("../../../../tests/fixtures/discord/icons-sample.js");
    let svg = |name: &str| icon(js, name).unwrap();
    let head = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" fill=\"none\" viewBox=\"0 0 24 24\">";
    assert_eq!(svg("MagnifyingGlassIcon"), format!("{head}<path fill=\"currentColor\" fill-rule=\"evenodd\" d=\"M4 4h10v10H4zM6 6v6h6V6z\" clip-rule=\"evenodd\"/></svg>\n"),
        "not ChannelListMagnifyingGlassIcon, which comes first");
    assert_eq!(svg("PlusLargeIcon"), format!("{head}<path fill=\"currentColor\" d=\"M11 2h2v9h9v2h-9v9h-2v-9H2v-2h9z\"/></svg>\n"));
    assert_eq!(svg("CalendarIcon"), format!("{head}<rect width=\"20\" height=\"16\" x=\"2\" y=\"6\" rx=\"3\" fill=\"currentColor\"/><circle cx=\"7\" cy=\"12\" r=\"2\" fill=\"none\"/></svg>\n"),
        "the transparent secondary shape is left out");
    for ok in ["MagnifyingGlassIcon", "PlusLargeIcon", "CalendarIcon"] { assert!(usable(&svg(ok)), "{ok}"); }
    assert!(!usable(&svg("WarningIcon")) && !usable(&svg("PinIcon")), "javascript: and an empty drawing are refused");
    assert_eq!(icon(js, "BellIcon"), None);
    assert_eq!(icons(js).len(), 6);

    // Imported: the found icons are written, the others are noted and fall back to Webox's icons, and that does not make
    // every start import again (only a new Discord client does).
    let f = Fake::new(format!("{js};{}", sound_modules("")), String::new());
    let dir = tmp("sample");
    let Done::Imported(o) = update(&f, &dir, true, 1, &no()) else { panic!() };
    assert_eq!(o.icons, 3);
    for ic in ICONS {
        let found = ["MagnifyingGlassIcon", "PlusLargeIcon", "CalendarIcon"].contains(&ic.export);
        assert_eq!(dir.join(ic.file).is_file(), found, "{}", ic.export);
        assert_eq!(o.missing.contains(&ic.export.to_string()), !found, "{}", ic.export);
    }
    assert_eq!(Stamp::read(&dir).unwrap().missing.unwrap().len(), ICONS.len() - 3 + 2, "and no colour schemes or app icons in this sample");
    assert_eq!(plan(&dir, 2), Plan::Nothing);
    // A record from before the missing icons were noted: every icon counts, so it imports once more.
    let mut old = Stamp::read(&dir).unwrap();
    old.missing = None;
    old.write(&dir);
    assert_eq!(plan(&dir, 2), Plan::Import);
    let _ = std::fs::remove_dir_all(dir);
}

/// The colour schemes come with the import: the theme classes from a style file and the gradient presets from the main
/// script (hand-made samples, `tests/fixtures/discord/schemes-sample.*`), written as `schemes.json`. An import from before
/// the schemes existed is incomplete, so it runs once more; a client without them imports everything else.
#[test]
fn colour_schemes_are_imported_with_the_rest() {
    let css = include_str!("../../../../tests/fixtures/discord/schemes-sample.css");
    let js = include_str!("../../../../tests/fixtures/discord/schemes-sample.js");
    let mut f = Fake::new(format!("e={{{}}};{};{js}", all_icons(), sound_modules("")), String::new());
    f.files.insert(format!("{ORIGIN}/assets/a1.css"), css.as_bytes().to_vec());
    let dir = tmp("schemes");
    let Done::Imported(o) = update(&f, &dir, true, 1, &no()) else { panic!() };
    assert!(!o.missing.contains(&super::schemes::FILE.to_string()), "{:?}", o.missing);
    let s = super::schemes::load(&dir);
    assert_eq!(s.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["light", "ash", "dark", "onyx", "sample_dawn", "sample_night"]);
    assert_eq!(plan(&dir, 2), Plan::Nothing);
    // the schemes file gone (an import from before them): incomplete
    std::fs::remove_file(dir.join(super::schemes::FILE)).unwrap();
    assert_eq!(plan(&dir, 2), Plan::Import);
    // a client without them: everything else is imported, the file is noted as missing and removed, the theme keeps its colours
    f.files.insert(format!("{ORIGIN}/assets/a1.css"), b".x{color:red}".to_vec());
    let main = format!("e={{{}}};{}", all_icons(), sound_modules(""));
    f.files.insert(format!("{ORIGIN}/assets/web.abc.js"), main.into_bytes());
    std::fs::write(dir.join(super::schemes::FILE), "{}").unwrap();
    let Done::Imported(o) = update(&f, &dir, true, 3, &no()) else { panic!() };
    assert!(o.missing.contains(&super::schemes::FILE.to_string()));
    assert!(!dir.join(super::schemes::FILE).exists() && super::schemes::load(&dir).is_empty());
    assert_eq!(plan(&dir, 4), Plan::Nothing, "not imported again on every start for them");
    let _ = std::fs::remove_dir_all(dir);
}

/// The app icons come with the import (a hand-made sample, `tests/fixtures/discord/app-icons-sample.js`, with made-up
/// pictures): the square ones are kept as PNG with their list; a client without them imports everything else and an
/// earlier import's pictures go.
#[test]
fn app_icons_are_imported_with_the_rest() {
    use super::app_icons;
    let js = include_str!("../../../../tests/fixtures/discord/app-icons-sample.js");
    let mut f = Fake::new(format!("e={{{}}};{};{js}", all_icons(), sound_modules("")), String::new());
    for (file, pic) in [("sample0default.png", png(64, 64)), ("sample1stripes.png", png(300, 300)), ("sample2wide.png", png(64, 32))] {
        f.files.insert(format!("{ORIGIN}/assets/{file}"), pic);
    }
    let dir = tmp("app-icons");
    let Done::Imported(o) = update(&f, &dir, true, 1, &no()) else { panic!() };
    assert!(!o.missing.contains(&app_icons::FILE.to_string()), "{:?}", o.missing);
    let icons = app_icons::load(&dir);
    assert_eq!(icons.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["default", "sample_stripes"], "the one that is not square is left out");
    assert_eq!(plan(&dir, 2), Plan::Nothing);
    // a client without them: the list and the pictures go, and that does not make every start import again
    f.files.insert(format!("{ORIGIN}/assets/web.abc.js"), format!("e={{{}}};{}", all_icons(), sound_modules("")).into_bytes());
    let Done::Imported(o) = update(&f, &dir, true, 3, &no()) else { panic!() };
    assert!(o.missing.contains(&app_icons::FILE.to_string()));
    assert!(app_icons::load(&dir).is_empty() && !dir.join(app_icons::DIR).exists());
    assert_eq!(plan(&dir, 4), Plan::Nothing);
    // removing the import takes them too
    let _ = update(&Fake::new(format!("e={{{}}};{};{js}", all_icons(), sound_modules("")), String::new()), &dir, true, 5, &no());
    remove(&dir);
    assert!(!dir.join(app_icons::DIR).exists() && !dir.join(app_icons::FILE).exists());
    let _ = std::fs::remove_dir_all(dir);
}


/// Left and right arrows come in matching pairs (the title bar's back and forward buttons, ...): wherever the theme maps both
/// directions of an icon, they are the same Discord icon family, mirrored (`chevron-small-left` / `chevron-small-right`).
#[test]
fn left_and_right_arrows_are_matching_pairs() {
    let m: serde_json::Value = serde_json::from_str(include_str!("../../../../themes/discord/webox-ui.json")).unwrap();
    let icons = m["icons"].as_object().unwrap();
    let mut pairs = 0;
    for (left, file) in icons.iter().filter(|(k, _)| k.contains("left")) {
        let Some(right_file) = icons.get(&left.replace("left", "right")) else { continue };
        assert_eq!(file.as_str().unwrap().replace("left", "right"), right_file.as_str().unwrap(), "{left} and its right-hand twin");
        pairs += 1;
    }
    assert!(pairs >= 3, "back / forward and the other arrow pairs are mapped ({pairs})");
    assert!(icons.contains_key("arrow-left-regular") && icons.contains_key("arrow-right-regular"), "the title bar's back and forward");
}
