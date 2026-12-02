use super::*;
use eframe::egui::{pos2, Rect};

/// State and lengths for a solve, by name.
struct E<'a> { c: &'a Compiled, keys: Vec<(&'a str, KeyVal<'a>)>, lens: Vec<(&'a str, f32)> }
impl Env for E<'_> {
    fn key(&self, k: usize) -> KeyVal<'_> { self.keys.iter().find(|x| x.0 == self.c.keys[k]).map_or(KeyVal::None, |x| x.1) }
    fn len(&self, n: usize) -> f32 { self.lens.iter().find(|x| x.0 == self.c.lens[n]).map_or(0.0, |x| x.1) }
}

fn default_env<'a>(c: &'a Compiled, page: &'a str, list_hidden: bool) -> E<'a> {
    E { c, keys: vec![("nav.page", KeyVal::Str(page)), ("ui.list_hidden", KeyVal::Bool(list_hidden))],
        lens: vec![("metrics.header_h", 44.8), ("rail.width", 60.8), ("list.width", 367.0), ("settings.nav_width", 280.0)] }
}

fn component(out: &[Placed], c: Component) -> Option<Rect> {
    out.iter().find_map(|p| match p { Placed::Component(x, r, _) if *x == c => Some(*r), _ => None })
}

#[test]
fn the_default_layout_loads_and_places_the_webex_arrangement() {
    let (l, c) = load(DEFAULT_LAYOUT).expect("the built-in layout is valid");
    assert_eq!(l.id, "webex-default");
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 720.0));
    let mut out = vec![];
    c.solve(area, &default_env(&c, "messaging", false), &mut out);
    assert_eq!(component(&out, Component::Header), Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 44.8))));
    assert_eq!(component(&out, Component::Rail), Some(Rect::from_min_max(pos2(0.0, 44.8), pos2(60.8, 720.0))));
    assert_eq!(component(&out, Component::SpaceList), Some(Rect::from_min_max(pos2(60.8, 44.8), pos2(427.8, 720.0))));
    assert_eq!(component(&out, Component::Conversation), Some(Rect::from_min_max(pos2(431.8, 44.8), pos2(1200.0, 720.0))));
    // Cards come before what they hold, components in tree order (the Tab order).
    let order: Vec<_> = out.iter().map(|p| match p { Placed::Component(c, _, _) => c.id(), Placed::Card(_) => "card", Placed::View(..) => "view" }).collect();
    assert_eq!(order, ["header", "rail", "card", "space_list", "card", "conversation"]);
}

#[test]
fn switches_and_conditions_follow_the_state() {
    let (_, c) = load(DEFAULT_LAYOUT).unwrap();
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 720.0));
    let mut out = vec![];
    // The list hidden: the conversation takes the whole content area.
    c.solve(area, &default_env(&c, "messaging", true), &mut out);
    assert_eq!(component(&out, Component::SpaceList), None);
    assert_eq!(component(&out, Component::Conversation), Some(Rect::from_min_max(pos2(60.8, 44.8), pos2(1200.0, 720.0))));
    c.solve(area, &default_env(&c, "settings", false), &mut out);
    assert_eq!(component(&out, Component::SettingsNav), Some(Rect::from_min_max(pos2(60.8, 44.8), pos2(340.8, 720.0))));
    assert_eq!(component(&out, Component::SettingsPage), Some(Rect::from_min_max(pos2(344.8, 44.8), pos2(1200.0, 720.0))));
    c.solve(area, &default_env(&c, "calls", false), &mut out);
    assert_eq!(component(&out, Component::Page), Some(Rect::from_min_max(pos2(60.8, 44.8), pos2(1200.0, 720.0))));
    assert_eq!(component(&out, Component::Conversation), None);
}

