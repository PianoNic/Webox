//! The Discord theme's assets (`themes/discord`): Discord's gg sans font, icons and sounds, fetched on this computer from
//! Discord's public web client and kept in the theme's user-assets folder. Neither Webox nor its repository contain them.
//!
//! - A plain GET of `https://discord.com/app` (no cookies, no account, no redirects) gives the script and style files.
//! - Fonts: the upright gg sans `@font-face` rules (400 / 500 / 600 / 700) in the style files; the WOFF2 files become TrueType
//!   (`wuff`).
//! - Icons: the icon components of the scripts, by export name (`MicrophoneIcon:function(e){...}`) or, when a name changed,
//!   by a signature of their shapes; written as one-colour SVGs after the checks every theme icon gets
//!   (`icons::check_svg`). One Discord no longer has is left out and noted in `import.json`: the theme then draws Webox's
//!   own icon there, in the same colours, and the import does not run again for it until Discord's client changes.
//! - Sounds: the scripts' module map names them (`"./message1.mp3":"31742"`), and that module gives the file
//!   (`31742(e,t,n){... n.p+"3ed2….mp3"}`).
//! - Default avatars: the six pictures Discord shows for people without one, from the documented CDN endpoint
//!   `https://cdn.discordapp.com/embed/avatars/{0..5}.png` ("Default User Avatar", CDN Endpoints in
//!   <https://docs.discord.com/developers/reference>; Discord serves them as PNG only, 256 x 256). The theme picks one per
//!   person (`avatarFallback` in the manifest, docs/theming-engine.md).
//! - Colour schemes: the theme classes' custom properties in the style files and the gradient presets in the scripts,
//!   written as `schemes.json` (`discord_schemes.rs`). Not found: no schemes are offered, the rest of the import stands.
//! - App icons: the alternative app icons the main script lists (`iconSource`), kept as PNG pictures with their list
//!   (`discord_app_icons.rs`). Not found: the theme offers none.
//!
//! Hashed file names are never relied on. Every request goes to `https://discord.com/` (or to exactly those six avatar URLs),
//! with timeouts and size caps, and the files are only read as text or decoded; nothing from them runs. Files are written
//! only when everything needed was found.
//!
//! When it runs ([`plan`]): on every start and whenever the theme is chosen, while it is the active theme. Missing or
//! incomplete files: right away. Otherwise at most once a day a GET of `/app` compares the bundle names with the ones of the
//! last import (`import.json`), and only a change imports again. On a background thread; a failure is one log line and the
//! next start tries again.
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use super::discord_schemes as schemes;
use super::discord_app_icons as app_icons;

pub const ORIGIN: &str = "https://discord.com";
pub const APP: &str = "https://discord.com/app";

