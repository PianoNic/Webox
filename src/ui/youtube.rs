//! YouTube links in messages: the link card gets a play button, and a click plays the video with YouTube's own embedded player.
//!
//! - The card's data comes from YouTube's oEmbed endpoint (title, channel) and the `mqdefault.jpg` thumbnail (16:9), fetched
//!   by the link-preview pipeline in `unfurl.rs` with the same checks as any other preview.
//! - The player is a small page with the `youtube-nocookie.com` embed in an iframe, loaded into the platform webview
//!   (`platform::webview::Player`) at `PLAYER_ORIGIN`. YouTube refuses embeds without a Referer (error 153); for apps it asks
//!   for `https://<app id>` as the referrer, which this origin gives the iframe.
//! - Windows: the webview sits inside the app window over a dimmed backdrop, with a title bar and a close button drawn here.
//!   Linux / macOS: a window of its own (the webview can't live inside the winit window there); closing it ends playback.
//! - One video at a time: playing another one replaces the first.
use crate::*;

/// The page's origin, and so the Referer YouTube sees: `https://` + the app id (the macOS bundle identifier).
pub(crate) const PLAYER_ORIGIN: &str = "https://io.github.pianonic.webox/";

/// A YouTube video link: the video id and the start time in seconds (`t=` / `start=`, 0 without).
#[derive(Debug, PartialEq)]
pub(crate) struct Video { pub id: String, pub start: u32 }

/// The video behind a link to a YouTube video page (watch, youtu.be, shorts, live, embed), `None` for anything else
/// (channels, playlists without a video, other sites).
pub(crate) fn video(u: &str) -> Option<Video> {
    let p = url::Url::parse(u).ok()?;
    if !matches!(p.scheme(), "http" | "https") { return None; }
    let host = p.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    let host = ["www.", "m.", "music."].iter().find_map(|w| host.strip_prefix(w)).unwrap_or(&host).to_string();
    let mut segs = p.path_segments()?.filter(|s| !s.is_empty());
    let query = |k: &str| p.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    let id = match host.as_str() {
        "youtu.be" => segs.next()?.to_string(),
        "youtube.com" | "youtube-nocookie.com" => match segs.next()? {
            "watch" => query("v")?,
            "shorts" | "live" | "embed" | "v" => segs.next()?.to_string(),
            _ => return None,
        },
        _ => return None,
    };
    let ok = id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    let start = query("t").or_else(|| query("start")).or_else(|| p.fragment().and_then(|f| f.strip_prefix("t=")).map(str::to_string));
    ok.then(|| Video { id, start: start.map_or(0, |s| seconds(&s)) })
}

/// `90`, `90s`, `1m30s`, `1h2m3s` -> seconds; 0 when it isn't one of those.
fn seconds(s: &str) -> u32 {
    if let Ok(n) = s.parse::<u32>() { return n; }
    let (mut total, mut num) = (0u32, String::new());
    for c in s.chars() {
        match c {
            '0'..='9' => num.push(c),
            'h' | 'm' | 's' => {
                let n: u32 = match num.parse() { Ok(n) => n, Err(_) => return 0 };
                total = total.saturating_add(n.saturating_mul(match c { 'h' => 3600, 'm' => 60, _ => 1 }));
                num.clear();
            }
            _ => return 0,
        }
    }
    if num.is_empty() { total } else { 0 }
}

/// oEmbed of a video (the watch URL rebuilt from the id, so the link's own query never reaches it).
pub(crate) fn oembed_url(v: &Video) -> String {
    format!("https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3D{}", v.id)
}

/// The card's picture: the 320 x 180 thumbnail (16:9, no letterbox bars).
pub(crate) fn thumbnail_url(v: &Video) -> String { format!("https://i.ytimg.com/vi/{}/mqdefault.jpg", v.id) }

/// The card's text from an oEmbed answer: title, channel name as the description, "YouTube" as the site.
pub(crate) fn preview(url: &str, oembed: &[u8]) -> Option<cloud::LinkPreview> {
    let j: serde_json::Value = serde_json::from_slice(oembed).ok()?;
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = one_line(j["title"].as_str()?);
    if title.is_empty() { return None; }
    let description = one_line(j["author_name"].as_str().unwrap_or(""));
    Some(cloud::LinkPreview { url: url.to_string(), title, description, site: "YouTube".into(), image_key: String::new() })
}