#[test]
fn preferred_sizes_are_clamped_and_named_lengths_follow_the_caller() {
    let (_, c) = load(DEFAULT_LAYOUT).unwrap();
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 720.0));
    let mut out = vec![];
    let mut e = default_env(&c, "messaging", false);
    e.lens[2].1 = 900.0; // a stored list width beyond the maximum
    e.lens[1].1 = 196.0; // the wide rail
    c.solve(area, &e, &mut out);
    assert_eq!(component(&out, Component::Rail).unwrap().width(), 196.0);
    assert_eq!(component(&out, Component::SpaceList).unwrap().width(), 400.0);
}

#[test]
fn solving_reuses_the_buffer() {
    let (_, c) = load(DEFAULT_LAYOUT).unwrap();
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 720.0));
    let mut out = Vec::with_capacity(16);
    let p = out.as_ptr();
    for _ in 0..3 { c.solve(area, &default_env(&c, "messaging", false), &mut out); }
    assert_eq!(out.as_ptr(), p);
}

fn errors(json: &str) -> Vec<String> { load(json).err().unwrap_or_default().iter().map(|e| e.to_string()).collect() }

#[test]
fn findings_name_the_json_path() {
    let e = errors(r#"{"schema":"webox-ui-layout/1","id":"x","surfaces":{"main":{"dock":"top","child":{"slot":"headr"},"rest":{"slot":"page"}}}}"#);
    assert!(e.iter().any(|m| m.starts_with("surfaces.main.child.slot: unknown component")), "{e:?}");
    let e = errors(r#"{"schema":"webox-ui-layout/1","id":"x","surfaces":{"main":{"slot":"page","colour":"red"}}}"#);
    assert!(e.iter().any(|m| m == "surfaces.main.colour: unknown key"), "{e:?}");
    let e = errors(r#"{"schema":"webox-ui-layout/2","id":"x","surfaces":{"main":{"slot":"page"}}}"#);
    assert!(e.iter().any(|m| m.starts_with("schema: unknown schema")), "{e:?}");
    let e = errors(r#"{"schema":"webox-ui-layout/1","id":"x","surfaces":{"main":{"dock":"top","size":{"min":50,"max":10},"child":{"slot":"page"}}}}"#);
    assert!(e.iter().any(|m| m == "surfaces.main.rest: missing"), "{e:?}");
    assert!(e.iter().any(|m| m.contains("min 50 is larger than max 10")), "{e:?}");
    let e = errors("{ not json");
    assert!(e[0].starts_with("line 1 column"), "{e:?}");
}

#[test]
fn required_components_and_variants_are_checked() {
    let e = errors(r#"{"schema":"webox-ui-layout/1","id":"x","surfaces":{"main":{"slot":"page"}}}"#);
    for c in ["header", "rail", "space_list", "conversation", "settings_nav", "settings_page"] {
        assert!(e.iter().any(|m| m.starts_with(&format!("surfaces.main: {c} is not placed"))), "{c}: {e:?}");
    }
    let bad = DEFAULT_LAYOUT.replace("\"labels\": \"when_wide\"", "\"labels\": \"sometimes\"").replace("\"orientation\": \"vertical\"", "\"shape\": \"round\"");
    let e = errors(&bad);
    assert!(e.iter().any(|m| m == "surfaces.main.rest.child: rail.labels has no option \"sometimes\""), "{e:?}");
    assert!(e.iter().any(|m| m.contains("rail has no variant \"shape\" (contract rail@1)")), "{e:?}");
}

#[test]
fn contracts_line_up_with_the_components() {
    for c in Component::ALL {
        let s = c.spec();
        assert_eq!(Component::parse(s.id), Some(c), "{} is at the wrong place in SPECS", s.id);
        assert!(s.version >= 1 && s.min[0] > 0.0 && s.min[1] > 0.0, "{}", s.id);
        for (v, opts) in s.variants { assert!(!opts.is_empty(), "{}.{v} has no options", s.id); }
        if let Need::PartOf(whole) = s.need { assert!(whole.spec().parts.contains(&s.id), "{} is not listed as a part of {}", s.id, whole.id()); }
        for a in s.emits { assert!(a.contains('.'), "{}: action id {a}", s.id); }
    }
}

#[test]
fn every_contract_is_documented() {
    let docs = include_str!("../../../docs/plugins.md");
    // One section per contract, naming its slots and every variant option.
    for c in Component::ALL {
        let head = format!("#### `{}@{}`", c.id(), c.spec().version);
        let Some(at) = docs.find(&head) else { panic!("docs/plugins.md lacks a section {head}") };
        let rest = &docs[at + head.len()..];
        let section = &rest[..rest.find("####").or_else(|| rest.find("</details>")).unwrap_or(rest.len())];
        for s in c.spec().slots { assert!(section.contains(&format!("`{s}`")), "{head}: slot {s} undocumented"); }
        for (v, opts) in c.spec().variants {
            for o in *opts { assert!(section.contains(&format!("`{v}`")) && section.contains(&format!("`{o}`")), "{head}: variant {v} = {o} undocumented"); }
        }
    }
}

#[test]
fn parts_cannot_be_placed_on_their_own_yet() {
    let bad = DEFAULT_LAYOUT.replace(r#""child": { "slot": "conversation" }"#, r#""child": { "slot": "message_list" }"#);
    let e = errors(&bad);
    assert!(e.iter().any(|m| m == "surfaces.main: message_list is drawn by conversation and cannot be placed on its own yet (conversation@1)"), "{e:?}");
}

#[test]
fn the_variants_fixture_loads() {
    let (l, _) = load(include_str!("../../../tests/fixtures/layouts/variants.json")).expect("fixture valid");
    assert_eq!(l.id, "variant-check");
}

fn node_of(out: &[Placed], c: Component) -> u32 {
    out.iter().find_map(|p| match p { Placed::Component(x, _, n) if *x == c => Some(*n), _ => None }).unwrap()
}

#[test]
fn variants_follow_the_placement_and_default_to_the_first_option() {
    let (_, c) = load(DEFAULT_LAYOUT).unwrap();
    let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 720.0));
    let mut out = vec![];
    c.solve(area, &default_env(&c, "messaging", false), &mut out);
    assert_eq!(c.variant(node_of(&out, Component::Rail), Component::Rail, "labels"), "when_wide");
    // Not set in the default layout: the contract's default.
    assert_eq!(c.variant(node_of(&out, Component::SpaceList), Component::SpaceList, "row"), "two_line");
    assert_eq!(c.variant(u32::MAX, Component::SpaceList, "row"), "two_line");
    assert_eq!(c.variant(node_of(&out, Component::SpaceList), Component::SpaceList, "nope"), "");
    let one = DEFAULT_LAYOUT.replace(r#"{ "slot": "space_list" }"#, r#"{ "slot": "space_list", "variants": { "row": "one_line" } }"#)
        .replace(r#""labels": "when_wide""#, r#""labels": "never""#);
    let (_, c) = load(&one).unwrap();
    c.solve(area, &default_env(&c, "messaging", false), &mut out);
    assert_eq!(c.variant(node_of(&out, Component::SpaceList), Component::SpaceList, "row"), "one_line");
    assert_eq!(c.variant(node_of(&out, Component::Rail), Component::Rail, "labels"), "never");
}

#[test]
fn plugin_views_are_leaves_placed_like_components() {
    let json = r#"{ "schema": "webox-ui-layout/1", "id": "v", "surfaces": { "main": {
        "dock": "top", "size": { "pref": 40 }, "child": { "slot": "header" },
        "rest": { "dock": "right", "size": { "pref": 200 }, "child": { "view": "my-plugin/status" },
          "rest": { "dock": "left", "size": { "pref": 60 }, "child": { "slot": "rail" }, "rest": { "split": "row", "items": [
            { "size": { "pref": 300 }, "node": { "slot": "space_list" } }, { "node": { "switch": "nav.page", "cases": {
              "messaging": { "slot": "conversation" },
              "settings": { "split": "row", "items": [{ "node": { "slot": "settings_nav" } }, { "node": { "slot": "settings_page" } }] },
              "*": { "slot": "page" } } } } ] } } } } } }"#;
    let (_, c) = load(json).expect("valid");
    assert_eq!(c.views, ["my-plugin/status"]);
    let mut out = vec![];
    c.solve(Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 600.0)), &default_env(&c, "messaging", false), &mut out);
    assert!(out.contains(&Placed::View(0, Rect::from_min_max(pos2(800.0, 40.0), pos2(1000.0, 600.0)))));
    let Err(errs) = load(&json.replace("my-plugin/status", "no-slash")) else { panic!("refused") };
    assert!(errs.iter().any(|e| e.msg.contains("no view \"no-slash\" in views")), "{errs:?}");
}

/// Solves a call surface with the participants panel open or not.
fn call_solve(c: &Compiled, area: Rect, open: bool) -> Vec<Placed> {
    struct E<'a>(&'a Compiled, bool);
    impl Env for E<'_> {
        fn key(&self, k: usize) -> KeyVal<'_> { if self.0.keys[k] == "panel.roster.open" { KeyVal::Bool(self.1) } else { KeyVal::None } }
        fn len(&self, _: usize) -> f32 { 0.0 }
    }
    let mut out = vec![];
    c.solve(area, &E(c, open), &mut out);
    out
}

