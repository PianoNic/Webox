//! The self panel's device menus (WebCord and Discord: the chevrons beside the microphone and headphones buttons, action
//! `menu.audio`). Input: "Input device" (a submenu of the microphones as radio rows, "System default" first with the actual
//! default's name under it), "Input profile" (a submenu of Smart Audio's microphone modes), "Voice settings" (Settings >
//! Audio). Output: "Output device" (the speakers), an "Output volume" slider, "Voice settings". They change the same saved
//! choice as Settings > Audio (`audio_input`, `audio_output`, `audio_volume`, `smart_mic`), and a running call follows at
//! once. Webex has no microphone level setting, so there is no input volume. Submenus open when their row is hovered or
//! clicked.
use crate::*;
use crate::media::audio::{Dev, SmartMic};
use super::menu::{self, Align, Entry, Item, Side};

/// Where the widget that opened a menu is (egui temp data): the menu opens above it.
pub(crate) const ANCHOR: &str = "audio-menu-anchor";
pub(crate) const INPUT: &str = "audio-in";
pub(crate) const OUTPUT: &str = "audio-out";
const IN_DEV: &str = "audio-in-dev";
const IN_PROFILE: &str = "audio-in-profile";
const OUT_DEV: &str = "audio-out-dev";
const SUBS: [&str; 3] = [IN_DEV, IN_PROFILE, OUT_DEV];
/// Where the self panel was drawn last (egui temp data; ui/messaging.rs).
pub(crate) const PANEL_RECT: &str = "self-panel-rect";

/// The devices a screenshot shows.
fn sample_devices() -> (Vec<Dev>, Vec<Dev>) {
    let d = |n: &str, default: bool| Dev { name: n.into(), default };
    (vec![d("Microphone (USB Audio Device)", true), d("Headset Microphone (Wireless Headset)", false)],
     vec![d("Speakers (Realtek High Definition Audio)", true), d("Headphones (Wireless Headset)", false)])
}

