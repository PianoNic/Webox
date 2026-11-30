use super::draw::{show, Host};
use super::*;
use eframe::egui::{self, pos2, Rect};
use serde_json::json;

fn errs(v: Value, allow: Allow) -> Vec<String> { compile(&v, "tree", allow).err().unwrap_or_default().iter().map(|e| e.to_string()).collect() }

#[test]
fn a_tree_compiles_with_tokens_fonts_icons_and_actions() {
    let v = json!({ "row": [
        { "icon": "people-regular", "size": 20, "color": "text2" },
        { "text": "Contacts", "font": "subtitle", "weight": "semibold", "grow": true },
        { "separator": "vertical", "h": 24 },
        { "stack": [{ "icon": "plus-regular", "color": "white" }], "w": 28, "h": 28, "circle": true, "fill": "accent", "hover_fill": "link",
          "action": "space.new", "tooltip": "New message" },
        { "spacer": {} },
        { "text": "Ping", "event": "ping", "fill": "chat_header.call_button.background", "stroke": [1, "sep"], "radius": 8, "pad": [12, 6] } ],
        "gap": 8, "pad": 4 });
    let n = compile(&v, "tree", Allow { events: true }).expect("valid");
    let Kind::Flow { kids, gap, .. } = &n.kind else { panic!() };
    assert_eq!((kids.len(), *gap, n.pad), (6, 8.0, [4.0; 4]));
    assert!(matches!(kids[3].fire.as_deref(), Some(Fire::Host(crate::Act::CreateSpace))));
    assert!(matches!(kids[5].fire.as_deref(), Some(Fire::Event(e)) if e == "ping"));
    assert_eq!(kids[5].pad, [12.0, 6.0, 12.0, 6.0]);
    // ids in pre-order, for the egui ids
    assert_eq!(kids.iter().map(|k| k.id).collect::<Vec<_>>(), [2, 3, 4, 5, 7, 8]);
}

#[test]
fn bad_input_is_refused_with_its_path() {
    let e = errs(json!({ "row": [{ "text": "a", "colour": "red" }, { "icon": "no-such-icon" }, { "text": "b", "color": "#ff0000" },
        { "button": "x" }, { "text": "c", "action": "app.quit" }, { "text": "d", "action": "space.open" }, { "text": "e", "font": "huge" }] }), Allow::default());
    for want in ["tree.row[0].colour: unknown key for text", "tree.row[1].icon: unknown icon", "tree.row[2].color: unknown colour \"#ff0000\"",
        "tree.row[3]: expected one of", "tree.row[4].action: unknown action \"app.quit\"", "tree.row[5].action: unknown action \"space.open\" or missing arguments",
        "tree.row[6].font: unknown font role \"huge\""] {
        assert!(e.iter().any(|x| x.starts_with(want)), "{want} not in {e:#?}");
    }
    // a theme's view cannot send events; one node is one kind
    assert!(errs(json!({ "text": "x", "event": "go" }), Allow::default())[0].contains("unknown key"));
    assert!(errs(json!({ "text": "x", "icon": "plus-regular" }), Allow::default())[0].contains("more than one kind"));
    assert!(errs(json!({ "text": "x", "w": -1 }), Allow::default())[0].contains("tree.w"));
}

#[test]
fn limits_hold() {
    let mut deep = json!({ "text": "x" });
    for _ in 0..MAX_DEPTH { deep = json!({ "column": [deep] }); }
    assert!(errs(deep, Allow::default()).iter().any(|e| e.contains("deeper than 8")));
    let many: Vec<Value> = (0..MAX_NODES).map(|_| json!({ "spacer": {} })).collect();
    assert!(errs(json!({ "column": many }), Allow::default()).iter().any(|e| e.contains("257 nodes")));
    assert!(errs(json!({ "text": "x".repeat(MAX_TEXT + 1) }), Allow::default()).iter().any(|e| e.contains("bytes of text")));
}