#[test]
fn the_built_in_call_surfaces_keep_todays_placement() {
    let m = main::Main::default();
    let cw = m.surface(Surface::CallWindow).expect("every layout has call surfaces");
    let body = Rect::from_min_max(pos2(0.0, 40.0), pos2(1000.0, 700.0));
    // Panel open: 320 pt on the right, the stage takes the rest; closed: the stage takes all.
    let out = call_solve(cw, body, true);
    assert!(out.iter().any(|p| matches!(p, Placed::Component(Component::CallRoster, r, _) if *r == Rect::from_min_max(pos2(680.0, 40.0), body.max))), "{out:?}");
    assert!(out.iter().any(|p| matches!(p, Placed::Component(Component::CallStage, r, _) if *r == Rect::from_min_max(body.min, pos2(680.0, 700.0)))), "{out:?}");
    assert!(call_solve(cw, body, false).iter().any(|p| matches!(p, Placed::Component(Component::CallStage, r, _) if *r == body)));
    let dock = m.surface(Surface::Dock).unwrap();
    assert!(call_solve(dock, body, true).iter().all(|p| !matches!(p, Placed::Component(Component::CallRoster, ..))), "the dock has no panel by default");
}

#[test]
fn a_layout_arranges_the_call_window() {
    let with = DEFAULT_LAYOUT.trim_end().strip_suffix('}').unwrap().trim_end().strip_suffix('}').unwrap().to_string()
        + r#", "call_window": { "dock": "left", "size": { "pref": 300 }, "child": { "slot": "call_roster" },
              "rest": { "slot": "call_stage", "variants": { "arrangement": "grid", "controls": "top", "filmstrip": "bottom" } } } } }"#;
    let (l, c) = load(&with).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(l.call_window.is_some() && l.dock.is_none());
    let m = main::Main::new(c);
    let cw = m.surface(Surface::CallWindow).unwrap();
    let body = Rect::from_min_max(pos2(0.0, 40.0), pos2(1000.0, 700.0));
    let out = call_solve(cw, body, true);
    let stage = out.iter().find_map(|p| match p { Placed::Component(Component::CallStage, r, n) => Some((*r, *n)), _ => None }).unwrap();
    assert_eq!(stage.0, Rect::from_min_max(pos2(300.0, 40.0), body.max));
    assert_eq!([cw.variant(stage.1, Component::CallStage, "arrangement"), cw.variant(stage.1, Component::CallStage, "controls"),
        cw.variant(stage.1, Component::CallStage, "filmstrip"), cw.variant(stage.1, Component::CallStage, "stats")], ["grid", "top", "bottom", "center"]);
    // The dock and the inline call fall back to the built-in ones.
    assert!(m.surface(Surface::Dock).is_some() && m.surface(Surface::Inline).is_some());
}

