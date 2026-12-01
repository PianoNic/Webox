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
    let n = compile(&v, "tree", Allow { events: true, ..Default::default() }).expect("valid");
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
    let n = compile(&v, "tree", Allow { events: true, ..Default::default() }).unwrap();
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

// ---------------------------------------------------------------------------------------------------- bindings (D2)

use super::bind::{Env, V};
use super::data::Runtime;
use crate::extras::data::model::Kind as Ent;
use crate::extras::data::query::{self, Path};
use crate::extras::data::store::{Id, Store};
use std::borrow::Cow;

/// A store with three contacts (two online) and their presence.
fn store() -> Store {
    let mut s = Store::default();
    let row = |k: Ent, id: &str, set: &[(&str, Value)]| {
        let mut r = vec![Value::Null; k.def().fields.len()];
        r[0] = json!(id);
        for (f, v) in set { r[k.f(f)] = v.clone(); }
        (id.to_string(), r)
    };
    let mut cs = s.begin();
    let people = [("p1", "Mara Lind", "active"), ("p2", "Jonas Weber", "inactive"), ("p3", "Lina Roth", "active")];
    s.replace(Ent::Person, None, people.iter().map(|(id, n, _)| row(Ent::Person, id, &[("name", json!(n)), ("contact", json!(true)), ("presence", json!(id))])).collect(), &mut cs);
    s.replace(Ent::Presence, None, people.iter().map(|(id, _, st)| row(Ent::Presence, id, &[("person", json!(id)), ("state", json!(st)), ("online", json!(*st == "active"))])).collect(), &mut cs);
    s.replace(Ent::Me, None, vec![row(Ent::Me, "me", &[("person", json!("p1"))])], &mut cs);
    s.commit(&cs);
    s
}

const DATA: &str = r#"{ "scopes": ["me.basic", "people.basic", "people.presence"], "params": { "tab": "online", "q": "" },
    "sources": { "people": "contacts where ($tab == 'all' or presence.online) and name ~ $q sort name" } }"#;

/// A theme's host over a store, without the window.
struct TH<'a> { store: &'a Store, rt: &'a mut Runtime, items: Vec<(Ent, Id)>, avatars: Vec<String>, params: serde_json::Map<String, Value> }
impl Env for TH<'_> {
    fn var(&self, i: u8) -> V<'_> { self.items.get(i as usize).map_or(V::Null, |(k, id)| V::Ref(*k, Cow::Borrowed(&**id))) }
    fn field(&self, i: u8, k: Ent, p: &Path) -> V<'_> {
        let Some((_, id)) = self.items.get(i as usize) else { return V::Null };
        V::of(query::Env { store: self.store, params: &self.params, now_ms: 0 }.resolve(k, id, p), super::bind::target(p))
    }
    fn me(&self, p: Option<&Path>) -> V<'_> { p.map_or(V::Null, |p| V::of(query::Env { store: self.store, params: &self.params, now_ms: 0 }.resolve(Ent::Me, "me", p), super::bind::target(p))) }
    fn host(&self, _: u8, _: u8) -> V<'_> { V::Null }
    fn param(&self, i: u16) -> V<'_> { V::of(Cow::Borrowed(&self.rt.params[i as usize]), None) }
    fn state(&self, _: crate::app::bus::StateKey) -> V<'_> { V::Null }
    fn count(&self, s: u16) -> usize { self.rt.items[s as usize].len() }
    fn status_line(&self, p: &str) -> String { format!("line of {p}") }
}
impl Host for TH<'_> {
    fn icon(&mut self, _: &egui::Ui, _: &'static str, _: Rect, _: Color32) {}
    fn fire(&mut self, _: &Fire, _: Rect) {}
    fn env(&self) -> Option<&dyn Env> { Some(self) }
    fn avatar(&mut self, _: &mut egui::Ui, _: Rect, of: &V, _: bool) { self.avatars.push(of.as_str().unwrap_or("?").to_string()) }
    fn len(&self, s: u16) -> usize { self.rt.items[s as usize].len() }
    fn item(&self, s: u16, i: usize) -> Option<(Ent, Id)> { self.rt.items[s as usize].get(i).cloned() }
    fn push(&mut self, k: Ent, id: Id) { self.items.push((k, id)) }
    fn pop(&mut self) { self.items.pop(); }
    fn set_param(&mut self, i: u16, v: Value) { self.rt.set_param(i as usize, v) }
}

fn theme_view(view: Value) -> super::Set {
    let d: Value = serde_json::from_str(DATA).unwrap();
    super::compile_set(Some(&d), Some(&json!({ "v": view })), &[], &|_| vec![]).unwrap_or_else(|e| panic!("{e:#?}"))
}

/// Draws the set's view `v` into a 300 x `h` box; returns the avatars drawn (by person id).
fn draw_theme(set: &super::Set, rt: &mut Runtime, h: f32) -> Vec<String> {
    let st = store();
    rt.refresh(&set.data, &st, 0);
    let ctx = egui::Context::default();
    let t = crate::ui::theme::Th::of(crate::ui::theme::ThemeId::default());
    let mut host = TH { store: &st, rt, items: vec![], avatars: vec![], params: Default::default() };
    // two frames: the second is laid out with what the first measured
    for _ in 0..2 {
        host.avatars.clear();
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(400.0, 600.0))), ..Default::default() };
        let _ = ctx.run(input, |ctx| { egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            show(ui, &t, Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(300.0, h)), set.view("v").unwrap(), egui::Id::new("v"), &mut host)
        }); });
    }
    host.avatars
}