/// Smart Audio's microphone modes with their labels (as on the Smart Audio page).
fn profiles() -> [(SmartMic, &'static str); 4] {
    [(SmartMic::Auto, tr("Auto")), (SmartMic::Off, tr("Off")), (SmartMic::Voice, tr("Voice only")), (SmartMic::All, tr("All noise"))]
}

/// What a device choice shows: the device's name, "System default" for the empty choice.
fn shown(cur: &str) -> String { if cur.is_empty() { tr("System default").to_string() } else { cur.to_string() } }

/// The device rows of a submenu: "System default" (the actual default's name as its second line), then each device; the
/// chosen one is the selected radio. A saved device that is not connected stays listed, disabled. Ids are `<prefix>:<name>`.
pub(crate) fn device_rows(list: &[Dev], cur: &str, prefix: &str) -> Vec<Entry> {
    let mut def = Item::new(&format!("{prefix}:"), tr("System default")).radio(cur.is_empty());
    if let Some(d) = list.iter().find(|d| d.default) { def = def.sub(d.name.clone()); }
    let mut v = vec![def.entry()];
    for d in list { v.push(Item::new(&format!("{prefix}:{}", d.name), d.name.clone()).radio(cur == d.name).entry()); }
    if !cur.is_empty() && !list.iter().any(|d| d.name == cur) { v.push(Item::new("none", crate::trq!("%1 (not connected)", cur)).disabled().radio(true).entry()); }
    v
}

impl App {
    /// Opens (or closes) the input or output menu above `at` (`menu.audio`).
    pub(crate) fn audio_menu_toggle(ctx: &egui::Context, input: bool, at: Option<Rect>) {
        if let Some(r) = at { ctx.data_mut(|d| d.insert_temp(egui::Id::new(ANCHOR), r)); }
        let (k, other) = if input { (INPUT, OUTPUT) } else { (OUTPUT, INPUT) };
        menu::menu_close(ctx, other);
        menu::menu_toggle(ctx, k);
        for s in SUBS { menu::menu_close(ctx, s); }
    }

    /// Draws the open device menu and its submenu, and applies what was picked.
    pub(crate) fn audio_menus(&mut self, ctx: &egui::Context, t: &Th, now: f64) {
        let input = menu::menu_is_open(ctx, INPUT);
        if !input && !menu::menu_is_open(ctx, OUTPUT) { for s in SUBS { menu::menu_close(ctx, s); } return }
        // Screenshots list made-up devices (the machine's own would differ between runs).
        let (ins, outs) = if self.shot.is_some() { sample_devices() } else { self.refresh_devices(now); (self.call.ins.clone(), self.call.outs.clone()) };
        // At the widget that opened it, else above the self panel.
        let anchor = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new(ANCHOR)).or_else(|| d.get_temp::<Rect>(egui::Id::new(PANEL_RECT)))).unwrap_or(Rect::NOTHING);
        let mut c = self.choice();
        let before = c.clone();
        let k = if input { INPUT } else { OUTPUT };
        let voice = Item::new("voice", tr("Voice settings")).icon("settings-regular").entry();
        let items = if input {
            let mode = profiles().into_iter().find(|p| p.0 == c.smart).map_or("", |p| p.1);
            vec![Item::new("dev", tr("Input device")).sub(shown(&c.input)).submenu().entry(), Item::new("profile", tr("Input profile")).sub(mode).submenu().entry(), Entry::Sep, voice]
        } else {
            vec![Item::new("dev", tr("Output device")).sub(shown(&c.output)).submenu().entry(), Entry::Slider { id: "vol".into(), label: tr("Output volume").into(), value: c.volume }, Entry::Sep, voice]
        };
        let picked = menu::webex_menu(ctx, &mut self.icons, t, k, anchor, Side::Above, Align::Left, false, &items);
        let mut volume_drag = false;
        match picked.as_deref() {
            Some("voice") => self.act(Act::SettingsAt(super::settings::nav::Page::Audio), ctx),
            Some(v) if v.starts_with("vol=") => { if let Ok(x) = v[4..].parse::<f32>() { c.volume = x.clamp(0.0, 1.0); volume_drag = true; } }
            Some("dev") | Some("profile") => menu::menu_open(ctx, k), // a submenu's row: the menu stays, its submenu opens below
            _ => {}
        }
        // The submenu of the hovered (or clicked) row; another row closes it.
        let subs: &[(&str, &str)] = if input { &[("dev", IN_DEV), ("profile", IN_PROFILE)] } else { &[("dev", OUT_DEV)] };
        let hover = ctx.input(|i| i.pointer.hover_pos());
        let on_row = |id: &str| menu::menu_item_rect(ctx, k, id).is_some_and(|r| hover.is_some_and(|p| r.contains(p)) || picked.as_deref() == Some(id));
        if menu::menu_is_open(ctx, k) {
            let hot = subs.iter().find(|(id, _)| on_row(id)).map(|s| s.1);
            let other_row = ["voice", "vol"].iter().any(|id| on_row(id));
            if let Some(s) = hot { for x in SUBS { if x != s { menu::menu_close(ctx, x) } } menu::menu_open(ctx, s); }
            else if other_row { for x in SUBS { menu::menu_close(ctx, x) } }
        }
        for (row, sub) in subs {
            if !menu::menu_is_open(ctx, sub) { continue }
            let at = menu::menu_item_rect(ctx, k, row).unwrap_or(anchor);
            let rows = match *sub {
                IN_DEV => device_rows(&ins, &c.input, "m"),
                OUT_DEV => device_rows(&outs, &c.output, "s"),
                _ => profiles().iter().map(|(m, l)| Item::new(m.key(), *l).radio(c.smart == *m).entry()).collect(),
            };
            if let Some(id) = menu::webex_menu(ctx, &mut self.icons, t, sub, at, Side::Right, Align::Left, false, &rows) {
                match (*sub, id.split_once(':')) {
                    (IN_DEV, Some(("m", name))) => c.input = name.to_string(),
                    (OUT_DEV, Some(("s", name))) => c.output = name.to_string(),
                    (IN_PROFILE, _) => {
                        let m = SmartMic::from_key(&id);
                        self.settings["smart_mic"] = m.key().into();
                        crate::platform::system::save_settings(&self.cfg, &self.settings);
                        self.apply_smart_mic(m);
                        c.smart = m;
                    }
                    _ => {}
                }
                menu::menu_close(ctx, k);
            }
        }
        if !menu::menu_is_open(ctx, k) { for s in SUBS { menu::menu_close(ctx, s); } }
        // A volume drag reaches the call at once and is written to disk when the button is let go.
        if c != before { if volume_drag { self.set_choice_live(c); } else { self.save_choice(c); } }
        if !input && ctx.input(|i| i.pointer.primary_released()) { crate::platform::system::save_settings(&self.cfg, &self.settings); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_rows_put_the_system_default_first_with_the_real_default_under_it() {
        let list = vec![Dev { name: "Mic A".into(), default: false }, Dev { name: "Mic B".into(), default: true }];
        let rows = device_rows(&list, "", "m");
        let item = |e: &Entry| match e { Entry::Item(i) => i.clone(), _ => panic!("not a row") };
        let first = item(&rows[0]);
        assert_eq!((first.id.as_str(), first.sub.as_deref(), first.radio), ("m:", Some("Mic B"), Some(true)));
        assert_eq!(item(&rows[2]).radio, Some(false));
        // A saved device that is unplugged stays, disabled and selected.
        let rows = device_rows(&list, "Old mic", "m");
        let last = item(rows.last().unwrap());
        assert!(!last.enabled && last.radio == Some(true));
        assert_eq!(item(&rows[0]).radio, Some(false));
    }
}
