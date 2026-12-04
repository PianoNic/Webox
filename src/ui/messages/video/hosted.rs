//! A video link played through a plugin (extras/plugins/video.rs): Webox fetches the addresses the plugin gave into the playback
//! cache and plays them with the same player, bar, keys and full-screen viewer as shared videos, over a dimmed window.
//!
//! - Only after the person pressed play; without a plugin that takes the link, when it answers late or with an error, or when the
//!   file cannot be fetched or decoded, the link plays in YouTube's own player (ui/youtube.rs) with a toast that says why.
//! - Fetching: https only, every redirect and connection checked like a link preview (ui/unfurl.rs), no cookies or tokens, MP4 and
//!   WebM only (by type and by content), at most `MAX_FILE`, streamed to disk. The files go when the player closes.
use super::*;
use crate::extras::plugins::video::{Quality, Source};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the plugin may take to answer.
const ANSWER: Duration = Duration::from_secs(45);
/// Largest fetched file.
const MAX_FILE: u64 = 2 << 30;
const QUALITY_MENU: &str = "hosted-video-quality";
/// The id of the screenshot's video (no plugin behind it).
const SHOT: &str = "shot";

/// What the control bar shows for a hosted video instead of "Download", and what was pressed there.
pub(super) struct Ext { pub quality: String, pub buttons: Vec<crate::extras::plugins::video::Button>, pub clicked: Option<(String, Rect)> }

#[derive(Default)]
struct Progress { got: u64, total: u64, done: Option<Result<Files, String>> }
/// The fetched picture and, when it is apart, the sound.
type Files = (PathBuf, Option<PathBuf>);
struct Job { index: usize, cancel: Arc<AtomicBool>, at: Arc<Mutex<Progress>> }
impl Drop for Job { fn drop(&mut self) { self.cancel.store(true, Ordering::SeqCst); } }

/// The hosted video that is open.
pub(crate) struct Hosted {
    plugin: String, id: String,
    /// The link as posted, and as given to the plugin.
    link: String, url: String,
    title: String, start: f64, asked: Instant, src: Option<Source>,
    /// The quality on screen, what is being fetched, what has been fetched.
    shown: usize, job: Option<Job>, files: HashMap<usize, Files>,
    dir: PathBuf, key: String,
}
impl Drop for Hosted {
    fn drop(&mut self) {
        self.job = None;
        // The decoder thread and the fetch let go of the files a moment later.
        let d = self.dir.clone();
        std::thread::spawn(move || for _ in 0..20 { if std::fs::remove_dir_all(&d).is_ok() || !d.exists() { break; } std::thread::sleep(Duration::from_millis(250)); });
    }
}

enum Step { Stay, Close, /// Play it with YouTube's player; the reason for the toast.
    Fallback(String) }

/// The file extension of an accepted type ("video" / "audio" part), None for anything else.
fn ext(kind: &str, content_type: &str) -> Option<&'static str> {
    match (kind, content_type.trim().to_ascii_lowercase().as_str()) {
        ("video", "video/mp4") => Some("mp4"), ("video", "video/webm") => Some("webm"),
        ("audio", "audio/mp4") => Some("m4a"), ("audio", "audio/webm") => Some("webm"),
        _ => None,
    }
}

/// Copies `from` to `path`, at most `max` bytes, `total` (0 = unknown) of them expected; a partial file never stays.
fn store(mut from: impl std::io::Read, path: &Path, total: u64, max: u64, cancel: &AtomicBool, progress: &dyn Fn(u64, u64)) -> Result<(), String> {
    use std::io::Write;
    let mut run = || -> Result<(), String> {
        let mut f = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut got = 0u64;
        loop {
            if cancel.load(Ordering::SeqCst) { return Err(crate::trq!("Cancelled").into_owned()); }
            let n = from.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 { break; }
            got += n as u64;
            if got > max { return Err(crate::trq!("the file is too large").into_owned()); }
            f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            progress(got, total);
        }
        if got == 0 || (total > 0 && got != total) { return Err(crate::trq!("the connection was lost").into_owned()); }
        Ok(())
    };
    let r = run();
    if r.is_err() { let _ = std::fs::remove_file(path); }
    r
}

