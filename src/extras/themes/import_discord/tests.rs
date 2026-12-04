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
fn all_icons() -> String { ICONS.iter().enumerate().map(|(i, ic)| component(ic.export, &format!("M{i} {i}h1v1H{i}z"))).collect::<Vec<_>>().join(",") }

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
    // An icon is missing: incomplete, so the next start imports again.
    assert_eq!(plan(&dir, 2_000), Plan::Import);
    std::fs::write(dir.join(ICONS[1].file), "<svg/>").unwrap();
    assert_eq!(plan(&dir, 2_000), Plan::Nothing, "complete and checked today");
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
    for ic in ICONS { assert_eq!(signature(&std::fs::read_to_string(dir.join(ic.file)).unwrap()), ic.sig, "{}", ic.export); }
    assert_eq!(o.avatars, AVATARS);
    for s in SOUNDS {
        let pcm = crate::media::sounds::decode_theme_sound(std::fs::read(dir.join(sound_file(s))).unwrap(), Some("mp3")).unwrap();
        println!("{s}: {:.2} s", pcm.len() as f32 / 48_000.0);
    }
}