/// One icon: the file it is saved as (the theme's manifest names it), the export name of Discord's component, and the
/// signature of its shapes ([`signature`]), which finds it again when the export name changes.
pub struct Icon { pub file: &'static str, pub export: &'static str, pub sig: &'static str }

pub const ICONS: &[Icon] = &[
    Icon { file: "icons/apps.svg", export: "AppsIcon", sig: "83cb6e1c9b508ef1" },
    Icon { file: "icons/arrow-angle-left-up.svg", export: "ArrowAngleLeftUpIcon", sig: "067f049db168a301" },
    Icon { file: "icons/arrow-angle-right-up.svg", export: "ArrowAngleRightUpIcon", sig: "22c9bd0df47a968c" },
    Icon { file: "icons/arrow-large-left.svg", export: "ArrowLargeLeftIcon", sig: "e3ea070131b6269b" },
    Icon { file: "icons/arrow-large-right.svg", export: "ArrowLargeRightIcon", sig: "f9a5aa71b1a60c75" },
    Icon { file: "icons/arrow-small-down.svg", export: "ArrowSmallDownIcon", sig: "7ebf12a6e1269660" },
    Icon { file: "icons/arrow-small-left.svg", export: "ArrowSmallLeftIcon", sig: "54d722448306b1fe" },
    Icon { file: "icons/arrow-small-right.svg", export: "ArrowSmallRightIcon", sig: "9313b9698885ae01" },
    Icon { file: "icons/at.svg", export: "AtIcon", sig: "ad592a3eb411255d" },
    Icon { file: "icons/attachment.svg", export: "AttachmentIcon", sig: "878bc14fa042183c" },
    Icon { file: "icons/bell-slash.svg", export: "BellSlashIcon", sig: "76f85373492f1d8d" },
    Icon { file: "icons/bell.svg", export: "BellIcon", sig: "f3466e05a59b8b3a" },
    Icon { file: "icons/bold.svg", export: "BoldIcon", sig: "5c950b68c4b41ce9" },
    Icon { file: "icons/calendar.svg", export: "CalendarIcon", sig: "e4ca6002420ee363" },
    Icon { file: "icons/chat-plus.svg", export: "ChatPlusIcon", sig: "753d9fde7de65335" },
    Icon { file: "icons/chat.svg", export: "ChatIcon", sig: "f5bb8c59ee13c465" },
    Icon { file: "icons/checkmark-large.svg", export: "CheckmarkLargeIcon", sig: "6b654a326e2d8ef4" },
    Icon { file: "icons/chevron-small-down.svg", export: "ChevronSmallDownIcon", sig: "d2abbd0c6274191e" },
    Icon { file: "icons/chevron-small-left.svg", export: "ChevronSmallLeftIcon", sig: "81aab629a01b19c7" },
    Icon { file: "icons/chevron-small-right.svg", export: "ChevronSmallRightIcon", sig: "4fbe9d46026e6031" },
    Icon { file: "icons/chevron-small-up.svg", export: "ChevronSmallUpIcon", sig: "e153f02d63c111de" },
    Icon { file: "icons/circle-check.svg", export: "CircleCheckIcon", sig: "1b56edfed673315e" },
    Icon { file: "icons/circle-error.svg", export: "CircleErrorIcon", sig: "cd2de7803fa3d84e" },
    Icon { file: "icons/circle-information.svg", export: "CircleInformationIcon", sig: "2a671b45862f8c4e" },
    Icon { file: "icons/circle-plus.svg", export: "CirclePlusIcon", sig: "661909d2b28fed6b" },
    Icon { file: "icons/circle-question.svg", export: "CircleQuestionIcon", sig: "23af8bd1ceedb0bd" },
    Icon { file: "icons/clock.svg", export: "ClockIcon", sig: "65d3ead41a8d4af1" },
    Icon { file: "icons/clyde.svg", export: "ClydeIcon", sig: "7d565bdf2dc105b5" },
    Icon { file: "icons/copy.svg", export: "CopyIcon", sig: "57a00e6fbd6d5665" },
    Icon { file: "icons/deny.svg", export: "DenyIcon", sig: "d32c6e36ec1a93bb" },
    Icon { file: "icons/door-enter.svg", export: "DoorEnterIcon", sig: "94b8c1c626e60191" },
    Icon { file: "icons/door-exit.svg", export: "DoorExitIcon", sig: "30c859cb22adbe2d" },
    Icon { file: "icons/download.svg", export: "DownloadIcon", sig: "2d52d693d0c9447f" },
    Icon { file: "icons/emoji-slightly-smiling-face.svg", export: "EmojiSlightlySmilingFaceIcon", sig: "d728299324ab9b35" },
    Icon { file: "icons/envelope.svg", export: "EnvelopeIcon", sig: "c6a76e2ff2653560" },
    Icon { file: "icons/eye-slash.svg", export: "EyeSlashIcon", sig: "f9e8639cd73548c4" },
    Icon { file: "icons/eye.svg", export: "EyeIcon", sig: "dd04aebaeb6a3744" },
    Icon { file: "icons/filters-horizontal.svg", export: "FiltersHorizontalIcon", sig: "0b7a1f121b32ad32" },
    Icon { file: "icons/flag.svg", export: "FlagIcon", sig: "bb95ad08e7a1fe7c" },
    Icon { file: "icons/folder.svg", export: "FolderIcon", sig: "c1dbeed6dd144f1d" },
    Icon { file: "icons/food.svg", export: "FoodIcon", sig: "3d17c54a6838a6c1" },
    Icon { file: "icons/friends.svg", export: "FriendsIcon", sig: "4bbdd43d966c653a" },
    Icon { file: "icons/fullscreen-enter.svg", export: "FullscreenEnterIcon", sig: "70a2289ce6d4b4e9" },
    Icon { file: "icons/fullscreen-exit.svg", export: "FullscreenExitIcon", sig: "910db57a2c020168" },
    Icon { file: "icons/gif.svg", export: "GifIcon", sig: "c0d2f34acaebde72" },
    Icon { file: "icons/group-plus.svg", export: "GroupPlusIcon", sig: "7030a7f99032915a" },
    Icon { file: "icons/group.svg", export: "GroupIcon", sig: "33342d98510f3a1f" },
    Icon { file: "icons/headphones.svg", export: "HeadphonesIcon", sig: "13b17889bfb9ae4d" },
    Icon { file: "icons/id.svg", export: "IdIcon", sig: "39881b75b768583e" },
    Icon { file: "icons/image.svg", export: "ImageIcon", sig: "2b35c172082b1f7d" },
    Icon { file: "icons/inbox.svg", export: "InboxIcon", sig: "46e7c46ca5f025bc" },
    Icon { file: "icons/italic.svg", export: "ItalicIcon", sig: "a428fbc4b1804e92" },
    Icon { file: "icons/link.svg", export: "LinkIcon", sig: "f7571b3edf449474" },
    Icon { file: "icons/lock.svg", export: "LockIcon", sig: "2889e76ab7399ecf" },
    Icon { file: "icons/magnifying-glass.svg", export: "MagnifyingGlassIcon", sig: "a661dba11d58ec13" },
    Icon { file: "icons/maximize.svg", export: "MaximizeIcon", sig: "e8c27c3ed8fd0d53" },
    Icon { file: "icons/microphone-slash.svg", export: "MicrophoneSlashIcon", sig: "c463152102ed2f86" },
    Icon { file: "icons/microphone.svg", export: "MicrophoneIcon", sig: "b3851d860a163287" },
    Icon { file: "icons/minimize.svg", export: "MinimizeIcon", sig: "dc487b398a4e6929" },
    Icon { file: "icons/minus.svg", export: "MinusIcon", sig: "fd8d6d903aa5c057" },
    Icon { file: "icons/mobile-phone.svg", export: "MobilePhoneIcon", sig: "5731200a79627d81" },
    Icon { file: "icons/more-horizontal.svg", export: "MoreHorizontalIcon", sig: "7ef13e88856cb690" },
    Icon { file: "icons/music.svg", export: "MusicIcon", sig: "11b67150269d9fcf" },
    Icon { file: "icons/nature.svg", export: "NatureIcon", sig: "9102498129f91dd3" },
    Icon { file: "icons/paint-palette.svg", export: "PaintPaletteIcon", sig: "a2a4fd5bf1939676" },
    Icon { file: "icons/paper.svg", export: "PaperIcon", sig: "24ba1aa407d5f913" },
    Icon { file: "icons/pause.svg", export: "PauseIcon", sig: "fd7613d6c5a853aa" },
    Icon { file: "icons/pencil.svg", export: "PencilIcon", sig: "6fb33f317e9d5cbd" },
    Icon { file: "icons/phone-call.svg", export: "PhoneCallIcon", sig: "589b6c6ac5ed1e36" },
    Icon { file: "icons/pin.svg", export: "PinIcon", sig: "a9d939f7d4ce1c2d" },
    Icon { file: "icons/play.svg", export: "PlayIcon", sig: "8248f376985fe3a3" },
    Icon { file: "icons/plus-large.svg", export: "PlusLargeIcon", sig: "de9a8154fdec49e6" },
    Icon { file: "icons/quote.svg", export: "QuoteIcon", sig: "fa99f140f9b1ecd0" },
    Icon { file: "icons/reaction.svg", export: "ReactionIcon", sig: "d728299324ab9b35" },
    Icon { file: "icons/refresh.svg", export: "RefreshIcon", sig: "1b3ad93a2f8bbf67" },
    Icon { file: "icons/save.svg", export: "SaveIcon", sig: "e19cb70bae778c6b" },
    Icon { file: "icons/screen-arrow.svg", export: "ScreenArrowIcon", sig: "b0c37554bb81461c" },
    Icon { file: "icons/send-message.svg", export: "SendMessageIcon", sig: "e78ce9340e3a49e1" },
    Icon { file: "icons/server.svg", export: "ServerIcon", sig: "ed47af25fe75827c" },
    Icon { file: "icons/settings.svg", export: "SettingsIcon", sig: "b7fd078cb3dc556e" },
    Icon { file: "icons/sparkles.svg", export: "SparklesIcon", sig: "5009a51954fa977b" },
    Icon { file: "icons/star-outline.svg", export: "StarOutlineIcon", sig: "5167844c04e4914f" },
    Icon { file: "icons/star.svg", export: "StarIcon", sig: "65758a6c30d6d43a" },
    Icon { file: "icons/strikethrough.svg", export: "StrikethroughIcon", sig: "5f8d7f2ee29e1ba0" },
    Icon { file: "icons/text.svg", export: "TextIcon", sig: "282a8d2d75d37abe" },
    Icon { file: "icons/trash.svg", export: "TrashIcon", sig: "6b6e3dee3ced19dd" },
    Icon { file: "icons/underline.svg", export: "UnderlineIcon", sig: "97699e45f9de73b3" },
    Icon { file: "icons/user-circle.svg", export: "UserCircleIcon", sig: "05997a82645973d0" },
    Icon { file: "icons/user.svg", export: "UserIcon", sig: "4d7f6ab7cc156de8" },
    Icon { file: "icons/video-slash.svg", export: "VideoSlashIcon", sig: "4a093ea84a1921dc" },
    Icon { file: "icons/video.svg", export: "VideoIcon", sig: "baa41d15999eab85" },
    Icon { file: "icons/voice-normal.svg", export: "VoiceNormalIcon", sig: "1cf2e74e8b4a1c14" },
    Icon { file: "icons/voice-x.svg", export: "VoiceXIcon", sig: "a838ef4cf84e736f" },
    Icon { file: "icons/warning.svg", export: "WarningIcon", sig: "881e7743fd9fb1db" },
    Icon { file: "icons/waveform.svg", export: "WaveformIcon", sig: "7e84631c75d66a73" },
    Icon { file: "icons/window-launch.svg", export: "WindowLaunchIcon", sig: "99b235d0b1f08dab" },
    Icon { file: "icons/wrench.svg", export: "WrenchIcon", sig: "65a2d318261de73f" },
    Icon { file: "icons/x-small.svg", export: "XSmallIcon", sig: "a94d827506b04063" },
];
/// The Discord logo (the server bar's home icon can use it).
pub const LOGO: &str = "icons/clyde.svg";

/// gg sans weights and the files they are saved as.
pub const FONTS: &[(u16, &str)] = &[(400, "fonts/gg-sans-400.ttf"), (500, "fonts/gg-sans-500.ttf"), (600, "fonts/gg-sans-600.ttf"), (700, "fonts/gg-sans-700.ttf")];
pub const FAMILY: &str = "gg sans";

/// Sounds by the name in Discord's module map; saved as `sounds/<name>.mp3`.
pub const SOUNDS: &[&str] = &["message1", "call_ringing", "call_calling", "user_join", "user_leave", "disconnect", "mute", "unmute", "reconnect"];
pub fn sound_file(name: &str) -> String { format!("sounds/{name}.mp3") }

/// Discord's CDN, for the default avatars only.
pub const AVATAR_CDN: &str = "https://cdn.discordapp.com";
/// How many default avatars Discord has (blurple, grey, green, yellow, red, pink).
pub const AVATARS: usize = 6;
/// Default avatar `i` on Discord's CDN.
pub fn avatar_url(i: usize) -> String { format!("{AVATAR_CDN}/embed/avatars/{i}.png") }
/// The file default avatar `i` is saved as (the theme's manifest names it).
pub fn avatar_file(i: usize) -> String { format!("avatars/{i}.png") }

/// Caps: the page, a style file, a script, a font, a sound, everything together, and the number of files read.
const PAGE_MAX: usize = 4 << 20;
const CSS_MAX: usize = 4 << 20;
const JS_MAX: usize = 48 << 20;
const WOFF2_MAX: usize = 4 << 20;
const TTF_MAX: usize = 8 << 20;
const SOUND_MAX: usize = 2 << 20;
const AVATAR_MAX: usize = 256 << 10;
const TOTAL_MAX: usize = 160 << 20;
const FILES_MAX: usize = 1500;
/// The record of the last import, next to the files.
pub const STAMP: &str = "import.json";
/// How often the bundle names are compared with discord.com's.
pub const CHECK_EVERY_MS: i64 = 24 * 3600 * 1000;

// ---- finding things in Discord's files ----

fn asset_path(p: &str) -> bool {
    p.strip_prefix("/assets/").is_some_and(|n| !n.is_empty() && n.len() <= 128 && !n.starts_with('.') && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_'))
}

/// A URL found in Discord's files, resolved against its origin: only `/assets/...` paths (relative or absolute).
pub fn resolve(u: &str) -> Option<String> {
    let p = u.strip_prefix(ORIGIN).unwrap_or(u);
    asset_path(p).then(|| format!("{ORIGIN}{p}"))
}

/// Whether `url` is a plain https URL on Discord's origin, or one of the default avatars on its CDN (exactly).
pub fn allowed(url: &str) -> bool {
    url.strip_prefix(ORIGIN).is_some_and(|p| p.starts_with('/') && !p.contains(['\\', '@', ' ', '#']) && !p.contains("//"))
        || (0..AVATARS).any(|i| url == avatar_url(i))
}

/// Whether `b` is a usable default avatar: a PNG that decodes to a square picture of 32 to 1024 pixels.
pub fn avatar_ok(b: &[u8]) -> bool {
    if !b.starts_with(b"\x89PNG\r\n\x1a\n") { return false }
    let Ok(r) = image::ImageReader::with_format(std::io::Cursor::new(b), image::ImageFormat::Png).into_dimensions() else { return false };
    r.0 == r.1 && (32..=1024).contains(&r.0) && image::load_from_memory_with_format(b, image::ImageFormat::Png).is_ok()
}

fn tag_attrs<'a>(html: &'a str, tag: &str, attr: &str) -> Vec<&'a str> {
    let (open, key) = (format!("<{tag}"), format!(" {attr}=\""));
    let mut out = vec![];
    let mut rest = html;
    while let Some(i) = rest.find(&open) {
        let t = &rest[i..];
        let end = t.find('>').unwrap_or(t.len());
        if let Some(j) = t[..end].find(&key) {
            let v = &t[j + key.len()..end];
            if let Some(k) = v.find('"') { out.push(&v[..k]); }
        }
        rest = &t[end.max(1)..];
    }
    out
}