/// The player page: the embed filling the window, playing at once from `start`. The id is checked by `video` (11 characters
/// of `[A-Za-z0-9_-]`), so nothing in it needs escaping.
pub(crate) fn player_html(v: &Video) -> String {
    format!(r#"<!doctype html><html><head><meta charset="utf-8"><meta name="referrer" content="strict-origin-when-cross-origin">
<style>html,body{{margin:0;height:100%;background:#000;overflow:hidden}}iframe{{border:0;width:100%;height:100%;display:block}}</style></head>
<body><iframe src="https://www.youtube-nocookie.com/embed/{id}?autoplay=1&playsinline=1&rel=0&start={start}"
 allow="autoplay; encrypted-media; picture-in-picture; fullscreen" allowfullscreen referrerpolicy="strict-origin-when-cross-origin"></iframe></body></html>"#,
        id = v.id, start = v.start)
}

/// The video that plays right now.
pub(crate) struct Playing { player: platform::webview::Player, title: String }

impl App {
    /// Plays the video of the YouTube link `url` (title for the window). False when it isn't a video link or there is no
    /// webview; the caller opens the link in the browser then.
    pub(crate) fn youtube_play(&mut self, url: &str, title: &str) -> bool {
        let Some(v) = video(url) else { return false };
        self.msgx.youtube = None; // one at a time: the old window / control goes first
        let data = self.cfg.join("EBWebView-player");
        match platform::webview::Player::open(self.hwnd, &player_html(&v), title, &data) {
            Ok(player) => { self.msgx.youtube = Some(Playing { player, title: title.to_string() }); true }
            Err(e) => { self.plugin_log.push(format!("YouTube player unavailable: {e}")); false }
        }
    }

    /// Every frame: drops the player once its window was closed (Linux / macOS); on Windows draws the overlay around the
    /// embedded control (dimmed backdrop, title bar with close button) and places the control. Esc or a click on the backdrop
    /// closes it.
    pub(crate) fn youtube_tick(&mut self, ctx: &egui::Context) {
        let Some(p) = &self.msgx.youtube else { return };
        if p.player.closed() { self.msgx.youtube = None; return; }
        // Closing the window (Linux / macOS) and fullscreen changes (Windows) happen in the webview: look again soon even
        // while the app itself is idle.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        if !platform::webview::EMBEDDED { return; }
        let screen = ctx.screen_rect();
        let ppp = ctx.pixels_per_point();
        let px = |r: Rect| ((r.left() * ppp).round() as i32, (r.top() * ppp).round() as i32, (r.width() * ppp).round() as i32, (r.height() * ppp).round() as i32);
        if p.player.fullscreen() {
            let (x, y, w, h) = px(screen);
            p.player.set_bounds(x, y, w, h);
            return;
        }
        const BAR: f32 = 40.0;
        let avail = screen.shrink(48.0);
        let w = avail.width().min((avail.height() - BAR) * 16.0 / 9.0).clamp(160.0, 1280.0);
        let frame = Rect::from_center_size(screen.center(), Vec2::new(w, w * 9.0 / 16.0 + BAR));
        let video = Rect::from_min_max(pos2(frame.left(), frame.top() + BAR), frame.max);
        let (x, y, vw, vh) = px(video);
        p.player.set_bounds(x, y, vw, vh);
        let title = p.title.clone();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        egui::Area::new(egui::Id::new("youtube-player")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let bg = ui.interact(screen, egui::Id::new("youtube-backdrop"), Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(200));
            ui.painter().rect_filled(frame, 8.0, Color32::BLACK);
            let x = Rect::from_center_size(pos2(frame.right() - BAR / 2.0, frame.top() + BAR / 2.0), Vec2::splat(28.0));
            let xr = ui.interact(x, egui::Id::new("youtube-close"), Sense::click());
            if xr.hovered() { ui.painter().rect_filled(x, 4.0, Color32::from_white_alpha(30)); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
            self.icons.paint(ui, "cancel_16", Rect::from_center_size(x.center(), Vec2::splat(16.0)), Color32::WHITE);
            let mut job = egui::text::LayoutJob::simple(title, FontId::proportional(14.0), Color32::WHITE, frame.width() - BAR - 24.0);
            job.wrap.max_rows = 1;
            job.wrap.overflow_character = Some('…');
            let g = ui.fonts(|f| f.layout_job(job));
            ui.painter().galley(pos2(frame.left() + 12.0, frame.top() + (BAR - g.size().y) / 2.0), g, Color32::WHITE);
            if xr.on_hover_text(ui::widgets::tr("Close")).clicked() || (bg.clicked() && !bg.interact_pointer_pos().is_some_and(|q| frame.contains(q))) { close = true; }
        });
        if close { self.msgx.youtube = None; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_links_give_the_id_and_start() {
        let v = |id: &str, start| Some(Video { id: id.into(), start });
        assert_eq!(video("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), v("dQw4w9WgXcQ", 0));
        assert_eq!(video("https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=42"), v("dQw4w9WgXcQ", 42));
        assert_eq!(video("https://m.youtube.com/watch?v=dQw4w9WgXcQ&t=1m30s"), v("dQw4w9WgXcQ", 90));
        assert_eq!(video("https://youtu.be/dQw4w9WgXcQ?si=abc&t=1h2m3s"), v("dQw4w9WgXcQ", 3723));
        assert_eq!(video("https://www.youtube.com/shorts/dQw4w9WgXcQ"), v("dQw4w9WgXcQ", 0));
        assert_eq!(video("https://www.youtube.com/live/dQw4w9WgXcQ?feature=shared"), v("dQw4w9WgXcQ", 0));
        assert_eq!(video("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?start=7"), v("dQw4w9WgXcQ", 7));
        assert_eq!(video("https://music.youtube.com/watch?v=dQw4w9WgXcQ"), v("dQw4w9WgXcQ", 0));
        assert_eq!(video("https://www.youtube.com/watch?v=dQw4w9WgXcQ#t=15"), v("dQw4w9WgXcQ", 15));
        assert_eq!(video("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=bogus"), v("dQw4w9WgXcQ", 0));
    }

    #[test]
    fn other_links_are_not_videos() {
        for u in ["https://www.youtube.com/", "https://www.youtube.com/@channel", "https://www.youtube.com/playlist?list=PL123",
            "https://www.youtube.com/watch?v=short", "https://www.youtube.com/watch?v=dQw4w9WgXc\"", "https://youtu.be/", "https://notyoutube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com.evil.example/watch?v=dQw4w9WgXcQ", "ftp://youtu.be/dQw4w9WgXcQ", "https://vimeo.com/123"] {
            assert_eq!(video(u), None, "{u}");
        }
    }

    #[test]
    fn oembed_gives_title_and_channel() {
        let b = br#"{"title":"A  video\ntitle","author_name":"Some Channel","thumbnail_url":"https://i.ytimg.com/vi/x/hqdefault.jpg"}"#;
        let p = preview("https://youtu.be/dQw4w9WgXcQ", b).unwrap();
        assert_eq!((p.title.as_str(), p.description.as_str(), p.site.as_str()), ("A video title", "Some Channel", "YouTube"));
        assert!(preview("u", b"{}").is_none());
        assert!(preview("u", b"Unauthorized").is_none());
    }

    #[test]
    fn the_player_page_embeds_the_video() {
        let v = video("https://youtu.be/dQw4w9WgXcQ?t=5").unwrap();
        let h = player_html(&v);
        assert!(h.contains("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1&playsinline=1&rel=0&start=5"));
        assert_eq!(oembed_url(&v), "https://www.youtube.com/oembed?format=json&url=https%3A%2F%2Fwww.youtube.com%2Fwatch%3Fv%3DdQw4w9WgXcQ");
        assert_eq!(thumbnail_url(&v), "https://i.ytimg.com/vi/dQw4w9WgXcQ/mqdefault.jpg");
    }
}
