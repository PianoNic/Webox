//! Settings > Themes (Webox only): theme packages (extras/themes). The built-in look, the installed themes and a development
//! folder, each with "Use", its findings (errors and warnings with file and JSON path) and, for installs, update and
//! uninstall; below, the themes the repositories offer. Themes are data only, so installing one shows no native-code
//! warning; the repository list itself is managed on the Plugins page. Screenshot env: `WEBOX_SHOT_SETTINGS=themes`.
use super::kit;
use crate::extras::plugin_repo::{index, sign::Trust, Avail};
use crate::extras::themes::{patch_order, Finding, Image, PatchRef, PATCHES};
use crate::*;

/// Settings keys: the applied theme's id, and the development folder.
pub(crate) const ACTIVE: &str = "ui_theme";
pub(crate) const DEV: &str = "ui_theme_dev";
/// The old layout choice ("webex" / "night-chat"), moved to `ui_theme` on start.
const LEGACY_LAYOUT: &str = "ui_layout";
/// Settings key: the applied theme's sounds play (default on).
pub(crate) const THEME_SOUNDS: &str = "ui_theme_sounds";
/// Settings key: per-theme settings, `{"<theme id>": {"<setting>": value}}`. WebCord has `home_icon`: `chat` (default),
/// `webex` or `discord`.
pub(crate) const THEME_SETTINGS: &str = "ui_theme_settings";
/// WebCord's home-icon choices: (value, label).
const HOME_ICONS: [(&str, &str); 2] = [("chat", "Chat bubble"), ("webex", "Webex logo (monochrome)")];
/// The Discord theme's setting (under [`THEME_SETTINGS`]): its colour scheme's id (extras/themes/discord_schemes.rs).
pub(crate) const SCHEME: &str = "scheme";
/// The colour-scheme picker's tiles: side, gap, corner radius; Discord's blurple for the chosen one's ring and check.
const SWATCH: f32 = 48.0;
const SWATCH_GAP: f32 = 12.0;
const SWATCH_RADIUS: f32 = 12.0;
const BLURPLE: Color32 = Color32::from_rgb(0x58, 0x65, 0xF2);

/// The scheme the picker shows as chosen: the stored one when Discord's client has it, else Discord's "Dark" (what the
/// Discord theme looks like without a choice), else none.
pub(crate) fn chosen_scheme<'a>(stored: Option<&'a str>, schemes: &'a [crate::extras::themes::discord_schemes::Scheme]) -> Option<&'a str> {
    stored.filter(|id| schemes.iter().any(|s| s.id == *id)).or_else(|| schemes.iter().find(|s| s.id == "dark").map(|s| s.id.as_str()))
}

/// The Discord theme's setting (under [`THEME_SETTINGS`]): its app icon's id (extras/themes/discord_app_icons.rs), or
/// [`WEBOX_ICON`].
pub(crate) const APP_ICON: &str = "app_icon";
/// The picker's first tile: Webox's own icon.
pub(crate) const WEBOX_ICON: &str = "webox";

/// The app icon in use while the Discord theme is active: the stored one when Discord's client has it, else none (Webox's own).
pub(crate) fn chosen_app_icon<'a>(stored: Option<&'a str>, icons: &'a [crate::extras::themes::discord_app_icons::AppIcon]) -> Option<&'a crate::extras::themes::discord_app_icons::AppIcon> {
    let id = stored.filter(|id| *id != WEBOX_ICON)?;
    icons.iter().find(|i| i.id == id)
}

/// A picture (PNG) as a texture, made once per key and kept.
fn picture_texture(ctx: &egui::Context, key: &str, png: &[u8]) -> Option<egui::TextureId> {
    let id = egui::Id::new(("discord-app-icon", key, png.len()));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) { return Some(t.id()); }
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let tex = ctx.load_texture(format!("discord-app-icon-{key}"), egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img), egui::TextureOptions::LINEAR);
    let tid = tex.id();
    ctx.data_mut(|d| d.insert_temp(id, tex));
    Some(tid)
}

/// A picker tile's frame: the chosen one's blurple ring and check, a light ring on hover.
fn tile_marks(ui: &egui::Ui, icons: &mut crate::icons::Icons, t: &Th, r: Rect, chosen: bool, hovered: bool) {
    if chosen {
        ui.painter().rect_stroke(r.expand(3.0), SWATCH_RADIUS + 3.0, Stroke::new(2.0_f32, BLURPLE), egui::StrokeKind::Inside);
        let c = pos2(r.right() - 2.0, r.top() + 2.0);
        ui.painter().circle_filled(c, 9.0, BLURPLE);
        icons.paint(ui, "check-bold", Rect::from_center_size(c, Vec2::splat(11.0)), Color32::WHITE);
    } else if hovered {
        ui.painter().rect_stroke(r.expand(3.0), SWATCH_RADIUS + 3.0, Stroke::new(2.0_f32, t.ink_a(0.3)), egui::StrokeKind::Inside);
    }
}