/// The script and style files the page loads, each once; the main bundle (`web.<hash>.js`) first.
pub fn asset_urls(html: &str) -> (Vec<String>, Vec<String>) {
    let mut js: Vec<String> = vec![];
    for u in tag_attrs(html, "script", "src").into_iter().filter(|u| u.ends_with(".js")).filter_map(resolve) { if !js.contains(&u) { js.push(u) } }
    js.sort_by_key(|u| !u.rsplit('/').next().unwrap_or("").starts_with("web."));
    let mut css: Vec<String> = vec![];
    for u in tag_attrs(html, "link", "href").into_iter().filter(|u| u.ends_with(".css")).filter_map(resolve) { if !css.contains(&u) { css.push(u) } }
    (js, css)
}

/// What identifies a version of Discord's client: a hash of its bundle names.
pub fn fingerprint(html: &str) -> String {
    let (mut js, mut css) = asset_urls(html);
    js.sort();
    css.sort();
    hex16(js.join("|") + "#" + &css.join("|"))
}

fn hex16(s: String) -> String { Sha256::digest(s.as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect() }

/// The upright gg sans faces of a style file: (weight, WOFF2 URL).
pub fn font_faces(css: &str) -> Vec<(u16, String)> {
    let mut out = vec![];
    let mut rest = css;
    while let Some(i) = rest.find("@font-face") {
        let t = &rest[i..];
        let Some(open) = t.find('{') else { break };
        let Some(close) = t[open..].find('}') else { break };
        let body = &t[open + 1..open + close];
        rest = &t[open + close..];
        let (mut family, mut style, mut weight, mut src) = (None, "normal".to_string(), None, None);
        for decl in body.split(';') {
            let Some((k, v)) = decl.split_once(':') else { continue };
            let v = v.trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "font-family" => family = Some(v.trim_matches(['"', '\'']).trim().to_ascii_lowercase()),
                "font-style" => style = v.to_ascii_lowercase(),
                "font-weight" => weight = v.parse::<u16>().ok(),
                "src" => src = v.split("url(").skip(1).find_map(|part| {
                    let u = part.split(')').next()?.trim().trim_matches(['"', '\'']);
                    u.ends_with(".woff2").then(|| resolve(u)).flatten()
                }),
                _ => {}
            }
        }
        if let (Some(f), "normal", Some(w), Some(u)) = (family, style.as_str(), weight, src) {
            if f == FAMILY && !out.iter().any(|x: &(u16, String)| x.0 == w) { out.push((w, u)) }
        }
    }
    out
}