fn fetch(kind: &str, url: &str, stem: &Path, cancel: &AtomicBool, progress: &dyn Fn(u64, u64)) -> Result<PathBuf, String> {
    let r = crate::ui::unfurl::https_get(url)?;
    let ext = ext(kind, r.content_type()).ok_or_else(|| crate::trq!("the server sent something other than a video").into_owned())?;
    let total = r.header("Content-Length").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    if total > MAX_FILE { return Err(crate::trq!("the file is too large").into_owned()); }
    let path = stem.with_extension(ext);
    store(r.into_reader(), &path, total, MAX_FILE, cancel, progress)?;
    // The content decides, not the type the server named: nothing else reaches the platform's decoder.
    if !matches!(format::sniff(&head(&path)), Some(format::Container::Mp4 | format::Container::WebM)) {
        let _ = std::fs::remove_file(&path);
        return Err(crate::trq!("the server sent something other than a video").into_owned());
    }
    Ok(path)
}

fn start_job(ctx: &egui::Context, dir: &Path, index: usize, q: &Quality) -> Job {
    let (cancel, at) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Progress::default())));
    let (c2, at2, dir, q, ctx) = (cancel.clone(), at.clone(), dir.to_path_buf(), q.clone(), ctx.clone());
    std::thread::spawn(move || {
        let set = |got, total| { let mut p = at2.lock().unwrap_or_else(|e| e.into_inner()); (p.got, p.total) = (got, total); };
        let r = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|()| {
            // the sound first: it is small, and the picture's progress is what the spinner shows
            let a = q.audio.as_ref().map(|u| fetch("audio", u, &dir.join(format!("{index}-sound")), &c2, &|_, _| {})).transpose()?;
            Ok((fetch("video", &q.video, &dir.join(format!("{index}-picture")), &c2, &set)?, a))
        });
        at2.lock().unwrap_or_else(|e| e.into_inner()).done = Some(r);
        ctx.request_repaint();
    });
    Job { index, cancel, at }
}

impl App {
    /// Plays the video link through a plugin. False: no plugin takes it (the caller plays it the usual way).
    pub(in super::super) fn hosted_play(&mut self, ctx: &egui::Context, link: &str, title: &str, now: f64) -> bool {
        let Some(v) = crate::ui::youtube::video(link) else { return false };
        // The video's own address, rebuilt from its id: nothing else of the posted link goes to the plugin.
        let url = format!("https://www.youtube.com/watch?v={}", v.id);
        let Some(dir) = cache_dir() else { return false };
        let Some((plugin, id)) = self.plugins.video_play(&url, title, v.start) else { return false };
        self.msgx.youtube = None;
        stop_active();
        let dir = dir.join(format!("hosted-{}", crate::jose::uuid()));
        trim_cache(&dir);
        self.msgx.hosted = Some(Hosted { key: format!("hosted:{id}"), plugin, id, link: link.to_string(), url, title: title.to_string(), start: v.start as f64,
            asked: Instant::now(), src: None, shown: 0, job: None, files: HashMap::new(), dir });
        ctx.memory_mut(|m| m.stop_text_input()); // the player's keys
        hook(ctx);
        let _ = now;
        true
    }

    /// Every frame: moves the hosted video on and draws its overlay.
    pub(crate) fn hosted_tick(&mut self, ctx: &egui::Context, t: &Th, now: f64) {
        self.shot_hosted(ctx, now);
        let Some(mut h) = self.msgx.hosted.take() else { return };
        ctx.request_repaint_after(Duration::from_millis(250));
        let mut step = self.hosted_step(ctx, &mut h, now);
        if matches!(step, Step::Stay) && self.hosted_draw(ctx, t, &h, now) { step = Step::Close; }
        match step {
            Step::Stay => { self.msgx.hosted = Some(h); return; }
            Step::Close => self.hosted_end(h),
            Step::Fallback(why) => {
                let (link, title) = (h.link.clone(), h.title.clone());
                self.hosted_end(h);
                self.toast(why, now);
                // (a screenshot run never opens another player or the browser)
                if self.shot.is_none() && !self.youtube_play(&link, &title) { open_web(&link); }
            }
        }
    }

    fn hosted_end(&mut self, h: Hosted) {
        self.plugins.video_forget(&h.id);
        if active_key().as_deref() == Some(h.key.as_str()) {
            ACTIVE.with(|s| if let Some(x) = s.borrow_mut().as_mut() { if x.viewer { x.viewer = false; } });
            stop_active();
        }
    }