/// A scheme's tile as a small texture (made once per scheme and kept): its gradient, or a standard theme's backgrounds.
fn swatch_texture(ctx: &egui::Context, s: &crate::extras::themes::discord_schemes::Scheme) -> egui::TextureId {
    use crate::extras::themes::discord_schemes::Gradient;
    let id = egui::Id::new(("discord-swatch", &s.id, s.swatch().iter().map(|(c, k)| (c.to_array(), k.to_bits())).collect::<Vec<_>>()));
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) { return t.id(); }
    let g = match &s.gradient { Some((g, _)) => g.clone(), None => Gradient { stops: s.swatch(), angle: 180.0, midpoint: 50.0 } };
    let tex = ctx.load_texture(format!("discord-swatch-{}", s.id), crate::ui::theme::backdrop::picture(&g, SWATCH, SWATCH, 24, 24), egui::TextureOptions::LINEAR);
    let tid = tex.id();
    ctx.data_mut(|d| d.insert_temp(id, tex));
    tid
}

enum Do { HomeIcon(&'static str), Import, RemoveImport, Use(Option<String>), Patch(String, bool), MovePatch(usize, bool), Uninstall(String), Install(Box<Avail>), Reload(String), Folder(Option<std::path::PathBuf>) }

impl App {
    /// Starts the theme packages: the development folder (`WEBOX_UI_DEV`, else the stored one) and the stored choice.
    /// `WEBOX_UI_DEV` also applies its folder, so a screenshot run can render a theme.
    pub(crate) fn start_themes(&mut self, ctx: &egui::Context) {
        self.themes.started = true;
        // Night Chat used to be a layout choice (`ui_layout`): it is the built-in theme package now.
        if let Some(o) = self.settings.as_object_mut() {
            if o.remove(LEGACY_LAYOUT).and_then(|v| v.as_str().map(|s| s == "night-chat")).unwrap_or(false) && !o.contains_key(ACTIVE) {
                o.insert(ACTIVE.into(), json!(crate::extras::themes::NIGHT_CHAT));
                if self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); }
            }
        }
        let env = std::env::var_os("WEBOX_UI_DEV").map(std::path::PathBuf::from);
        let dev = env.clone().or_else(|| self.settings[DEV].as_str().filter(|s| !s.is_empty()).map(Into::into));
        let watch = self.shot.is_none().then_some(ctx);
        let dev_id = dev.and_then(|d| self.themes.set_dev(Some(d), watch));
        let want = if env.is_some() { dev_id } else { self.settings[ACTIVE].as_str().map(String::from) };
        if let Some(id) = want { self.use_theme(Some(id), ctx.input(|i| i.time)); }
    }