#[derive(Default)]
struct Rec { icons: Vec<(&'static str, Rect)>, fired: Vec<Rect> }
impl Host for Rec {
    fn icon(&mut self, _: &egui::Ui, name: &'static str, r: Rect, _: Color32) { self.icons.push((name, r)) }
    fn fire(&mut self, _: &Fire, r: Rect) { self.fired.push(r) }
}

/// Draws `v` into `rect` for one frame (with a click at `click`) and records icons and fired actions.
fn run(v: Value, rect: Rect, click: Option<egui::Pos2>) -> Rec {
    let n = compile(&v, "tree", Allow { events: true }).unwrap();
    let ctx = egui::Context::default();
    let mut rec = Rec::default();
    let t = crate::ui::theme::Th::of(crate::ui::theme::ThemeId::default());
    let frame = |events: Vec<egui::Event>, rec: &mut Rec| {
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(800.0, 600.0))), events, ..Default::default() };
        let _ = ctx.run(input, |ctx| { egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| show(ui, &t, rect, &n, egui::Id::new("t"), rec)); });
    };
    frame(vec![], &mut rec);
    if let Some(p) = click {
        rec = Rec::default();
        let b = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(vec![egui::Event::PointerMoved(p), b(true)], &mut rec);
        frame(vec![b(false)], &mut rec);
    }
    rec
}

#[test]
fn rows_place_fixed_grown_and_centred_children() {
    // 300 x 40 with padding 10: a 20 icon, a growing spacer, two 32 buttons 8 apart with 16 icons.
    let btn = |i: &str| json!({ "stack": [{ "icon": i, "size": 16 }], "w": 32, "h": 32, "action": "settings.open" });
    let v = json!({ "row": [{ "icon": "people-regular", "size": 20 }, { "spacer": {} }, btn("plus-regular"), btn("more-regular")], "gap": 8, "pad": 10 });
    let r = run(v.clone(), Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(300.0, 40.0)), None);
    assert_eq!(r.icons[0], ("people-regular", Rect::from_min_size(pos2(110.0, 60.0), egui::vec2(20.0, 20.0))));
    // the buttons end at the padding: 400 - 10 = 390, 32 wide, 8 apart; vertically centred (70 - 16)
    assert_eq!(r.icons[1].1, Rect::from_center_size(pos2(390.0 - 32.0 - 8.0 - 16.0, 70.0), egui::vec2(16.0, 16.0)));
    assert_eq!(r.icons[2].1, Rect::from_center_size(pos2(390.0 - 16.0, 70.0), egui::vec2(16.0, 16.0)));
    // a click on the last button fires it with its box
    let r = run(v, Rect::from_min_size(pos2(100.0, 50.0), egui::vec2(300.0, 40.0)), Some(pos2(372.0, 70.0)));
    assert_eq!(r.fired, vec![Rect::from_min_size(pos2(358.0, 54.0), egui::vec2(32.0, 32.0))]);
}

#[test]
fn a_click_on_a_child_does_not_fire_its_row() {
    let v = json!({ "row": [{ "spacer": {} }, { "stack": [], "w": 20, "h": 20, "event": "inner" }], "event": "row" });
    let rect = Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(200.0, 20.0));
    assert_eq!(run(v.clone(), rect, Some(pos2(190.0, 10.0))).fired.len(), 1, "only the button");
    assert_eq!(run(v, rect, Some(pos2(50.0, 10.0))).fired, vec![rect], "the row itself");
}

#[test]
fn stacks_anchor_and_offset_their_children() {
    let v = json!({ "stack": [{ "icon": "plus-regular", "size": 10, "anchor": "top_right" }, { "icon": "more-regular", "size": 10, "anchor": "center", "offset": [0, -8] }] });
    let r = run(v, Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(100.0, 50.0)), None);
    assert_eq!(r.icons[0].1, Rect::from_min_size(pos2(90.0, 0.0), egui::vec2(10.0, 10.0)));
    assert_eq!(r.icons[1].1, Rect::from_center_size(pos2(50.0, 17.0), egui::vec2(10.0, 10.0)));
}