    fn hosted_step(&mut self, ctx: &egui::Context, h: &mut Hosted, now: f64) -> Step {
        let cannot = |e: &str| if e.is_empty() { crate::trq!("The plugin can't play this video. Playing it with YouTube's player instead.").into_owned() }
            else { crate::trq!("The plugin can't play this video (%1). Playing it with YouTube's player instead.", e) };
        if h.id != SHOT && !self.plugins.is_enabled(&h.plugin) { return Step::Fallback(cannot("")); }
        if h.src.is_none() {
            match self.plugins.video_answer(&h.id) {
                Some(Ok(s)) => { h.shown = s.selected; h.job = Some(start_job(ctx, &h.dir, s.selected, &s.qualities[s.selected])); h.src = Some(s); }
                Some(Err(e)) => return Step::Fallback(cannot(&e)),
                None if h.asked.elapsed() > ANSWER => return Step::Fallback(crate::trq!("The plugin did not answer in time. Playing the video with YouTube's player instead.").into_owned()),
                None => return Step::Stay,
            }
        }
        let playing = active_key().as_deref() == Some(h.key.as_str());
        // another video was started (or the player was closed): this one ends
        if !h.files.is_empty() && !playing { return Step::Close; }
        if playing {
            if let Some(e) = ACTIVE.with(|s| s.borrow().as_ref().and_then(|x| x.player.info().error)).filter(|_| h.id != SHOT) { return Step::Fallback(cannot(&e)); }
            let clicked = ACTIVE.with(|s| s.borrow_mut().as_mut().and_then(|x| x.ext.as_mut()).and_then(|e| e.clicked.take()));
            match clicked {
                Some((id, at)) if id == "quality" => { ctx.data_mut(|d| d.insert_temp(Id::new(QUALITY_MENU), at)); menu::menu_toggle(ctx, QUALITY_MENU); }
                Some((id, _)) => if let Some(b) = id.strip_prefix("plug:") { self.plugins.video_action(&h.plugin, &h.url, &h.title, b); },
                None => {}
            }
        }
        if let Some(i) = ctx.data_mut(|d| d.remove_temp::<usize>(Id::new(("hosted-pick", &h.key)))) {
            if i != h.shown && h.files.contains_key(&i) { self.hosted_show(ctx, h, i, now); }
            else if i != h.shown && h.job.as_ref().is_none_or(|j| j.index != i) {
                if let Some(q) = h.src.as_ref().and_then(|s| s.qualities.get(i)) { h.job = Some(start_job(ctx, &h.dir, i, q)); }
            }
        }
        // the fetch that has finished plays
        let done = h.job.as_ref().and_then(|j| j.at.lock().unwrap_or_else(|e| e.into_inner()).done.take().map(|r| (j.index, r)));
        if let Some((index, r)) = done {
            h.job = None;
            match r {
                Ok(f) => { h.files.insert(index, f); self.hosted_show(ctx, h, index, now); }
                Err(e) if playing => self.toast(crate::trq!("Couldn't load this quality (%1)", e), now),
                Err(e) => return Step::Fallback(cannot(&e)),
            }
        }
        Step::Stay
    }

    /// Opens the fetched quality `index`, where the one on screen is.
    fn hosted_show(&mut self, ctx: &egui::Context, h: &mut Hosted, index: usize, now: f64) {
        let (Some((v, a)), Some(src)) = (h.files.get(&index), &h.src) else { return };
        let old = ACTIVE.with(|s| s.borrow().as_ref().filter(|x| x.key == h.key).map(|x| (x.player.position(), x.player.playing(), x.viewer, x.restore_windowed, x.player.muted())));
        let player = Player::open_pair(v, a.as_deref(), Some(&speaker(&self.settings)), Some(ctx.clone()));
        player.set_volume(bar::last_volume());
        let at = old.map_or(h.start, |o| o.0);
        if at > 0.0 { player.seek(at); }
        if old.is_none_or(|o| o.1) { player.play(); }
        player.set_muted(old.is_some_and(|o| o.4));
        h.shown = index;
        let ext = Ext { quality: src.qualities[index].label.clone(), buttons: src.buttons.clone(), clicked: None };
        WANTED.with(|w| *w.borrow_mut() = None);
        ACTIVE.with(|s| *s.borrow_mut() = Some(Active { key: h.key.clone(), name: h.title.clone(), player, tex: None, size: [0, 0], drawn: ctx.cumulative_pass_nr(), drawn_at: now,
            viewer: old.is_some_and(|o| o.2), restore_windowed: old.is_some_and(|o| o.3), volume_open: false, bar: 1.0, moved_at: now, scrub: None, ext: Some(ext) }));
    }

