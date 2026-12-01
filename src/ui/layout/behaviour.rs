//! The behaviour suite over layouts (docs/theming-engine.md, "Testing"): the same checks against the built-in layout, the
//! built-in Night Chat theme and the in-tree example themes (`themes/`), so a layout-specific failure shows up as a bug in
//! the engine or a contract. Every page, three window sizes from 1100 pt, the list shown and hidden: the solve stays inside the window
//! with no overlapping components, the chat and the list are both on the messaging page (selection sync), Settings and the
//! pages stay reachable, and the call surfaces always have a stage (and the participants panel while it is open).
//! CI runs it with the rest of the tests (`cargo test`, also as its own step: `behaviour::`).
use super::*;
use eframe::egui::{pos2, Rect};

const PAGES: [&str; 8] = ["messaging", "meetings", "calls", "whiteboards", "contacts", "teams", "voicemail", "settings"];
/// Window sizes from the medium class up (a smaller window clips the conversation in every layout, as the app does).
const SIZES: [(f32, f32); 3] = [(1100.0, 700.0), (1280.0, 800.0), (1920.0, 1080.0)];

/// The layouts the suite runs against: (name, layout JSON).
fn layouts() -> Vec<(String, String)> {
    let mut v = vec![("webex-default".to_string(), DEFAULT_LAYOUT.to_string())];
    for (p, f) in crate::extras::themes::builtin() {
        assert!(f.is_empty(), "built-in theme findings: {f:?}");
        let p = p.unwrap();
        if let Some(l) = p.layout { v.push((p.id, l)); }
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
    for e in std::fs::read_dir(&dir).unwrap().flatten() {
        let (p, f) = crate::extras::themes::package::load(&crate::extras::themes::Source::Dir(e.path()));
        assert!(f.is_empty(), "themes/{}: {f:?}", e.file_name().to_string_lossy());
        let p = p.unwrap();
        if let Some(l) = p.layout { if !v.iter().any(|x| x.0 == p.id) { v.push((p.id, l)); } }
    }
    v
}

struct E<'a> { c: &'a Compiled, page: &'a str, list_hidden: bool, width: &'a str, roster: bool }
impl Env for E<'_> {
    fn key(&self, k: usize) -> KeyVal<'_> {
        match self.c.keys[k].as_str() {
            "nav.page" => KeyVal::Str(self.page),
            "ui.list_hidden" => KeyVal::Bool(self.list_hidden),
            "window.width_class" => KeyVal::Str(self.width),
            "panel.roster.open" => KeyVal::Bool(self.roster),
            _ => KeyVal::None,
        }
    }
    fn len(&self, n: usize) -> f32 {
        match self.c.lens[n].as_str() { "metrics.header_h" => 48.0, "rail.width" => 64.0, "list.width" => 300.0, "settings.nav_width" => 240.0, _ => 0.0 }
    }
}

fn width_class(w: f32) -> &'static str { if w < 720.0 { "narrow" } else if w < 1100.0 { "medium" } else { "wide" } }

#[test]
fn every_layout_behaves_the_same() {
    let all = layouts();
    assert!(all.iter().any(|l| l.0 == crate::extras::themes::NIGHT_CHAT), "the suite runs against Night Chat");
    for (name, json) in &all {
        let (_, c) = load(json).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let mut out = vec![];
        for page in PAGES {
            for (w, h) in SIZES {
                for list_hidden in [false, true] {
                    let area = Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::vec2(w, h));
                    c.solve(area, &E { c: &c, page, list_hidden, width: width_class(w), roster: false }, &mut out);
                    let at = format!("{name}, page {page}, {w}x{h}, list hidden {list_hidden}");
                    let comps: Vec<(Component, Rect)> = out.iter().filter_map(|p| match p { Placed::Component(c, r, _) => Some((*c, *r)), _ => None }).collect();
                    let placed = |x: Component| comps.iter().any(|c| c.0 == x);
                    // Inside the window, and no two components on top of each other.
                    for (comp, r) in &comps {
                        assert!(area.expand(0.5).contains_rect(*r) && r.width() >= 0.0 && r.height() >= 0.0, "{at}: {} at {r:?}", comp.id());
                    }
                    for (i, a) in comps.iter().enumerate() {
                        for b in &comps[i + 1..] { assert!(a.1.intersect(b.1).area() < 1.0, "{at}: {} overlaps {}", a.0.id(), b.0.id()); }
                    }
                    // Navigation and Settings are always reachable (the rail has the gear and the pages). Settings drawn as a
                    // layer over the window (`settings_page` variant `frame: overlay`) leads back with its close button and Esc.
                    let overlay = page == "settings" && out.iter().any(|p| matches!(p, Placed::Component(Component::SettingsPage, _, n)
                        if c.variant(*n, Component::SettingsPage, "frame") == "overlay"));
                    assert!(overlay || placed(Component::Rail), "{at}: no rail");
                    match page {
                        // Selection sync needs the chat, and the list unless the person hid it.
                        "messaging" => {
                            assert!(placed(Component::Conversation), "{at}: no conversation");
                            assert!(list_hidden || placed(Component::SpaceList), "{at}: no space list");
                        }
                        "settings" => assert!(placed(Component::SettingsPage) && placed(Component::SettingsNav), "{at}: settings"),
                        // Every other page shows something: the page itself or the layout's own views there.
                        _ => assert!(placed(Component::Page) || out.iter().any(|p| matches!(p, Placed::View(..))), "{at}: empty page"),
                    }
                }
            }
        }
        // The call surfaces: a stage always, the participants panel while it is open.
        let m = main::Main::new(c);
        for s in [Surface::CallWindow, Surface::Dock, Surface::Inline] {
            let sc = m.surface(s).unwrap_or_else(|| panic!("{name}: no {} surface", s.key()));
            for roster in [false, true] {
                let area = Rect::from_min_size(pos2(0.0, 40.0), eframe::egui::vec2(1000.0, 660.0));
                sc.solve(area, &E { c: sc, page: "messaging", list_hidden: false, width: "medium", roster }, &mut out);
                assert!(out.iter().any(|p| matches!(p, Placed::Component(Component::CallStage, r, _) if r.width() > 0.0)), "{name}: {} without a stage", s.key());
                if s == Surface::CallWindow && roster {
                    assert!(out.iter().any(|p| matches!(p, Placed::Component(Component::CallRoster, ..))), "{name}: the open participants panel has no place");
                }
            }
        }
    }
}