#[test]
fn sources_follow_their_params_and_lists_draw_their_items() {
    let set = theme_view(json!({ "list": "people", "as": "p", "row_h": 40, "item": { "row": [{ "avatar": "{p}", "size": 32 }, { "text": "{p.name}" }] } }));
    let mut rt = Runtime::new(&set.data);
    let p = |n: &str| set.data.params.iter().position(|x| x.0 == n).unwrap();
    assert_eq!(draw_theme(&set, &mut rt, 300.0), ["p3", "p1"], "online contacts by name");
    rt.set_param(p("tab"), json!("all"));
    assert_eq!(draw_theme(&set, &mut rt, 300.0), ["p2", "p3", "p1"]);
    rt.set_param(p("q"), json!("li"));
    assert_eq!(draw_theme(&set, &mut rt, 300.0), ["p3", "p1"], "name ~ $q");
}

#[test]
fn texts_conditions_switches_and_repeats_bind_the_model() {
    let st = store();
    let set = theme_view(json!({ "column": [
        { "text": "{t('Online') | upper} — {count(people)}" },
        { "switch": "$tab", "cases": { "online": { "avatar": "{@me.person}" } }, "default": { "text": "x" } },
        { "repeat": "people", "as": "p", "item": { "avatar": "{p}", "h": 20, "when": "p.presence.state == 'active' and p.name != 'Mara Lind'" } } ] }));
    let mut rt = Runtime::new(&set.data);
    rt.refresh(&set.data, &st, 0);
    let host = TH { store: &st, rt: &mut rt, items: vec![], avatars: vec![], params: Default::default() };
    let Kind::Flow { kids, .. } = &set.view("v").unwrap().kind else { panic!() };
    let Kind::Text { text, .. } = &kids[0].kind else { panic!() };
    assert_eq!(text.get(&host), "ONLINE — 2");
    // the me avatar from the switch, then Lina from the repeat (Mara is left out by `when`)
    assert_eq!(draw_theme(&set, &mut Runtime::new(&set.data), 300.0), ["p1", "p3"]);
}

#[test]
fn expressions_compile_against_the_model_and_the_declared_scopes() {
    let d: Value = serde_json::from_str(DATA).unwrap();
    let bad = |view: Value| super::compile_set(Some(&d), Some(&json!({ "v": view })), &[], &|_| vec![]).err().map(|e| e[0].to_string()).unwrap_or_default();
    assert!(bad(json!({ "list": "people", "as": "p", "row_h": 40, "item": { "text": "{p.emial}" } })).contains("did you mean 'email'"));
    assert!(bad(json!({ "list": "people", "as": "p", "row_h": 40, "item": { "text": "{p.email}" } })).contains("people.email, which the theme does not declare"));
    assert!(bad(json!({ "text": "{nobody.name}" })).contains("unknown name 'nobody'"));
    assert!(bad(json!({ "text": "{$nope}" })).contains("unknown param or state key"));
    assert!(bad(json!({ "list": "nope", "row_h": 4, "item": { "text": "x" } })).contains("unknown source \"nope\""));
    assert!(bad(json!({ "text": "x", "action": "space.leave" })).contains("not an action themes can use"));
    assert!(bad(json!({ "text": "x", "action": "call.mute" })).contains("needs the action tier write.calls"));
    assert!(bad(json!({ "text": "x", "event": "go" })).contains("unknown key"));
    assert!(bad(json!({ "text": "{$tab | shout}" })).contains("unknown formatter"));
    // a sensitive scope declared but not granted reads as absent; a source over it is empty
    let d2 = json!({ "scopes": ["people.basic", "people.email"], "sources": { "mail": "contacts where email ~ 'x'" } });
    let set = super::compile_set(Some(&d2), None, &[], &|_| vec![]).unwrap();
    assert!(set.data.sources[0].denied);
    let granted = super::compile_set(Some(&d2), None, &["people.email".to_string()], &|_| vec![]).unwrap();
    assert!(!granted.data.sources[0].denied);
    // a source reading an undeclared scope is refused
    let d3 = json!({ "scopes": ["people.basic"], "sources": { "on": "contacts where presence.online" } });
    assert!(super::compile_set(Some(&d3), None, &[], &|_| vec![]).err().unwrap()[0].msg.contains("people.presence"));
}

#[test]
fn picks_choose_tokens_by_condition() {
    let d: Value = serde_json::from_str(DATA).unwrap();
    let set = super::compile_set(Some(&d), Some(&json!({ "v": { "text": "x", "color": "{$tab == 'online' ? 'text1' : 'text2'}", "set": { "tab": "all" } } })), &[], &|_| vec![]).unwrap();
    let Kind::Text { color: super::bind::Pick::If(..), .. } = &set.view("v").unwrap().kind else { panic!("a condition") };
    let tab = set.data.params.iter().position(|x| x.0 == "tab").unwrap() as u16;
    assert!(matches!(set.view("v").unwrap().fire.as_deref(), Some(Fire::Set(i, super::Arg::Lit(v))) if *i == tab && v == "all"));
    // a branch that is no colour is an error
    assert!(super::compile_set(Some(&d), Some(&json!({ "v": { "text": "x", "color": "{$tab == 'a' ? 'text1' : 'pink'}" } })), &[], &|_| vec![]).is_err());
}