    /// The overlay (not while the full-screen viewer shows the video) and the quality menu; true: close.
    fn hosted_draw(&mut self, ctx: &egui::Context, t: &Th, h: &Hosted, now: f64) -> bool {
        let playing = active_key().as_deref() == Some(h.key.as_str());
        let viewer = playing && ACTIVE.with(|s| s.borrow().as_ref().is_some_and(|x| x.viewer));
        let menu_was_open = menu::menu_is_open(ctx, QUALITY_MENU);
        let mut close = false;
        if !viewer {
            const BAR: f32 = 44.0;
            let screen = ctx.screen_rect();
            let avail = screen.shrink(48.0);
            let w = avail.width().min((avail.height() - BAR) * 16.0 / 9.0).clamp(160.0, 1280.0);
            let frame = Rect::from_center_size(screen.center(), Vec2::new(w, w * 9.0 / 16.0 + BAR));
            let video = Rect::from_min_max(pos2(frame.left(), frame.top() + BAR), frame.max);
            let named = h.job.as_ref().and_then(|j| h.src.as_ref()?.qualities.get(j.index)).map_or(0, |q| q.bytes);
            let pct = h.job.as_ref().and_then(|j| { let p = j.at.lock().unwrap_or_else(|e| e.into_inner()); let total = if p.total > 0 { p.total } else { named.max(p.got) }; (total > 0).then(|| crate::ui::attach::percent(p.got, total)) });
            egui::Area::new(Id::new("hosted-player")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
                let bg = ui.interact(screen, Id::new("hosted-backdrop"), Sense::click());
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(200));
                ui.painter().rect_filled(frame, 8.0, menu::background_primary(t));
                ui.painter().rect_filled(video, egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, Color32::BLACK);
                let cell = |k: f32| Rect::from_center_size(pos2(frame.right() - BAR / 2.0 - k * 34.0, frame.top() + BAR / 2.0), Vec2::splat(28.0));
                let btn = |s: &mut Self, ui: &mut egui::Ui, r: Rect, icon: &'static str, tip: &str, salt: &str| {
                    let rs = ui.interact(r, Id::new(("hosted", salt)), Sense::click());
                    if rs.hovered() { ui.painter().rect_filled(r, 14.0, t.hover); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                    s.icons.paint(ui, icon, Rect::from_center_size(r.center(), Vec2::splat(16.0)), t.text1);
                    rs.on_hover_text(tip.to_string()).clicked()
                };
                if btn(self, ui, cell(0.0), "cancel_16", crate::ui::widgets::tr("Close"), "close") { close = true; }
                if btn(self, ui, cell(1.0), "browser-regular", &crate::trq!("Open on YouTube"), "web") {
                    open_web(&h.link);
                    ACTIVE.with(|s| if let Some(x) = s.borrow().as_ref().filter(|x| x.key == h.key) { x.player.pause(); });
                }
                let mut job = egui::text::LayoutJob::simple(h.title.clone(), semibold(SECOND), t.text1, (frame.width() - 2.0 * 34.0 - BAR - 16.0).max(20.0));
                job.wrap.max_rows = 1;
                job.wrap.overflow_character = Some('…');
                let g = ui.fonts(|f| f.layout_job(job));
                ui.painter().galley(pos2(frame.left() + 16.0, frame.top() + (BAR - g.size().y) / 2.0), g, t.text1);
                // the picture: a click plays / pauses, a double click opens the full-screen viewer
                let resp = ui.interact(video, Id::new("hosted-video"), Sense::click());
                let c = mc(t);
                let st = ACTIVE.with(|s| { let mut s = s.borrow_mut(); let x = s.as_mut().filter(|x| x.key == h.key)?; x.drawn = ctx.cumulative_pass_nr(); x.drawn_at = now; card::pull_frame(ctx, x); Some((x.tex.as_ref().map(|t| t.id()), x.size, x.player.playing(), x.player.ended())) });
                let tid = st.and_then(|s| s.0);
                if let (Some(tid), Some(s)) = (tid, st) {
                    round_image(ui.painter(), card::contain(video, s.1[0], s.1[1]), 0.0, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tid, Color32::WHITE);
                    if !s.2 || s.3 {
                        let br = Rect::from_center_size(video.center(), Vec2::splat(PLAY_XL * 1.5));
                        ui.painter().circle_filled(br.center(), br.width() / 2.0, t.at(tok!("button-primary-background")));
                        self.icons.paint(ui, "play-filled", Rect::from_center_size(br.center() + Vec2::new(2.0, 0.0), Vec2::splat(30.0)), t.at(tok!("button-primary-text")));
                    }
                }
                if tid.is_none() || h.job.is_some() { self.video_spinner(ui, &c, video.center(), pct, now); }
                let bar = if st.is_some() { self.video_bar(ui, t, video, false, now) } else { Rect::NOTHING };
                if resp.double_clicked() { ACTIVE.with(|s| if let Some(x) = s.borrow_mut().as_mut() { x.viewer = true; }); }
                else if resp.clicked() && !resp.interact_pointer_pos().is_some_and(|q| bar.contains(q)) {
                    ACTIVE.with(|s| if let Some(x) = s.borrow().as_ref().filter(|x| x.key == h.key) { if x.player.ended() { x.player.seek(0.0); } x.player.toggle(); });
                }
                if bg.clicked() && !menu_was_open && !bg.interact_pointer_pos().is_some_and(|q| frame.contains(q)) { close = true; }
            });
            if st_is_active(&h.key) { self.video_keys(ctx); }
            if !menu_was_open && ctx.input(|i| i.key_pressed(Key::Escape)) { close = true; }
        }
        // the quality menu, also over the full-screen viewer
        if let (true, Some(src)) = (playing, &h.src) {
            let at = ctx.data(|d| d.get_temp::<Rect>(Id::new(QUALITY_MENU))).unwrap_or(Rect::NOTHING);
            let items: Vec<menu::Entry> = src.qualities.iter().enumerate().map(|(i, q)| menu::Item::new(&i.to_string(), q.label.clone()).checked(i == h.shown).entry()).collect();
            if let Some(i) = menu::webex_menu(ctx, &mut self.icons, t, QUALITY_MENU, at, menu::Side::Above, menu::Align::Right, false, &items).and_then(|s| s.parse::<usize>().ok()) {
                ctx.data_mut(|d| d.insert_temp(Id::new(("hosted-pick", &h.key)), i));
            }
        } else { menu::menu_close(ctx, QUALITY_MENU); }
        close
    }

    /// `WEBOX_SHOT_HOSTED_VIDEO=1` (with --sample --screenshot): the sample clip in the player, with two qualities and a button.
    fn shot_hosted(&mut self, ctx: &egui::Context, now: f64) {
        if self.shot.is_none() || self.msgx.hosted.is_some() || std::env::var_os("WEBOX_SHOT_HOSTED_VIDEO").is_none() { return; }
        let Src::File(clip) = sample_src(ctx) else { return };
        let q = |l: &str| Quality { label: l.into(), video: String::new(), audio: None, bytes: 0 };
        let src = Source { qualities: vec![q("1080p"), q("720p")], selected: 1, buttons: vec![crate::extras::plugins::video::Button { id: "download".into(), label: "Download".into(), icon: "download-regular".into() }] };
        let mut h = Hosted { plugin: String::new(), id: SHOT.into(), link: String::new(), url: String::new(), title: "Sample video".into(), start: 0.0, asked: Instant::now(), src: Some(src),
            shown: 1, job: None, files: HashMap::from([(1, (clip, None))]), dir: std::env::temp_dir().join("webox-shot-none"), key: "hosted:shot".into() };
        self.hosted_show(ctx, &mut h, 1, now);
        self.msgx.hosted = Some(h);
    }
}