fn ident(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' || b == b'$' }

/// The SVG of the icon component exported as `export` (`MicrophoneIcon`), if the script has it.
pub fn icon(js: &str, export: &str) -> Option<String> {
    let key = format!("{export}:function(");
    let mut from = 0;
    while let Some(i) = js[from..].find(&key) {
        let at = from + i;
        // a whole name, not the tail of a longer one (`MagnifyingGlassIcon` in `ChannelListMagnifyingGlassIcon`)
        if at == 0 || !ident(js.as_bytes()[at - 1]) { if let Some(svg) = svg_of(component(&js[at..])) { return Some(svg) } }
        from = at + key.len();
    }
    None
}

/// Every icon component of a script: (export name, SVG).
pub fn icons(js: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let key = "Icon:function(";
    let mut from = 0;
    while let Some(i) = js[from..].find(key) {
        let at = from + i;
        let start = js[..at].bytes().rposition(|b| !ident(b)).map_or(0, |p| p + 1);
        let name = &js[start..at + 4];
        if name.starts_with(|c: char| c.is_ascii_uppercase()) { if let Some(svg) = svg_of(component(&js[at..])) { out.push((name.to_string(), svg)) } }
        from = at + key.len();
    }
    out
}

fn component(s: &str) -> &str {
    let mut end = s.len().min(16 << 10);
    while !s.is_char_boundary(end) { end -= 1 }
    let s = &s[..end];
    s.find("}})").map_or(s, |e| &s[..e + 3])
}

/// The shapes a component draws, as a 24 x 24 SVG in `currentColor`. Shapes in a colour that defaults to "transparent"
/// (Discord's secondary colours) are left out: Webox draws an icon in one colour.
pub fn svg_of(body: &str) -> Option<String> {
    let view_box = between(body, "viewBox:\"", "\"").unwrap_or("0 0 24 24");
    if !view_box.bytes().all(|b| b.is_ascii_digit() || b == b' ' || b == b'.' || b == b'-') { return None }
    let transparent: Vec<&str> = body.match_indices("=\"transparent\"").filter_map(|(i, _)| {
        let head = &body[..i];
        let s = head.bytes().rposition(|b| !ident(b)).map_or(0, |p| p + 1);
        head[..s].ends_with(':').then_some(&head[s..])
    }).collect();
    let mut parts = String::new();
    let mut rest = body;
    while let Some(i) = rest.find("(\"") {
        let t = &rest[i + 2..];
        rest = t;
        let Some(q) = t.find('"') else { break };
        let tag = &t[..q];
        if !["path", "circle", "rect", "ellipse", "polygon"].contains(&tag) { continue }
        let Some(a) = t[q..].strip_prefix("\",{") else { continue };
        let Some(close) = a.find("})") else { continue };
        let attrs = &a[..close];
        if attrs.contains('{') { continue }
        if let Some(el) = element(tag, attrs, &transparent) { parts.push_str(&el) }
    }
    (!parts.is_empty()).then(|| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" fill=\"none\" viewBox=\"{view_box}\">{parts}</svg>\n"))
}