    /// Applies a theme package by id (`None`: the built-in look) and stores the choice. A package with errors is not applied.
    pub(crate) fn use_theme(&mut self, id: Option<String>, now: f64) {
        if id.as_deref() == Some(crate::extras::themes::DISCORD) { self.themes.import_looked = false; } // chosen: look at its files again
        match self.themes.select(id.as_deref()) {
            Ok(()) => match &id { Some(id) => self.settings[ACTIVE] = json!(id), None => { if let Some(o) = self.settings.as_object_mut() { o.remove(ACTIVE); } } },
            Err(name) => self.toast(crate::trq!("Theme \u{2018}%1\u{2019} has an error, using the default layout (Settings > Themes)", name), now),
        }
        if self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); }
    }

    /// Per frame, from `apply_theme`: starts the packages, reloads a changed development folder, and puts the applied
    /// package's layout and fonts in place when it changed. Its colours and values are resolved with the theme.
    pub(crate) fn theme_package_frame(&mut self, ctx: &egui::Context) {
        if !self.themes.started { self.start_themes(ctx); }
        if let Some(name) = self.themes.tick() {
            self.toast(crate::trq!("Theme \u{2018}%1\u{2019} has an error; the last good version stays (Settings > Themes)", name), ctx.input(|i| i.time));
        }
        self.discord_import_frame(ctx.input(|i| i.time));
        self.discord_app_icon_frame(ctx);
        if self.themes.applied == self.themes.gen { return; }
        self.themes.applied = self.themes.gen;
        let p = self.themes.active_pkg();
        let layout = p.as_ref().and_then(|p| p.layout.as_deref()).and_then(|j| crate::ui::layout::load(j).ok())
            .map_or_else(Default::default, |(_, c)| crate::ui::layout::main::Main::new(c));
        self.set_layout(layout);
        let mut icons = p.as_ref().map(|p| p.icons.clone()).unwrap_or_default();
        if let Some(logo) = self.home_logo() { icons.push((crate::icons::HOME_LOGO.to_string(), logo)); }
        crate::icons::set_overrides(icons);
        let sounds_on = self.settings[THEME_SOUNDS].as_bool().unwrap_or(true);
        crate::media::sounds::set_theme_sounds(p.as_ref().filter(|_| sounds_on).map(|p| p.sounds.clone()).unwrap_or_default());
        let fonts = p.map(|p| p.fonts.clone()).unwrap_or_default();
        let custom = fonts.iter().any(Option::is_some);
        if custom || self.themes.fonts_on { crate::set_fonts_with(ctx, fonts); self.themes.fonts_on = custom; }
        self.theme_cache = None; // colours and values: resolved again this frame
    }

    /// The Discord theme's files (extras/themes/import_discord.rs): while it is the active theme, once per start and whenever
    /// it is chosen, a background thread imports what is missing or checks (once a day) whether Discord's client changed.
    /// Never in sample or screenshot runs. When it is done the theme is loaded again, so new files show without a restart;
    /// a failure is one log line, and the next start tries again.
    fn discord_import_frame(&mut self, now: f64) {
        use crate::extras::themes::{import_discord as imp, DISCORD};
        if let Some(done) = self.themes.import.as_ref().and_then(|(rx, _)| rx.try_recv().ok()) {
            let (_, say) = self.themes.import.take().unwrap_or_else(|| (std::sync::mpsc::channel().1, false));
            match done {
                imp::Done::Imported(o) => {
                    self.themes.reload(DISCORD);
                    self.themes.gen += 1; // WebCord's home icon may be the Discord logo
                    if !o.missing.is_empty() { system::host_log_append(&self.cfg, &[format!("Discord theme: not found in Discord's client: {}", o.missing.join(", "))]); }
                    if say { self.toast(tr("Discord's look is ready."), now); }
                }
                imp::Done::Unchanged => {}
                imp::Done::Failed(e) => {
                    system::host_log_append(&self.cfg, &[format!("Discord theme: import failed: {e}")]);
                    if say { self.toast(crate::trq!("Couldn't get Discord's look: %1", e), now); }
                }
            }
        }
        if self.themes.import_looked || self.themes.import.is_some() || self.themes.active.as_deref() != Some(DISCORD) { return; }
        self.themes.import_looked = true;
        if self.repos.sample || self.shot.is_some() { return; }
        self.start_discord_import(false, now);
    }

    /// The Discord theme's chosen colour scheme as an index into `themes.discord_schemes`: only while the Discord theme is
    /// active and when the stored scheme was found in Discord's client ([`chosen_scheme`]).
    pub(crate) fn discord_scheme_pick(&self) -> Option<usize> {
        use crate::extras::themes::DISCORD;
        if self.themes.active.as_deref() != Some(DISCORD) { return None }
        let stored = self.settings[THEME_SETTINGS][DISCORD][SCHEME].as_str()?;
        self.themes.discord_schemes.iter().position(|s| s.id == stored)
    }

    /// Screenshot runs: `WEBOX_SHOT_DISCORD_SCHEMES=<file>` gives the Discord theme the schemes of that file (a hand-made
    /// fixture in the parity scenes; no Discord data), `WEBOX_SHOT_DISCORD_SCHEME=<id>` chooses one (not saved).
    pub(crate) fn shot_discord_scheme(&mut self) {
        use crate::extras::themes::discord_schemes;
        if let Some(v) = std::env::var_os("WEBOX_SHOT_DISCORD_SCHEMES").and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) {
            self.themes.discord_schemes = std::sync::Arc::new(discord_schemes::from_json(&v));
        }
        if let Ok(id) = std::env::var("WEBOX_SHOT_DISCORD_SCHEME") { self.set_discord_scheme(&id, false); }
        // WEBOX_SHOT_DISCORD_APP_ICON=<n>: four made-up app icons (plain coloured tiles; no Discord data), the n-th chosen.
        if let Some(n) = std::env::var("WEBOX_SHOT_DISCORD_APP_ICON").ok().and_then(|v| v.parse::<usize>().ok()) {
            use crate::extras::themes::discord_app_icons::AppIcon;
            let made: Vec<AppIcon> = [("sample_blurple", [88, 101, 242]), ("sample_green", [35, 165, 90]), ("sample_rose", [235, 69, 158]), ("sample_night", [30, 31, 34])].iter().map(|(id, c)| {
                let mut png = vec![];
                let _ = image::RgbaImage::from_fn(64, 64, |x, y| { let d = (x as f32 - 31.5).hypot(y as f32 - 31.5); image::Rgba(if d < 14.0 { [255, 255, 255, 255] } else { [c[0], c[1], c[2], 255] }) })
                    .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png);
                AppIcon { id: id.to_string(), name: crate::extras::themes::discord_schemes::name_of(&id.to_ascii_uppercase()), png: std::sync::Arc::new(png) }
            }).collect();
            if let Some(i) = made.get(n) { self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD][APP_ICON] = json!(i.id.clone()); }
            self.themes.discord_app_icons = std::sync::Arc::new(made);
        }
    }

    /// Stores the Discord theme's colour scheme and resolves the theme again.
    fn set_discord_scheme(&mut self, id: &str, save: bool) {
        if !self.settings[THEME_SETTINGS].is_object() { self.settings[THEME_SETTINGS] = json!({}); }
        if !self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD].is_object() { self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD] = json!({}); }
        self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD][SCHEME] = json!(id);
        self.theme_cache = None;
        self.applied = None;
        if save && self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); }
    }

    /// Discord's colour-scheme picker (Settings > Appearance while the Discord theme is active, and its card on the Themes
    /// page): the standard themes, then the gradient themes, as rounded tiles in Discord's grid; the chosen one has a blurple
    /// ring and a check. Shows nothing while no scheme was found in Discord's client.
    pub(crate) fn discord_scheme_picker(&mut self, ui: &mut egui::Ui, t: &Th) {
        let schemes = self.themes.discord_schemes.clone();
        if schemes.is_empty() { return }
        let stored = self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD][SCHEME].as_str().map(String::from);
        let cur = chosen_scheme(stored.as_deref(), &schemes).map(String::from);
        let mut pick = None;
        for (title, gradient) in [(tr("Default"), false), (tr("Color"), true)] {
            let group: Vec<&crate::extras::themes::discord_schemes::Scheme> = schemes.iter().filter(|s| s.gradient.is_some() == gradient).collect();
            if group.is_empty() { continue }
            ui.add_space(6.0);
            ui.label(RichText::new(title).size(kit::SECOND).color(t.text2));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(SWATCH_GAP);
                for s in group {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::click());
                    let tex = swatch_texture(ui.ctx(), s);
                    egui::Image::new((tex, r.size())).corner_radius(SWATCH_RADIUS).paint_at(ui, r);
                    ui.painter().rect_stroke(r, SWATCH_RADIUS, Stroke::new(1.0_f32, t.ink_a(0.12)), egui::StrokeKind::Inside);
                    if cur.as_deref() == Some(s.id.as_str()) {
                        ui.painter().rect_stroke(r.expand(3.0), SWATCH_RADIUS + 3.0, Stroke::new(2.0_f32, BLURPLE), egui::StrokeKind::Inside);
                        let c = pos2(r.right() - 2.0, r.top() + 2.0);
                        ui.painter().circle_filled(c, 9.0, BLURPLE);
                        self.icons.paint(ui, "check-bold", Rect::from_center_size(c, Vec2::splat(11.0)), Color32::WHITE);
                    } else if resp.hovered() {
                        ui.painter().rect_stroke(r.expand(3.0), SWATCH_RADIUS + 3.0, Stroke::new(2.0_f32, t.ink_a(0.3)), egui::StrokeKind::Inside);
                    }
                    if resp.on_hover_text(&s.name).clicked() { pick = Some(s.id.clone()); }
                }
            });
        }
        if let Some(id) = pick.filter(|id| Some(id) != cur.as_ref()) { self.set_discord_scheme(&id, true); }
    }

    /// Discord's app-icon picker (Settings > Appearance under the colour schemes while the Discord theme is active): Webox's own
    /// icon, then Discord's, as 48 pt rounded tiles; the chosen one has a blurple ring and a check. "Preview icon" shows the
    /// chosen one at the sizes the window and taskbar use. Shows nothing while no icon was found in Discord's client.
    pub(crate) fn discord_app_icon_picker(&mut self, ui: &mut egui::Ui, t: &Th) {
        let icons = self.themes.discord_app_icons.clone();
        if icons.is_empty() { return }
        let stored = self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD][APP_ICON].as_str().map(String::from);
        let cur = chosen_app_icon(stored.as_deref(), &icons).map_or(WEBOX_ICON.to_string(), |i| i.id.clone());
        let mut pick = None;
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(SWATCH_GAP);
            let tiles = std::iter::once((WEBOX_ICON.to_string(), "Webox".to_string(), None)).chain(icons.iter().map(|i| (i.id.clone(), i.name.clone(), Some(i.png.clone()))));
            for (id, name, png) in tiles {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::click());
                let tex = match &png { Some(p) => picture_texture(ui.ctx(), &id, p), None => self.icons.png(ui, "logo-256", crate::icons::APP_ICON_256).map(|x| x.0) };
                if let Some(tex) = tex { egui::Image::new((tex, r.size())).corner_radius(SWATCH_RADIUS).paint_at(ui, r); }
                tile_marks(ui, &mut self.icons, t, r, cur == id, resp.hovered());
                if resp.on_hover_text(&name).clicked() { pick = Some(id); }
            }
        });
        ui.add_space(8.0);
        let show_id = egui::Id::new("discord-app-icon-preview");
        let mut show = ui.ctx().data(|d| d.get_temp::<bool>(show_id)).unwrap_or(false);
        if kit::pill(ui, t, tr("Preview icon"), true, true).clicked() { show = !show; ui.ctx().data_mut(|d| d.insert_temp(show_id, show)); }
        if show {
            ui.add_space(8.0);
            let png = chosen_app_icon(Some(&cur), &icons).map(|i| i.png.clone());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for side in [64.0, 32.0, 16.0] {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
                    let tex = match &png { Some(p) => picture_texture(ui.ctx(), &cur, p), None => self.icons.png(ui, "logo-256", crate::icons::APP_ICON_256).map(|x| x.0) };
                    if let Some(tex) = tex { egui::Image::new((tex, r.size())).paint_at(ui, r); }
                }
                ui.label(RichText::new("Webox").size(kit::BODY).color(t.text1));
            });
        }
        if let Some(id) = pick.filter(|id| *id != cur) {
            if !self.settings[THEME_SETTINGS].is_object() { self.settings[THEME_SETTINGS] = json!({}); }
            if !self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD].is_object() { self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD] = json!({}); }
            self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD][APP_ICON] = json!(id);
            if self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); }
        }
    }

    /// Per frame: the window's (and taskbar button's) icon is the chosen Discord app icon while the Discord theme is active,
    /// Webox's own otherwise. Sent to the window only when it changes; never in screenshot runs.
    fn discord_app_icon_frame(&mut self, ctx: &egui::Context) {
        if self.shot.is_some() { return }
        let want = (self.themes.active.as_deref() == Some(crate::extras::themes::DISCORD))
            .then(|| chosen_app_icon(self.settings[THEME_SETTINGS][crate::extras::themes::DISCORD][APP_ICON].as_str(), &self.themes.discord_app_icons).cloned())
            .flatten();
        let key = egui::Id::new("discord-app-icon-applied");
        let applied = ctx.data(|d| d.get_temp::<Option<String>>(key)).unwrap_or(None);
        if applied == want.as_ref().map(|i| i.id.clone()) { return }
        ctx.data_mut(|d| d.insert_temp(key, want.as_ref().map(|i| i.id.clone())));
        let data = match &want {
            Some(i) => crate::extras::themes::discord_app_icons::icon_data(&i.png),
            None => image::load_from_memory(crate::icons::APP_ICON_256).ok().map(|img| { let img = img.to_rgba8(); egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() } }),
        };
        if let Some(d) = data { ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(d)))); }
    }

    /// WebCord's home-icon choice.
    fn home_icon(&self) -> &str { self.settings[THEME_SETTINGS][crate::extras::themes::NIGHT_CHAT]["home_icon"].as_str().unwrap_or("chat") }

    /// The server bar's home icon: the Discord theme always shows the Discord logo (from its imported files); WebCord shows
    /// the Webex logo when chosen (the app's files, `assets/cisco`). Otherwise the chat bubble. WebCord is not Discord, so it
    /// never offers the Discord logo (an older "discord" choice shows the chat bubble).
    fn home_logo(&self) -> Option<Vec<u8>> {
        use crate::extras::themes::{import_discord, DISCORD, NIGHT_CHAT};
        let svg = match self.themes.active.as_deref() {
            Some(DISCORD) => std::fs::read(self.themes.user_root.join(DISCORD).join(import_discord::LOGO)).ok()?,
            Some(NIGHT_CHAT) if self.home_icon() == "webex" => crate::assets::cisco_assets::get("icons/webex_log_24.svg")?.to_vec(),
            _ => return None,
        };
        crate::icons::check_svg(&svg).is_ok().then_some(svg)
    }

    /// Starts the Discord theme's import (`force`: import even when the files are complete).
    fn start_discord_import(&mut self, force: bool, now: f64) {
        use crate::extras::themes::{import_discord as imp, DISCORD};
        if self.themes.import.is_some() { return; }
        let dir = self.themes.user_root.join(DISCORD);
        let now_ms = crate::ui::chrome::now_ms();
        let plan = if force { imp::Plan::Import } else { imp::plan(&dir, now_ms) };
        if plan == imp::Plan::Nothing { return; }
        let say = plan == imp::Plan::Import;
        if say { self.toast(tr("Getting Discord's look\u{2026}"), now); }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(imp::update(&imp::Net::new(), &dir, force, now_ms, &std::sync::atomic::AtomicBool::new(false)));
            crate::ui::wake();
        });
        self.themes.import = Some((rx, say));
    }

    pub(super) fn page_themes(&mut self, ui: &mut egui::Ui, t: &Th, now: f64) {
        self.repos.page_shown(now);
        let k = kit::tok(t);
        let mut act = None;
        kit::section(ui, t, tr("Theme packages"), tr("Themes change the layout, colors and fonts of Webox. A theme is data only: nothing in it runs."), true, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if kit::pill(ui, t, tr("Open a theme folder"), true, !self.repos.sample).on_hover_text(tr("For theme authors: the folder is reloaded whenever a file in it changes.")).clicked() {
                    if let Some(d) = rfd::FileDialog::new().set_title(tr("Open a theme folder")).pick_folder() { act = Some(Do::Folder(Some(d))); }
                }
                if self.themes.dev.is_some() { ui.add_space(8.0); if kit::pill(ui, t, tr("Close the folder"), true, true).clicked() { act = Some(Do::Folder(None)); } }
            });
            ui.add_space(6.0);
            let mut on = self.settings[THEME_SOUNDS].as_bool().unwrap_or(true);
            if kit::check_more(ui, &mut self.icons, t, tr("Theme sounds"), &mut on, tr("Play the sounds a theme brings. A ringtone or message sound you chose yourself always wins.")) {
                self.settings[THEME_SOUNDS] = json!(on);
                self.themes.gen += 1;
                if self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); }
            }
        });
        // The built-in look first, then the built-in packages, the development folder, and repository installs.
        let mut rows: Vec<(Option<String>, Option<String>)> = vec![(None, None)];
        rows.extend(self.themes.builtin.iter().map(|id| (Some(id.clone()), None)));
        if let Some((_, id)) = &self.themes.dev { rows.push((Some(id.clone()), None)); }
        rows.extend(self.themes.installed.iter().map(|i| (Some(i.pkg.clone()), Some(i.repo.clone()))));
        for (id, repo) in rows {
            let builtin = id.as_ref().is_some_and(|id| self.themes.builtin.contains(id));
            if let Some(id) = &id { if !self.themes.entries.contains_key(id) { self.themes.load(id); } }
            let entry = id.as_ref().and_then(|id| self.themes.entries.get(id));
            let pkg = entry.and_then(|e| e.pkg.clone());
            let findings: Vec<Finding> = entry.map(|e| e.findings.clone()).unwrap_or_default();
            let inst = id.as_ref().and_then(|id| self.themes.installed.iter().find(|i| &i.pkg == id).cloned());
            // A theme patch is added to (or removed from) the patch list instead of being used as the theme.
            let patch = pkg.as_ref().is_some_and(|p| p.patch);
            let on = if patch { id.as_ref().is_some_and(|id| self.settings[PATCHES].as_array().is_some_and(|a| a.iter().any(|v| v.as_str() == Some(id)))) }
                else { self.themes.active == id };
            let preview = pkg.as_ref().and_then(|p| Some((format!("{}@{}", p.id, p.version), p.image("preview")?.clone())));
            let tex = preview.and_then(|(key, img)| self.theme_preview(ui.ctx(), key, &img));
            let update = inst.as_ref().and_then(|i| self.repos.update_for(&i.pkg, &i.version, &i.repo));
            let job = id.as_ref().and_then(|id| self.repos.job(id)).map(|j| (j.version.clone(), j.fraction()));
            ui.add_space(12.0);
            egui::Frame::default().stroke(Stroke::new(1.0_f32, if on { t.link } else { k.border })).corner_radius(8.0).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if patch { if kit::pill(ui, t, if on { tr("Remove") } else { tr("Add") }, true, true).clicked() { act = Some(Do::Patch(id.clone().unwrap_or_default(), !on)); } }
                    else if on { ui.label(RichText::new(tr("In use")).size(kit::SECOND).color(t.text2)); }
                    else if kit::pill(ui, t, tr("Use"), true, id.is_none() || pkg.is_some()).clicked() { act = Some(Do::Use(id.clone())); }
                    if let Some(tex) = &tex { ui.add_space(12.0); ui.add(egui::Image::new(tex).max_size(Vec2::new(160.0, 100.0)).corner_radius(6.0)); }
                    ui.vertical(|ui| {
                        let (name, meta) = match (&pkg, &inst) {
                            (Some(p), _) => (p.name.clone(), format!("v{}{}", p.version, if p.authors.is_empty() { String::new() } else { format!(" · {}", p.authors.join(", ")) })),
                            (None, Some(i)) => (i.name.clone(), format!("v{}", i.version)),
                            (None, None) => (id.clone().unwrap_or_else(|| tr("Webex (default)").to_string()), String::new()),
                        };
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(name).font(F::Subtitle.semibold()).color(t.text1));
                            if !meta.is_empty() { ui.label(RichText::new(meta).size(kit::SECOND).color(t.text2)); }
                        });
                        let desc = match (&id, &pkg) { (None, _) => tr("The built-in layout and the colors of the theme chosen under Appearance.").to_string(), (_, Some(p)) => p.description.clone(), _ => String::new() };
                        if !desc.is_empty() { kit::text_block(ui, &desc, kit::BODY, t.text2, 0.0); }
                        let origin = match (&id, &repo) {
                            (None, _) => String::new(),
                            _ if builtin => tr("Built in").to_string(),
                            (_, Some(r)) => crate::trq!("From repository: %1", self.repos.states.iter().find(|s| &s.url == r).map_or_else(|| r.clone(), |s| s.title())),
                            (_, None) => tr("From a folder; reloaded when a file changes").to_string(),
                        };
                        if !origin.is_empty() { ui.label(RichText::new(origin).size(kit::SECOND).color(t.text2)); }
                        if let Some(h) = pkg.as_ref().map(|p| p.image_hosts()).filter(|h| !h.is_empty()) {
                            ui.label(RichText::new(crate::trq!("Loads pictures from: %1", h.join(", "))).size(kit::SECOND).color(t.text2));
                        }
                        if let Some(u) = pkg.as_ref().and_then(|p| p.user_assets.as_ref()).filter(|u| u.wanted > 0) {
                            let line = if u.found == 0 { crate::trq!("Uses fonts, icons and sounds from this computer; none are there yet (%1)", u.dir.display()) }
                                else { crate::trq!("Fonts, icons and sounds on this computer: %1 of %2 found (%3)", u.found, u.wanted, u.dir.display()) };
                            kit::text_block(ui, &line, kit::SECOND, t.text2, 0.0);
                        }
                        let errors = findings.iter().filter(|f| f.error).count();
                        if errors > 0 {
                            let what = if pkg.is_some() { tr("This version has errors; the last good version is used.") } else { tr("This theme has errors and can't be used.") };
                            kit::text_block(ui, what, kit::SECOND, t.at(tok!("listitem-textmissed")), 0.0);
                        }
                        for f in findings.iter().take(12) {
                            kit::text_block(ui, &f.to_string(), kit::SECOND, if f.error { t.at(tok!("listitem-textmissed")) } else { t.text2 }, 0.0);
                        }
                        if findings.len() > 12 { ui.label(RichText::new(crate::trq!("and %1 more (webox --lint-ui shows all)", findings.len() - 12)).size(kit::SECOND).color(t.text2)); }
                        if id.as_deref() == Some(crate::extras::themes::NIGHT_CHAT) {
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(tr("Home icon:")).size(kit::SECOND).color(t.text2));
                                let cur = self.home_icon().to_string();
                                for (v, label) in HOME_ICONS {
                                    if ui.selectable_label(cur == v, RichText::new(tr(label)).size(kit::SECOND)).clicked() && cur != v { act = Some(Do::HomeIcon(v)); }
                                }
                            });
                        }
                        if id.as_deref() == Some(crate::extras::themes::DISCORD) {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                if self.themes.import.is_some() { ui.label(RichText::new(tr("Getting Discord's look\u{2026}")).size(kit::SECOND).color(t.text2)); return; }
                                if kit::pill(ui, t, tr("Re-import"), true, !self.repos.sample).on_hover_text(tr("Download Discord's font, icons and sounds from discord.com again.")).clicked() { act = Some(Do::Import); }
                                ui.add_space(8.0);
                                if kit::pill(ui, t, tr("Remove imported files"), true, true).clicked() { act = Some(Do::RemoveImport); }
                            });
                            if on { self.discord_scheme_picker(ui, t); }
                        }
                        let Some(id) = id.clone().filter(|_| !builtin) else { return };
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if let Some((v, f)) = &job {
                                ui.label(RichText::new(crate::trq!("Loading v%1 …", v)).size(kit::SECOND).color(t.text2));
                                crate::ui::theme::decor::progress(ui, *f, 140.0);
                                return;
                            }
                            if let Some(u) = &update { if kit::pill(ui, t, &crate::trq!("Update to v%1", u.plugin.version), true, true).clicked() { act = Some(Do::Install(Box::new(u.clone()))); } ui.add_space(8.0); }
                            if repo.is_some() { if kit::pill(ui, t, tr("Uninstall"), true, true).clicked() { act = Some(Do::Uninstall(id.clone())); } }
                            else if kit::pill(ui, t, tr("Reload"), true, true).clicked() { act = Some(Do::Reload(id.clone())); }
                        });
                    });
                });
            });
        }
        // The patches over the theme, in order (patch packages that are added, and design plugins); a later one wins.
        let order = patch_order(&self.settings[PATCHES], |id| self.themes.patch_pkg(id).is_some(), &self.themes.design);
        if !order.is_empty() {
            let names: Vec<String> = order.iter().map(|r| match r {
                PatchRef::Package(id) => self.themes.patch_pkg(id).map_or_else(|| id.clone(), |p| p.name.clone()),
                PatchRef::Plugin(k) => self.plugins.list.iter().find(|e| &e.key == k).map_or_else(|| k.clone(), |e| e.name.clone()),
            }).collect();
            ui.add_space(12.0);
            kit::section(ui, t, tr("Theme patches"), tr("Applied over the theme in this order; a later patch wins. Design plugins are switched on and off on the Plugins page."), false, |ui| {
                let n = names.len();
                for (i, name) in names.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).size(kit::BODY).color(t.text1));
                        ui.add_space(8.0);
                        if kit::pill(ui, t, tr("Move up"), true, i > 0).clicked() { act = Some(Do::MovePatch(i, true)); }
                        if kit::pill(ui, t, tr("Move down"), true, i + 1 < n).clicked() { act = Some(Do::MovePatch(i, false)); }
                    });
                }
            });
        }
        self.available_themes(ui, t, &mut act);
        match act {
            Some(Do::HomeIcon(v)) => {
                if !self.settings[THEME_SETTINGS].is_object() { self.settings[THEME_SETTINGS] = json!({}); }
                self.settings[THEME_SETTINGS][crate::extras::themes::NIGHT_CHAT]["home_icon"] = json!(v);
                self.themes.gen += 1;
                system::save_settings(&self.cfg, &self.settings);
            }
            Some(Do::Import) => self.start_discord_import(true, now),
            Some(Do::RemoveImport) => {
                let n = crate::extras::themes::import_discord::remove(&self.themes.user_root.join(crate::extras::themes::DISCORD));
                self.themes.reload(crate::extras::themes::DISCORD);
                self.toast(crate::trq!("Removed %1 imported files.", n), now);
            }
            Some(Do::Use(id)) => self.use_theme(id, now),
            Some(Do::Patch(id, add)) => {
                let mut v: Vec<String> = self.settings[PATCHES].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|s| *s != id).map(String::from).collect();
                if add { v.push(id); }
                self.set_patches(v);
            }
            Some(Do::MovePatch(i, up)) => {
                let mut v: Vec<String> = order.iter().map(PatchRef::key).collect();
                v.swap(i, if up { i - 1 } else { i + 1 });
                self.set_patches(v);
            }
            Some(Do::Uninstall(id)) => match self.themes.uninstall(&id) {
                Ok(()) => { if self.themes.active.is_none() && self.settings[ACTIVE] == json!(id) { self.use_theme(None, now); } self.toast(crate::trq!("%1 uninstalled", id), now) }
                Err(e) => self.toast(format!("{id}: {e}"), now),
            },
            Some(Do::Install(a)) => if let Err(e) = self.repos.start_install(&a) { self.toast(format!("{}: {e}", a.plugin.name), now) },
            Some(Do::Reload(id)) => { self.themes.reload(&id); }
            Some(Do::Folder(d)) => {
                self.settings[DEV] = json!(d.as_ref().map(|d| d.to_string_lossy().to_string()).unwrap_or_default());
                let had = self.themes.active.clone();
                if let Some(id) = self.themes.set_dev(d, Some(ui.ctx())) {
                    if self.themes.entries.get(&id).is_some_and(|e| e.pkg.is_some()) { self.use_theme(Some(id), now); }
                } else if had.is_some() && self.themes.active.is_none() { self.use_theme(None, now); }
                system::save_settings(&self.cfg, &self.settings);
            }
            None => {}
        }
    }

    /// Stores the patch order and resolves the theme again.
    fn set_patches(&mut self, v: Vec<String>) {
        self.settings[PATCHES] = json!(v);
        self.theme_cache = None;
        if self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); }
    }

    /// The themes the repositories offer, with Install / Update / progress.
    fn available_themes(&mut self, ui: &mut egui::Ui, t: &Th, act: &mut Option<Do>) {
        let mut list: Vec<Avail> = self.repos.available().into_iter().filter(|a| a.plugin.kind == index::Kind::Theme).collect();
        list.sort_by(|a, b| b.official.cmp(&a.official).then(a.plugin.name.to_lowercase().cmp(&b.plugin.name.to_lowercase())));
        kit::section(ui, t, tr("Available themes"), tr("From the repositories listed under Settings > Plugins > Available."), false, |ui| {
            if list.is_empty() { kit::text_block(ui, tr("No themes found in the repositories."), kit::BODY, t.text2, 0.0); }
        });
        let k = kit::tok(t);
        for a in list {
            let p = &a.plugin;
            let have = self.themes.installed.iter().find(|i| i.pkg == p.pkg).map(|i| i.version.clone());
            let job = self.repos.job(&p.pkg).map(|j| (j.version.clone(), j.fraction()));
            ui.add_space(12.0);
            egui::Frame::default().stroke(Stroke::new(1.0_f32, k.border)).corner_radius(8.0).inner_margin(12).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_enabled_ui(a.compat.is_ok(), |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        if let Some((v, f)) = &job {
                            crate::ui::theme::decor::progress(ui, *f, 120.0);
                            ui.label(RichText::new(format!("v{v}")).size(kit::SECOND).color(t.text2));
                        } else if a.compat.is_ok() {
                            let (label, enabled) = match &have {
                                Some(h) if index::newer(&p.version, h) => (tr("Update"), true),
                                Some(_) => (tr("Installed"), false),
                                None => (tr("Install"), true),
                            };
                            if kit::pill(ui, t, label, true, enabled && a.installable && !self.repos.sample).clicked() { *act = Some(Do::Install(Box::new(a.clone()))); }
                        }
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(&p.name).font(F::Subtitle.semibold()).color(t.text1));
                                let authors = if p.authors.is_empty() { String::new() } else { format!(" · {}", p.authors.join(", ")) };
                                ui.label(RichText::new(format!("v{}{authors}", p.version)).size(kit::SECOND).color(t.text2));
                            });
                            if !p.description.is_empty() { kit::text_block(ui, &p.description, kit::BODY, t.text2, 0.0); }
                            if !a.official { ui.label(RichText::new(crate::trq!("%1 (not official)", a.repo_title)).size(kit::SECOND).color(t.at(tok!("listitem-textmissed")))); }
                            if let Err(why) = &a.compat { kit::text_block(ui, &crate::trq!("Not compatible: %1", why), kit::SECOND, t.text2, 0.0); }
                            let warn = match a.trust {
                                Trust::Unsigned => tr("Unsigned repository: Webox can't check that this list comes from its publisher."),
                                Trust::BadSignature => tr("The repository's signature is invalid: the list may have been changed by someone else."),
                                Trust::Signed | Trust::NotChecked => "",
                            };
                            if !warn.is_empty() {
                                let more = if a.installable { "" } else { tr("Allow unsigned repositories under Settings > Plugins to install it.") };
                                kit::text_block(ui, &format!("{warn} {more}"), kit::SECOND, t.at(tok!("listitem-textmissed")), 0.0);
                            }
                        });
                    });
                });
            });
        }
    }

    /// A package's preview picture as a texture, made once (a remote one once it has arrived).
    fn theme_preview(&mut self, ctx: &egui::Context, key: String, img: &Image) -> Option<egui::TextureHandle> {
        let id = egui::Id::new(("theme-preview", &key));
        if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) { return Some(t); }
        let bytes = self.themes.image(img, ctx)?;
        let rgba = image::load_from_memory(&bytes).ok()?.thumbnail(480, 300).to_rgba8();
        let tex = ctx.load_texture(key, egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], &rgba), Default::default());
        ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
        Some(tex)
    }
}

