//! The colour schemes against hand-made samples in the shape of Discord's files (`tests/fixtures/discord/schemes-sample.*`:
//! made-up colours and names, no Discord data).
use super::*;

const CSS: &str = include_str!("../../../../tests/fixtures/discord/schemes-sample.css");
const JS: &str = include_str!("../../../../tests/fixtures/discord/schemes-sample.js");
const SCHEMES: &str = include_str!("../../../../tests/fixtures/discord/schemes.json");

fn rgb(r: u8, g: u8, b: u8) -> Color32 { Color32::from_rgb(r, g, b) }

#[test]
fn css_colours_are_resolved_through_the_primitives() {
    assert_eq!(parse_colour("#fff"), Some(Color32::WHITE));
    assert_eq!(parse_colour("hsl(0 calc(1*0%) 50%/1)"), Some(rgb(128, 128, 128)));
    assert_eq!(parse_colour("hsl(120 100% 50% / 0.5)"), Some(Color32::from_rgba_unmultiplied(0, 255, 0, 128)));
    assert_eq!(parse_colour("rgb(10 20 30)"), Some(rgb(10, 20, 30)));
    assert_eq!(parse_colour("color-mix(in oklab,#102030 100%,MISSING 0%)"), Some(rgb(0x10, 0x20, 0x30)));
    assert_eq!(parse_colour("linear-gradient(red, blue)"), None);
    let mut v = CssVars::default();
    v.add(CSS);
    assert!(v.complete());
    // var() chains through :root, `.visual-refresh` overriding it, the saturation calc, and color-mix without a custom theme
    assert_eq!(v.resolve("dark", "background-base-lowest"), Some(rgb(64, 64, 64)), "grey-20 as .visual-refresh has it (25 %)");
    assert_eq!(v.resolve("darker", "background-base-lowest"), Some(rgb(26, 26, 26)), "not the @supports block");
    assert_eq!(v.resolve("light", "text-muted"), Some(Color32::from_rgba_unmultiplied(0, 128, 255, 128)));
    assert_eq!(v.resolve("darker", "border-subtle"), Some(Color32::from_rgba_unmultiplied(230, 230, 230, 64)));
    assert_eq!(v.resolve("midnight", "background-base-lowest"), Some(Color32::BLACK));
    assert_eq!(v.resolve("dark", "no-such-variable"), None);
    // overlays: the factors found, Discord's for the rest
    let o = v.overlay(false);
    assert_eq!((o.lowest, o.chat, o.lower), (0.6, 0.5, Overlay::DARK.lower));
    assert_eq!(v.overlay(true), Overlay::LIGHT);
    // a file without the theme classes adds nothing
    let mut e = CssVars::default();
    e.add(".x{color:red}");
    assert!(!e.complete());
}

#[test]
fn gradient_presets_are_read_from_the_script() {
    let mut tokens = BTreeMap::new();
    gradient_tokens(JS, &mut tokens);
    assert_eq!(tokens.len(), 6);
    let p = presets(JS, &tokens);
    assert_eq!(p.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["SAMPLE_DAWN", "SAMPLE_NIGHT"], "the one with a missing colour token is left out");
    assert!(p[0].light && !p[1].light, "theme: l.NJ.LIGHT, and `_` bound to l.NJ.DARK");
    assert_eq!(p[0].gradient, Gradient { stops: vec![(rgb(0xff, 0x88, 0), 10.0), (rgb(0, 0x88, 0xff), 90.0)], angle: 180.0, midpoint: 40.0 });
    assert_eq!((p[1].gradient.stops.len(), p[1].gradient.angle, p[1].gradient.midpoint), (3, 90.0, 50.0), "no midpoint: the middle");
    assert_eq!(name_of("STRAWBERRY_LEMONADE"), "Strawberry Lemonade");
}