fn between<'a>(s: &'a str, a: &str, b: &str) -> Option<&'a str> {
    let i = s.find(a)? + a.len();
    let j = s[i..].find(b)?;
    Some(&s[i..i + j])
}

fn element(tag: &str, attrs: &str, transparent: &[&str]) -> Option<String> {
    let mut out: Vec<String> = vec![];
    for (k, v) in props(attrs) {
        let k = k.trim_matches('"');
        let quoted = v.len() >= 2 && v.starts_with('"') && v.ends_with('"') && !v[1..v.len() - 1].contains('"');
        let text = if quoted { Some(&v[1..v.len() - 1]) } else if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-') { Some(v) } else { None };
        if k == "fill" {
            let keep = matches!(text, Some("none" | "transparent"));
            if !keep && transparent.iter().any(|t| refers_to(v, t)) { return None }
            out.push(format!("fill=\"{}\"", if keep { text.unwrap_or_default() } else { "currentColor" }));
            continue;
        }
        let Some(text) = text else { continue };
        if k == "className" || text.contains(['<', '>', '&']) { continue }
        let name = match k {
            "fillRule" => "fill-rule", "clipRule" => "clip-rule", "strokeWidth" => "stroke-width",
            "strokeLinecap" => "stroke-linecap", "strokeLinejoin" => "stroke-linejoin",
            "d" | "cx" | "cy" | "r" | "rx" | "ry" | "x" | "y" | "width" | "height" | "points" | "transform" => k,
            _ => continue,
        };
        out.push(format!("{name}=\"{text}\""));
    }
    if !out.iter().any(|o| o.starts_with("fill=")) { out.push("fill=\"currentColor\"".into()) }
    Some(format!("<{tag} {}/>", out.join(" ")))
}

fn refers_to(expr: &str, var: &str) -> bool {
    expr.match_indices(var).any(|(i, _)| {
        !i.checked_sub(1).and_then(|j| expr.as_bytes().get(j)).is_some_and(|b| ident(*b)) && !expr.as_bytes().get(i + var.len()).is_some_and(|b| ident(*b))
    })
}

fn props(s: &str) -> Vec<(&str, &str)> {
    let mut out = vec![];
    let (mut start, mut quote) = (0, false);
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'"' => quote = !quote,
            b',' if !quote => { if let Some(j) = s[start..i].find(':') { out.push((s[start..start + j].trim(), s[start + j + 1..i].trim())) } start = i + 1 }
            _ => {}
        }
    }
    if let Some(j) = s[start..].find(':') { out.push((s[start..start + j].trim(), s[start + j + 1..].trim())) }
    out
}

/// The signature of an icon's shapes: the first 16 hex digits of the SHA-256 of its path data, joined by `|`.
pub fn signature(svg: &str) -> String {
    let ds: Vec<&str> = svg.match_indices(" d=\"").filter_map(|(i, m)| { let v = &svg[i + m.len()..]; v.find('"').map(|e| &v[..e]) }).collect();
    hex16(ds.join("|"))
}

/// Whether an extracted icon passes the checks every theme icon gets ([`crate::icons::check_svg`]: size, no scripts or
/// outside references, draws something). One that does not is left out, like one not found.
pub fn usable(svg: &str) -> bool { crate::icons::check_svg(svg.as_bytes()).is_ok() }

/// The URL of sound `name` (`message1`): its module id from the module map, then the file that module exports.
pub fn sound_url(js: &str, name: &str) -> Option<String> {
    let key = format!("\"./{name}.mp3\":");
    let i = js.find(&key)? + key.len();
    let id: String = js[i..].trim_start_matches('"').bytes().take_while(u8::is_ascii_digit).map(char::from).collect();
    if id.is_empty() { return None }
    let def = format!("{id}(e,t,n){{");
    let mut from = 0;
    while let Some(k) = js[from..].find(&def) {
        let at = from + k;
        if at == 0 || !ident(js.as_bytes()[at - 1]) {
            let body = &js[at..(at + 200).min(js.len())];
            let file = between(body, "n.p+\"", "\"")?;
            return file.ends_with(".mp3").then(|| resolve(&format!("/assets/{file}"))).flatten();
        }
        from = at + def.len();
    }
    None
}

// ---- downloading ----

/// Downloads a URL on Discord's origin into memory, at most `max` bytes; stops when `cancel` is set.
pub trait Fetch: Sync { fn get(&self, url: &str, max: usize, cancel: &AtomicBool) -> Result<Vec<u8>, String>; }