#[test]
fn the_inline_call_is_a_call_stage_surface_and_a_conversation_variant() {
    // Built in: the stage fills the inline area, tiles in a grid; the default layout keeps the call in its window.
    let m = main::Main::default();
    let inl = m.surface(Surface::Inline).expect("every layout has the inline call surface");
    let area = Rect::from_min_max(pos2(0.0, 60.0), pos2(900.0, 420.0));
    let out = call_solve(inl, area, false);
    let stage = out.iter().find_map(|p| match p { Placed::Component(Component::CallStage, r, n) => Some((*r, *n)), _ => None }).unwrap();
    assert_eq!(stage.0, area);
    assert_eq!(inl.variant(stage.1, Component::CallStage, "arrangement"), "grid");
    assert!(!m.chooses(Component::Conversation, "call", "inline"), "the Webex layout keeps the call window");
    // A layout's own inline surface (a participants panel beside the stage) and the conversation's choice.
    let with = DEFAULT_LAYOUT.replace(r#""child": { "slot": "conversation" }"#, r#""child": { "slot": "conversation", "variants": { "call": "inline" } }"#)
        .trim_end().strip_suffix('}').unwrap().trim_end().strip_suffix('}').unwrap().to_string()
        + r#", "call_inline": { "dock": "right", "size": { "pref": 240 }, "child": { "slot": "call_roster" }, "rest": { "slot": "call_stage" } } } }"#;
    let (l, c) = load(&with).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(l.call_inline.is_some());
    let m = main::Main::new(c);
    assert!(m.chooses(Component::Conversation, "call", "inline"));
    let out = call_solve(m.surface(Surface::Inline).unwrap(), area, true);
    assert!(out.iter().any(|p| matches!(p, Placed::Component(Component::CallRoster, r, _) if r.width() == 240.0)), "{out:?}");
    // An unknown option is refused with its path; a call component stays off the main surface.
    let bad = DEFAULT_LAYOUT.replace(r#""child": { "slot": "conversation" }"#, r#""child": { "slot": "conversation", "variants": { "call": "popup" } }"#);
    assert!(errors(&bad).iter().any(|m| m.contains("conversation.call has no option \"popup\"")), "{:?}", errors(&bad));
    let bad = DEFAULT_LAYOUT.trim_end().strip_suffix('}').unwrap().trim_end().strip_suffix('}').unwrap().to_string()
        + r#", "call_inline": { "slot": "composer" } } }"#;
    assert!(errors(&bad).iter().any(|m| m.contains("composer belongs on surfaces.main")), "{:?}", errors(&bad));
}

#[test]
fn call_components_stay_on_the_call_surfaces() {
    let bad = DEFAULT_LAYOUT.replace(r#""child": { "slot": "conversation" }"#, r#""child": { "slot": "call_stage" }"#);
    assert!(errors(&bad).iter().any(|m| m.contains("call_stage belongs on surfaces.call_window or surfaces.dock")), "{:?}", errors(&bad));
    let no_stage = DEFAULT_LAYOUT.trim_end().strip_suffix('}').unwrap().trim_end().strip_suffix('}').unwrap().to_string()
        + r#", "dock": { "slot": "header" } } }"#;
    let e = errors(&no_stage);
    assert!(e.iter().any(|m| m.contains("header belongs on surfaces.main")) && e.iter().any(|m| m.contains("call_stage is not placed")), "{e:?}");
}