#[test]
fn the_imported_file_round_trips_and_keeps_only_the_mapped_variables() {
    let mut v = CssVars::default();
    v.add(CSS);
    let mut tokens = BTreeMap::new();
    gradient_tokens(JS, &mut tokens);
    let j = to_json(&v, &presets(JS, &tokens)).unwrap();
    let s = from_json(&j);
    assert_eq!(s.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["light", "ash", "dark", "onyx", "sample_dawn", "sample_night"]);
    assert_eq!(s.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Light", "Ash", "Dark", "Onyx", "Sample Dawn", "Sample Night"]);
    assert!(s.iter().all(|s| s.vars.keys().all(|k| wanted().contains(&k.as_str()))));
    assert_eq!(s[1].vars["status-danger"], rgb(0xcc, 0x22, 0x22));
    // a gradient takes its base theme's variables: Light for light ones, Ash for dark ones
    assert_eq!(s[4].vars, s[0].vars);
    assert_eq!(s[5].vars, s[1].vars);
    assert_eq!(s[5].gradient.as_ref().unwrap().1.lowest, 0.6);
    // nothing found: no file
    assert_eq!(to_json(&CssVars::default(), &[]), None);
    // odd entries are left out, never an error
    let bad = serde_json::json!({ "standard": { "dark": { "text-default": "red" } }, "gradients": [
        { "id": "x y", "light": false, "angle": 90, "stops": [["#000000", 0], ["#ffffff", 100]] },
        { "id": "NO_BASE", "light": false, "angle": 90, "stops": [["#000000", 0], ["#ffffff", 100]] },
        { "id": "BACKWARDS", "light": true, "angle": 90, "stops": [["#000000", 80], ["#ffffff", 10]] } ] });
    assert!(from_json(&bad).is_empty());
    assert!(from_json(&serde_json::json!("nonsense")).is_empty());
}

#[test]
fn a_scheme_maps_onto_webox_colours() {
    let s = from_json(&serde_json::from_str(SCHEMES).unwrap());
    let dark = s.iter().find(|s| s.id == "dark").unwrap();
    let m = dark.mode();
    let role = |m: &Mode, r: &str| m.roles.iter().find(|x| x.0 == r).map(|x| x.1);
    assert_eq!(role(&m, "win"), dark.vars.get("background-base-lowest").copied());
    assert_eq!(role(&m, "conv"), dark.vars.get("background-base-lower").copied());
    assert_eq!(role(&m, "text1"), dark.vars.get("text-default").copied());
    // every target is a real role, core token or theme value of the right kind
    for (to, _) in MAP {
        match to {
            To::Role(r) => assert!(crate::ui::theme::ROLES.iter().any(|x| x.0 == *r), "{r}"),
            To::Token(k) => assert!(crate::ui::theme::TokenId::find(k).is_some(), "{k}"),
            To::Value(k) => assert!(crate::ui::theme::values::valid(k, Value::Color(Color32::RED)), "{k}"),
        }
    }
    // a gradient scheme: the surfaces are overlays over the backdrop, the list card has none of its own
    let g = s.iter().find(|s| s.gradient.is_some() && !s.light).unwrap();
    let m = g.mode();
    let o = g.gradient.as_ref().unwrap().1;
    assert_eq!(role(&m, "win"), Some(crate::alpha(Color32::BLACK, o.lowest)));
    assert_eq!(role(&m, "conv"), Some(crate::alpha(Color32::BLACK, o.chat)));
    assert_eq!(role(&m, "card"), Some(Color32::TRANSPARENT));
    assert_eq!(m.roles.iter().filter(|x| x.0 == "win").count(), 1, "replaced, not added");
    let (grad, ink, alpha) = g.backdrop().unwrap();
    assert_eq!((ink, alpha), (Color32::BLACK, o.lowest));
    assert!(grad.stops.len() >= 2);
    assert!(dark.backdrop().is_none());
    let light = s.iter().find(|s| s.gradient.is_some() && s.light).unwrap();
    assert_eq!(light.backdrop().unwrap().1, Color32::WHITE);
}

#[test]
fn only_discords_edges_with_its_colours() {
    let s = from_json(&serde_json::from_str(SCHEMES).unwrap());
    let value = |m: &Mode, k: &str| m.values.iter().filter(|x| x.0 == k).map(|x| x.1).collect::<Vec<_>>();
    // the user panel takes `--border-muted` (Discord's `.panels`), not `--border-subtle`
    assert!(MAP.iter().any(|m| m.0 == To::Value("night.panel.border") && m.1 == "border-muted"));
    assert!(MAP.iter().any(|m| m.0 == To::Value("space_list.border") && m.1 == "app-frame-border"));
    assert!(MAP.iter().any(|m| m.0 == To::Value("member_list.border") && m.1 == "border-subtle"));
    // the profile panel's ring is Discord's `--shadow-border`: white at 8 % in a dark scheme, black at 8 % in the light one
    for sc in s.iter() {
        let ring = if sc.light { Color32::from_black_alpha(20) } else { Color32::from_white_alpha(20) };
        assert_eq!(value(&sc.mode(), "profile_panel.border"), vec![Value::Color(ring)], "{}", sc.id);
    }
    // a gradient scheme: `.custom-theme-background .panels` takes `--app-frame-border`, once
    let mut g = s.iter().find(|s| s.gradient.is_some()).unwrap().clone();
    let frame = Color32::from_rgba_unmultiplied(200, 200, 210, 31);
    g.vars.insert("app-frame-border".into(), frame);
    g.vars.insert("border-muted".into(), Color32::from_rgba_unmultiplied(200, 200, 210, 10));
    assert_eq!(value(&g.mode(), "night.panel.border"), vec![Value::Color(frame)]);
}

#[test]
fn gradients_follow_css() {
    let g = Gradient { stops: vec![(Color32::BLACK, 20.0), (Color32::WHITE, 80.0)], angle: 180.0, midpoint: 50.0 };
    assert_eq!(g.at(0.0), Color32::BLACK);
    assert_eq!(g.at(100.0), Color32::WHITE);
    assert_eq!(g.at(50.0), rgb(128, 128, 128));
    // 180deg runs from top to bottom, 90deg from left to right
    assert!((g.position(100.0, 50.0, 50.0, 0.0) - 0.0).abs() < 1e-3 && (g.position(100.0, 50.0, 50.0, 50.0) - 100.0).abs() < 1e-3);
    let h = Gradient { angle: 90.0, ..g.clone() };
    assert!((h.position(100.0, 50.0, 0.0, 25.0)).abs() < 1e-3 && (h.position(100.0, 50.0, 100.0, 25.0) - 100.0).abs() < 1e-3);
    // the backdrop's picture: an eighth of the window, the colour at each texel's centre
    assert_eq!(crate::ui::theme::backdrop::texels(1280.0, 720.0), (160, 90));
    assert_eq!(crate::ui::theme::backdrop::texels(4.0, 100_000.0), (2, 512));
    let p = crate::ui::theme::backdrop::picture(&g, 100.0, 100.0, 2, 10);
    assert_eq!(p.size, [2, 10]);
    assert_eq!(p.pixels[0], Color32::BLACK);
    assert_eq!(p.pixels[19], Color32::WHITE);
}