/// Over the network: Webox's trust store and proxy, no cookies (ureq keeps none), no redirects, https only, timeouts.
/// One agent for discord.com, one for the avatars on its CDN (each with the proxy for its host).
pub struct Net(ureq::Agent, ureq::Agent);
impl Net {
    pub fn new() -> Net {
        let agent = |origin: &str| crate::cloud::tls::agent_for(origin).timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(30))
            .timeout_write(Duration::from_secs(15)).redirects(0).https_only(true).user_agent(concat!("Webox/", env!("CARGO_PKG_VERSION"))).build();
        Net(agent(ORIGIN), agent(AVATAR_CDN))
    }
}
impl Fetch for Net {
    fn get(&self, url: &str, max: usize, cancel: &AtomicBool) -> Result<Vec<u8>, String> {
        if !allowed(url) { return Err("only https://discord.com/ and Discord's default avatars are allowed".into()) }
        let agent = if url.starts_with(ORIGIN) { &self.0 } else { &self.1 };
        let r = agent.get(url).call().map_err(|e| match e { ureq::Error::Status(c, _) => format!("HTTP {c}"), e => e.to_string() })?;
        if r.status() != 200 { return Err(format!("HTTP {}", r.status())) }
        if r.header("content-length").and_then(|v| v.parse::<usize>().ok()).is_some_and(|n| n > max) { return Err(format!("larger than {} MB", (max >> 20).max(1))) }
        let (mut body, mut buf) = (vec![], vec![0u8; 64 << 10]);
        let mut rd = r.into_reader().take(max as u64 + 1);
        loop {
            if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()) }
            let n = rd.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 { break }
            body.extend_from_slice(&buf[..n]);
        }
        if body.len() > max { return Err(format!("larger than {} MB", (max >> 20).max(1))) }
        Ok(body)
    }
}

// ---- the import ----

/// What an import wrote, and what it could not find (export or sound names, avatar files).
#[derive(Debug, PartialEq)]
pub struct Outcome { pub fonts: usize, pub icons: usize, pub sounds: usize, pub avatars: usize, pub missing: Vec<String> }

/// Why an import stopped. `Changed`: Discord's client no longer looks the way the importer expects.
#[derive(Debug, PartialEq)]
pub enum Fail { Cancelled, Net(String), Changed(String), Write(String) }
impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Fail::Cancelled => write!(f, "cancelled"),
            Fail::Net(e) => write!(f, "download failed: {e}"),
            Fail::Changed(what) => write!(f, "couldn't find {what}; Discord changed its web client and the importer needs an update"),
            Fail::Write(e) => write!(f, "couldn't save: {e}"),
        }
    }
}

struct Budget { bytes: AtomicUsize, files: AtomicUsize }
impl Budget {
    fn take(&self, n: usize) -> Result<(), Fail> {
        let files = self.files.fetch_add(1, Ordering::Relaxed) + 1;
        let bytes = self.bytes.fetch_add(n, Ordering::Relaxed) + n;
        if bytes > TOTAL_MAX || files > FILES_MAX { return Err(Fail::Net(format!("more than {} MB or {FILES_MAX} files", TOTAL_MAX >> 20))) }
        Ok(())
    }
}

fn text(b: Vec<u8>) -> String { String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()) }