#[cfg(test)]
mod scheme_tests {
    use super::*;
    use crate::extras::themes::discord_schemes::from_json;

    /// The picker shows the stored scheme while Discord's client has it, else Discord's "Dark" (the theme's own look), and
    /// nothing while no scheme was found.
    #[test]
    fn the_picker_shows_the_stored_scheme_or_discords_dark() {
        let s = from_json(&serde_json::from_str(include_str!("../../../tests/fixtures/discord/schemes.json")).unwrap());
        assert_eq!(chosen_scheme(Some("test_ember"), &s), Some("test_ember"));
        assert_eq!(chosen_scheme(None, &s), Some("dark"));
        assert_eq!(chosen_scheme(Some("gone_since"), &s), Some("dark"), "a scheme Discord dropped: the default");
        assert_eq!(chosen_scheme(Some("light"), &[]), None);
        let no_dark: Vec<_> = s.iter().filter(|x| x.id != "dark").cloned().collect();
        assert_eq!(chosen_scheme(None, &no_dark), None);
    }

    /// The app icon in use: the stored one while Discord's client has it; Webox's own for none, "webox" or one Discord dropped.
    #[test]
    fn the_app_icon_is_the_stored_one_or_webox() {
        use crate::extras::themes::discord_app_icons::AppIcon;
        let icons: Vec<AppIcon> = ["default", "sample_stripes"].iter().map(|id| AppIcon { id: id.to_string(), name: id.to_string(), png: Default::default() }).collect();
        assert_eq!(chosen_app_icon(Some("sample_stripes"), &icons).map(|i| i.id.as_str()), Some("sample_stripes"));
        assert!(chosen_app_icon(None, &icons).is_none());
        assert!(chosen_app_icon(Some(WEBOX_ICON), &icons).is_none());
        assert!(chosen_app_icon(Some("gone_since"), &icons).is_none());
        assert!(chosen_app_icon(Some("default"), &[]).is_none());
    }
}