fn st_is_active(key: &str) -> bool { active_key().as_deref() == Some(key) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_video_and_sound_types_are_fetched() {
        assert_eq!(ext("video", "video/mp4"), Some("mp4"));
        assert_eq!(ext("audio", "Audio/WebM "), Some("webm"));
        for (k, c) in [("video", "text/html"), ("video", "application/vnd.apple.mpegurl"), ("video", "audio/mp4"), ("audio", "video/mp4"), ("video", "application/octet-stream"), ("video", "")] { assert_eq!(ext(k, c), None, "{c}"); }
    }

    #[test]
    fn a_partial_file_never_stays() {
        let d = std::env::temp_dir().join(format!("webox-hosted-test-{}", crate::jose::uuid()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("x.mp4");
        let no = AtomicBool::new(false);
        let seen = std::cell::Cell::new((0, 0));
        assert!(store(&[7u8; 1000][..], &p, 1000, 5000, &no, &|g, t| seen.set((g, t))).is_ok());
        assert_eq!((std::fs::metadata(&p).unwrap().len(), seen.get()), (1000, (1000, 1000)));
        for (total, max, cancel) in [(2000, 5000, false), (0, 999, false), (1000, 5000, true)] {
            assert!(store(&[7u8; 1000][..], &p, total, max, &AtomicBool::new(cancel), &|_, _| {}).is_err());
            assert!(!p.exists(), "{total} {max} {cancel}");
        }
        assert!(store(&[][..], &p, 0, 10, &no, &|_, _| {}).is_err() && !p.exists());
        // An address that is not allowed is refused before any connection.
        for u in ["http://media.example.com/v", "https://127.0.0.1/v", "https://localhost/v"] { assert!(fetch("video", u, &p, &no, &|_, _| {}).is_err()); }
        let _ = std::fs::remove_dir_all(d);
    }
}