/// Imports into `dir`. `html`: the page if the caller has it already.
pub fn run(f: &dyn Fetch, dir: &Path, html: Option<String>, cancel: &AtomicBool) -> Result<Outcome, Fail> {
    let budget = Budget { bytes: AtomicUsize::new(0), files: AtomicUsize::new(0) };
    let check = || if cancel.load(Ordering::Relaxed) { Err(Fail::Cancelled) } else { Ok(()) };
    let html = match html { Some(h) => h, None => text(f.get(APP, PAGE_MAX, cancel).map_err(|e| Fail::Net(format!("{APP}: {e}")))?) };
    let (js, css) = asset_urls(&html);
    if js.is_empty() || css.is_empty() { return Err(Fail::Changed("the script and style files on discord.com/app".into())) }

    check()?;
    let (faces, css_vars) = find_faces(f, &css, cancel, &budget)?;
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    for (w, file) in FONTS {
        check()?;
        let Some((_, url)) = faces.iter().find(|x| x.0 == *w) else { return Err(Fail::Changed(format!("the gg sans font, weight {w}"))) };
        let woff2 = f.get(url, WOFF2_MAX, cancel).map_err(|e| Fail::Net(format!("{url}: {e}")))?;
        budget.take(woff2.len())?;
        let ttf = wuff::decompress_woff2(&woff2).map_err(|e| Fail::Changed(format!("a readable gg sans font, weight {w} ({e:?})")))?;
        if ttf.len() > TTF_MAX || !matches!(ttf.get(..4), Some([0, 1, 0, 0] | b"OTTO" | b"true")) { return Err(Fail::Changed(format!("a readable gg sans font, weight {w}"))) }
        files.push((file.to_string(), ttf));
    }

    // Icons, sounds and the gradient themes: the main bundle first, then the other scripts, until everything is found.
    let mut icon_svgs: Vec<Option<String>> = vec![None; ICONS.len()];
    let mut sound_urls: Vec<Option<String>> = vec![None; SOUNDS.len()];
    let (mut grad_tokens, mut presets) = (std::collections::BTreeMap::new(), vec![]);
    let mut app_list: Vec<(String, String)> = vec![];
    for url in &js {
        if icon_svgs.iter().all(Option::is_some) && sound_urls.iter().all(Option::is_some) && !presets.is_empty() && !app_list.is_empty() { break }
        check()?;
        let src = text(f.get(url, JS_MAX, cancel).map_err(|e| Fail::Net(format!("{url}: {e}")))?);
        budget.take(src.len())?;
        if src.contains("Icon:function(") {
            for (i, ic) in ICONS.iter().enumerate() { if icon_svgs[i].is_none() { icon_svgs[i] = icon(&src, ic.export).filter(|s| usable(s)) } }
            if icon_svgs.iter().any(Option::is_none) {
                for (_, svg) in icons(&src) {
                    let sig = signature(&svg);
                    if let Some(i) = ICONS.iter().position(|ic| ic.sig == sig) { if icon_svgs[i].is_none() && usable(&svg) { icon_svgs[i] = Some(svg) } }
                }
            }
        }
        if src.contains("BG_GRADIENT_") { schemes::gradient_tokens(&src, &mut grad_tokens); }
        if presets.is_empty() && src.contains("BACKGROUND_GRADIENT_PRESET") { presets = schemes::presets(&src, &grad_tokens); }
        if app_list.is_empty() && src.contains("iconSource:\"") { app_list = app_icons::find(&src); }
        if src.contains(".mp3\":") {
            for (i, s) in SOUNDS.iter().enumerate() { if sound_urls[i].is_none() { sound_urls[i] = sound_url(&src, s) } }
        }
    }
    if icon_svgs.iter().all(Option::is_none) { return Err(Fail::Changed("Discord's icons".into())) }
    let mut missing: Vec<String> = ICONS.iter().zip(&icon_svgs).filter(|(_, s)| s.is_none()).map(|(i, _)| i.export.to_string()).collect();
    let mut sounds = 0;
    for (name, url) in SOUNDS.iter().zip(&sound_urls) {
        check()?;
        let Some(url) = url else { missing.push(format!("{name}.mp3")); continue };
        let b = f.get(url, SOUND_MAX, cancel).map_err(|e| Fail::Net(format!("{url}: {e}")))?;
        budget.take(b.len())?;
        if crate::media::sounds::decode_theme_sound(b.clone(), Some("mp3")).is_err() { missing.push(format!("{name}.mp3")); continue }
        files.push((sound_file(name), b));
        sounds += 1;
    }
    // The default avatars: one that cannot be fetched or is not a square PNG is left out (the theme then shows initials).
    let mut avatars = 0;
    for i in 0..AVATARS {
        check()?;
        let url = avatar_url(i);
        match f.get(&url, AVATAR_MAX, cancel) {
            Ok(b) if avatar_ok(&b) => { budget.take(b.len())?; files.push((avatar_file(i), b)); avatars += 1 }
            Ok(_) => missing.push(avatar_file(i)),
            Err(e) if e == "cancelled" => return Err(Fail::Cancelled),
            Err(_) => missing.push(avatar_file(i)),
        }
    }
    // The app icons (extras/themes/discord_app_icons.rs): each picture that decodes to a square one; none: the list is missing.
    let mut app_kept: Vec<String> = vec![];
    for (id, url) in &app_list {
        check()?;
        match f.get(url, app_icons::PICTURE_MAX, cancel) {
            Ok(b) => { budget.take(b.len())?; if let Some(png) = app_icons::picture(&b) { files.push((app_icons::file_of(id), png)); app_kept.push(id.clone()) } }
            Err(e) if e == "cancelled" => return Err(Fail::Cancelled),
            Err(_) => {}
        }
    }
    if app_kept.is_empty() { missing.push(app_icons::FILE.to_string()) } else { files.push((app_icons::FILE.to_string(), app_icons::to_json(&app_kept).to_string().into_bytes())) }
    // The colour schemes (extras/themes/discord_schemes.rs): what was found of them, or nothing.
    let scheme_json = schemes::to_json(&css_vars, &presets);
    match &scheme_json { Some(j) => files.push((schemes::FILE.to_string(), j.to_string().into_bytes())), None => missing.push(schemes::FILE.to_string()) }
    let icons_n = icon_svgs.iter().filter(|s| s.is_some()).count();
    files.extend(ICONS.iter().zip(icon_svgs).filter_map(|(ic, s)| Some((ic.file.to_string(), s?.into_bytes()))));

    check()?;
    app_icons::clear(dir); // an earlier import's pictures: only this one's stay
    for (file, bytes) in &files { write(dir, file, bytes)? }
    // What is not found any more must not stay behind from an earlier import.
    for ic in ICONS.iter().filter(|ic| missing.contains(&ic.export.to_string())) { let _ = std::fs::remove_file(dir.join(ic.file)); }
    for s in SOUNDS.iter().filter(|s| missing.contains(&format!("{s}.mp3"))) { let _ = std::fs::remove_file(dir.join(sound_file(s))); }
    for a in (0..AVATARS).map(avatar_file).filter(|a| missing.contains(a)) { let _ = std::fs::remove_file(dir.join(a)); }
    if scheme_json.is_none() { let _ = std::fs::remove_file(dir.join(schemes::FILE)); }
    if app_kept.is_empty() { let _ = std::fs::remove_file(dir.join(app_icons::FILE)); }
    Ok(Outcome { fonts: FONTS.len(), icons: icons_n, sounds, avatars, missing })
}

/// The style files, four at a time, until the gg sans faces and the colour schemes' variables are found: (faces, variables).
fn find_faces(f: &dyn Fetch, css: &[String], cancel: &AtomicBool, budget: &Budget) -> Result<(Vec<(u16, String)>, schemes::CssVars), Fail> {
    let next = AtomicUsize::new(0);
    let faces: Mutex<Vec<(u16, String)>> = Mutex::new(vec![]);
    let vars: Mutex<schemes::CssVars> = Mutex::new(Default::default());
    let error: Mutex<Option<Fail>> = Mutex::new(None);
    let fonts = || FONTS.iter().all(|(w, _)| faces.lock().is_ok_and(|l| l.iter().any(|x| x.0 == *w)));
    let done = || fonts() && vars.lock().is_ok_and(|v| v.complete());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| loop {
                if done() || cancel.load(Ordering::Relaxed) || error.lock().is_ok_and(|e| e.is_some()) { return }
                let Some(url) = css.get(next.fetch_add(1, Ordering::Relaxed)) else { return };
                match f.get(url, CSS_MAX, cancel).map_err(|e| Fail::Net(format!("{url}: {e}"))).and_then(|b| budget.take(b.len()).map(|_| b)) {
                    Ok(b) => {
                        let s = text(b);
                        if let Ok(mut list) = faces.lock() { for x in font_faces(&s) { if !list.iter().any(|y| y.0 == x.0) { list.push(x) } } }
                        if s.contains(".theme-") || s.contains(":root") { if let Ok(mut v) = vars.lock() { v.add(&s) } }
                    }
                    Err(e) => { if let Ok(mut g) = error.lock() { g.get_or_insert(e); } return }
                }
            });
        }
    });
    if cancel.load(Ordering::Relaxed) { return Err(Fail::Cancelled) }
    if let Some(e) = error.into_inner().ok().flatten() { if !fonts() { return Err(e) } }
    Ok((faces.into_inner().unwrap_or_default(), vars.into_inner().unwrap_or_default()))
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) -> Result<(), Fail> {
    let p = dir.join(rel);
    let e = |e: std::io::Error| Fail::Write(format!("{}: {e}", p.display()));
    if let Some(parent) = p.parent() { std::fs::create_dir_all(parent).map_err(e)?; }
    let tmp = p.with_extension("part");
    std::fs::write(&tmp, bytes).map_err(e)?;
    std::fs::rename(&tmp, &p).map_err(|x| { let _ = std::fs::remove_file(&tmp); e(x) })
}

/// Every file an import writes, relative to the folder.
pub fn all_files() -> Vec<String> {
    FONTS.iter().map(|f| f.1.to_string()).chain(ICONS.iter().map(|i| i.file.to_string())).chain(SOUNDS.iter().map(|s| sound_file(s))).chain((0..AVATARS).map(avatar_file))
        .chain([schemes::FILE.to_string(), app_icons::FILE.to_string()]).collect()
}

/// Removes the imported files and the record (and the folders the import made, when empty). Returns how many were removed.
pub fn remove(dir: &Path) -> usize {
    let n = all_files().iter().filter(|f| std::fs::remove_file(dir.join(f)).is_ok()).count() + app_icons::clear(dir);
    let _ = std::fs::remove_file(dir.join(STAMP));
    for sub in ["fonts", "icons", "sounds", "avatars"] { let _ = std::fs::remove_dir(dir.join(sub)); }
    n
}

// ---- when to run ----

/// The record of the last import: when, which client version (bundle fingerprint), when it was last compared, and the
/// icons (export names) that client did not have. `missing` is `None` in a record from before Webox noted them: then every
/// icon counts as wanted, so an older import runs once more and picks up the icons added since.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stamp { pub imported_ms: i64, pub fingerprint: String, pub checked_ms: i64, pub missing: Option<Vec<String>> }
impl Stamp {
    pub fn read(dir: &Path) -> Option<Stamp> {
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join(STAMP)).ok()?).ok()?;
        let missing = v["missing_icons"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
        Some(Stamp { imported_ms: v["imported_ms"].as_i64()?, fingerprint: v["fingerprint"].as_str()?.to_string(), checked_ms: v["checked_ms"].as_i64().unwrap_or(0), missing })
    }
    pub fn write(&self, dir: &Path) {
        let mut v = serde_json::json!({ "imported_ms": self.imported_ms, "fingerprint": self.fingerprint, "checked_ms": self.checked_ms });
        if let Some(m) = &self.missing { v["missing_icons"] = serde_json::json!(m); }
        let _ = std::fs::create_dir_all(dir);
        let _ = write(dir, STAMP, v.to_string().as_bytes());
    }
}

/// Whether the fonts, icons and default avatars the theme needs are all there (sounds Discord may stop shipping do not
/// count). An icon the last import did not find in Discord's client is not needed: the theme draws Webox's own icon in its
/// place, and the next import (when the daily check sees a new client) looks for it again, so an icon Discord renamed never
/// makes every start import again. An import from before the avatars existed is incomplete, so it runs again once.
pub fn complete(dir: &Path) -> bool {
    let Some(stamp) = Stamp::read(dir) else { return false };
    let gone = |name: &str| stamp.missing.as_ref().is_some_and(|m| m.iter().any(|x| x == name));
    FONTS.iter().map(|f| f.1.to_string()).chain(ICONS.iter().filter(|i| !gone(i.export)).map(|i| i.file.to_string())).chain((0..AVATARS).map(avatar_file))
        .chain([schemes::FILE, app_icons::FILE].into_iter().filter(|f| !gone(f)).map(String::from))
        .all(|f| dir.join(f).is_file())
}

/// What to do now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plan { Import, Check, Nothing }
pub fn plan(dir: &Path, now_ms: i64) -> Plan {
    if !complete(dir) { return Plan::Import }
    match Stamp::read(dir) { Some(s) if now_ms - s.checked_ms.max(s.imported_ms) < CHECK_EVERY_MS => Plan::Nothing, _ => Plan::Check }
}

/// What a background run did.
#[derive(Debug, PartialEq)]
pub enum Done { Imported(Outcome), Unchanged, Failed(String) }

/// Runs [`plan`] with `f`: imports, or compares the bundle names and imports only when they changed. Records the result.
pub fn update(f: &dyn Fetch, dir: &Path, force: bool, now_ms: i64, cancel: &AtomicBool) -> Done {
    let p = if force { Plan::Import } else { plan(dir, now_ms) };
    if p == Plan::Nothing { return Done::Unchanged }
    let html = match f.get(APP, PAGE_MAX, cancel) { Ok(b) => text(b), Err(e) => return Done::Failed(format!("{APP}: {e}")) };
    let fp = fingerprint(&html);
    if p == Plan::Check {
        if let Some(mut s) = Stamp::read(dir).filter(|s| s.fingerprint == fp) { s.checked_ms = now_ms; s.write(dir); return Done::Unchanged }
    }
    match run(f, dir, Some(html), cancel) {
        Ok(o) => {
            let missing = ICONS.iter().map(|i| i.export).chain([schemes::FILE, app_icons::FILE]).filter(|n| o.missing.iter().any(|m| m == n)).map(String::from).collect();
            Stamp { imported_ms: now_ms, fingerprint: fp, checked_ms: now_ms, missing: Some(missing) }.write(dir);
            Done::Imported(o)
        }
        Err(e) => Done::Failed(e.to_string()),
    }
}

#[cfg(test)]
mod tests;
