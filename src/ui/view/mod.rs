//! Declarative widgets (docs/theming-engine.md §4): a small widget tree, sent as JSON by a plugin (`ui.view.set`) or
//! written in a layout, that Webox draws with its own primitives. No egui crosses the plugin ABI, and nothing in a view can
//! name a colour or a font outside the theme: colours are theme roles or component colours, fonts are the type scale.
//!
//! The JSON is parsed, validated and compiled **once** into a [`Node`] tree ([`compile`]); a frame only lays that tree out
//! and paints it (`draw.rs`). Invalid input is refused as a whole with every finding and its JSON path. Limits: at most
//! [`MAX_NODES`] nodes, [`MAX_DEPTH`] levels and [`MAX_TEXT`] bytes of text per view.
use crate::ui::theme::values::{C, F};
use crate::ui::theme::Th;
use eframe::egui::{Color32, Vec2};
use serde_json::{Map, Value};

mod app;
pub(crate) mod draw;
#[cfg(test)]
mod tests;

/// Most nodes in one view.
pub(crate) const MAX_NODES: usize = 256;
/// Deepest nesting (the root is level 1).
pub(crate) const MAX_DEPTH: usize = 8;
/// Most bytes of text (texts and tooltips) in one view.
pub(crate) const MAX_TEXT: usize = 4096;
/// Largest length in points.
const MAX_LEN: f32 = 4096.0;
/// Longest plugin event id.
const MAX_EVENT: usize = 64;

/// A finding with the JSON path it is about (`tree.row[1].font`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Error { pub path: String, pub msg: String }
impl std::fmt::Display for Error { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{}: {}", self.path, self.msg) } }

/// A colour: a role of the resolved theme (`text1`, `sep`, ...), a component colour (`chat_header.call_button.background`),
/// or white, black, transparent.
#[derive(Clone, Copy)]
pub(crate) enum Col { Role(fn(&Th) -> Color32), Comp(C), Fixed(Color32) }
impl Col {
    pub(crate) fn get(self, t: &Th) -> Color32 { match self { Col::Role(f) => f(t), Col::Comp(c) => t.c(c), Col::Fixed(c) => c } }
}
impl std::fmt::Debug for Col { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("Col") } }

/// A font: a role of the type scale (its size follows the theme) or a size in points, regular or semibold.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Font { pub role: Option<F>, pub px: f32, pub semibold: bool }
impl Font {
    pub(crate) fn id(self) -> eframe::egui::FontId {
        let px = self.role.map_or(self.px, F::px);
        if self.semibold { eframe::egui::FontId::new(px, eframe::egui::FontFamily::Name("semibold".into())) } else { eframe::egui::FontId::proportional(px) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Axis { Row, Column }
/// Where a child sits across a row or column, or along one axis of a stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Align { Start, Center, End, Stretch }

/// How a node looks behind its content.
#[derive(Clone, Debug)]
pub(crate) struct Look {
    pub fill: Option<Col>,
    /// The fill while the pointer is over the node (over `fill`, faded in over `fade` seconds when `fade` > 0).
    pub hover: Option<Col>,
    pub stroke: Option<(f32, Col)>,
    pub radius: f32,
    /// A circle in the node's box instead of a rounded rectangle.
    pub circle: bool,
    pub fade: f32,
}

/// What a click does: a host action through the action bus (with the same guards as the built-in UI), or an event for the
/// plugin that owns the view (`ui.action`).
#[derive(Clone, Debug)]
pub(crate) enum Fire { Host(crate::Act), Event(String) }

#[derive(Clone, Debug)]
pub(crate) enum Kind {
    /// Children one after another along `axis`, `gap` apart, placed across it by `align`.
    Flow { axis: Axis, gap: f32, align: Align, kids: Vec<Node> },
    /// Children on top of each other, each placed by its `anchor`.
    Stack { kids: Vec<Node> },
    /// One line (cut with "…" to the box) or wrapped text, vertically centred in its box.
    Text { text: String, font: Font, color: Col, hover_color: Option<Col>, wrap: bool, halign: Align },
    Icon { name: &'static str, size: f32, color: Col, hover_color: Option<Col> },
    /// A 1 pt line along the box's left edge (vertical) or top edge (horizontal).
    Separator { vertical: bool, color: Col },
    Spacer,
}

/// One compiled node. Sizes are points; `None` = the content's size.
#[derive(Clone, Debug)]
pub(crate) struct Node {
    /// Its position in the tree (pre-order): part of its egui id.
    pub id: u16,
    pub kind: Kind,
    pub w: Option<f32>,
    pub h: Option<f32>,
    /// Takes a share of what its row or column leaves.
    pub grow: bool,
    /// Inner padding: left, top, right, bottom.
    pub pad: [f32; 4],
    /// Moved by this much after layout.
    pub offset: Vec2,
    /// Its place in a stack: (across, down).
    pub anchor: (Align, Align),
    pub look: Option<Box<Look>>,
    pub fire: Option<Box<Fire>>,
    pub tooltip: Option<String>,
}
impl Node {
    /// Whether it reacts to the pointer (click, hover look or tooltip).
    pub(crate) fn interactive(&self) -> bool { self.fire.is_some() || self.tooltip.is_some() || self.look.as_ref().is_some_and(|l| l.hover.is_some()) }
}

/// What a view may do: plugin views send events to their plugin.
#[derive(Clone, Copy, Default)]
pub(crate) struct Allow { pub events: bool }

/// Compiles a view's JSON tree; every finding with its JSON path (starting at `path`).
pub(crate) fn compile(v: &Value, path: &str, allow: Allow) -> Result<Node, Vec<Error>> {
    let mut c = Cx { errs: vec![], nodes: 0, text: 0, allow };
    let n = c.node(v, path, 1);
    if c.nodes > MAX_NODES { c.err(path, format!("{} nodes, at most {MAX_NODES}", c.nodes)) }
    if c.text > MAX_TEXT { c.err(path, format!("{} bytes of text, at most {MAX_TEXT}", c.text)) }
    match n { Some(n) if c.errs.is_empty() => Ok(n), _ => Err(c.errs) }
}

const KINDS: [&str; 7] = ["row", "column", "stack", "text", "icon", "separator", "spacer"];
const COMMON: [&str; 14] = ["w", "h", "grow", "pad", "offset", "anchor", "fill", "hover_fill", "stroke", "radius", "circle", "fade", "tooltip", "action"];

struct Cx { errs: Vec<Error>, nodes: usize, text: usize, allow: Allow }

impl Cx {
    fn err(&mut self, path: &str, msg: String) { self.errs.push(Error { path: path.to_string(), msg }) }

    fn len(&mut self, v: &Value, path: &str) -> Option<f32> {
        let n = v.as_f64().map(|x| x as f32).filter(|x| x.is_finite() && (0.0..=MAX_LEN).contains(x));
        if n.is_none() { self.err(path, format!("expected a number of points from 0 to {MAX_LEN}")) }
        n
    }
    fn num(&mut self, o: &Map<String, Value>, k: &str, path: &str) -> Option<f32> { o.get(k).and_then(|v| self.len(v, &format!("{path}.{k}"))) }
    fn flag(&mut self, o: &Map<String, Value>, k: &str, path: &str) -> bool {
        match o.get(k) { None => false, Some(Value::Bool(b)) => *b, Some(_) => { self.err(&format!("{path}.{k}"), "expected true or false".into()); false } }
    }
    fn str<'a>(&mut self, o: &'a Map<String, Value>, k: &str, path: &str) -> Option<&'a str> {
        let v = o.get(k)?;
        let s = v.as_str();
        if s.is_none() { self.err(&format!("{path}.{k}"), "expected a text".into()) }
        s
    }
    fn text(&mut self, s: &str) -> String { self.text += s.len(); s.to_string() }

    fn color(&mut self, o: &Map<String, Value>, k: &str, path: &str) -> Option<Col> {
        let s = self.str(o, k, path)?;
        let c = match s {
            "white" => Some(Col::Fixed(Color32::WHITE)), "black" => Some(Col::Fixed(Color32::BLACK)), "transparent" => Some(Col::Fixed(Color32::TRANSPARENT)),
            _ => crate::ui::theme::ROLES.iter().find(|r| r.0 == s).map(|r| Col::Role(r.1)).or_else(|| C::by_name(s).map(Col::Comp)),
        };
        if c.is_none() { self.err(&format!("{path}.{k}"), format!("unknown colour \"{s}\": a theme role ({}), a component colour or white, black, transparent",
            crate::ui::theme::ROLES.iter().map(|r| r.0).collect::<Vec<_>>().join(", "))) }
        c
    }

    fn align(&mut self, s: &str, path: &str) -> Align {
        match s {
            "start" | "left" | "top" => Align::Start, "center" => Align::Center, "end" | "right" | "bottom" => Align::End, "stretch" => Align::Stretch,
            _ => { self.err(path, format!("expected start, center, end or stretch, not \"{s}\"")); Align::Start }
        }
    }

    fn font(&mut self, o: &Map<String, Value>, path: &str) -> Font {
        let mut f = Font { role: Some(F::Body), px: 14.0, semibold: false };
        match o.get("font") {
            None => {}
            Some(Value::String(s)) => match F::by_name(&format!("font.{s}")) {
                Some(r) => f.role = Some(r),
                None => self.err(&format!("{path}.font"), format!("unknown font role \"{s}\" ({})", F::ALL.iter().map(|r| r.name().trim_start_matches("font.")).collect::<Vec<_>>().join(", "))),
            },
            Some(v) => match v.as_f64().map(|x| x as f32).filter(|x| (6.0..=64.0).contains(x)) {
                Some(px) => { f.role = None; f.px = px; }
                None => self.err(&format!("{path}.font"), "expected a font role or a size from 6 to 64".into()),
            },
        }
        match self.str(o, "weight", path) {
            None | Some("regular") => {}
            Some("semibold") => f.semibold = true,
            Some(w) => self.err(&format!("{path}.weight"), format!("expected regular or semibold, not \"{w}\"")),
        }
        f
    }

    fn fire(&mut self, o: &Map<String, Value>, path: &str) -> Option<Fire> {
        if let Some(id) = self.str(o, "action", path) {
            let args = o.get("args").cloned().unwrap_or(Value::Object(Map::new()));
            if !args.is_object() { self.err(&format!("{path}.args"), "expected an object".into()); return None; }
            return match crate::Act::parse(id, &args) {
                Some(a) => Some(Fire::Host(a)),
                None => { self.err(&format!("{path}.action"), format!("unknown action \"{id}\" or missing arguments (docs/plugins.md, \"Actions\")")); None }
            };
        }
        if let Some(e) = self.str(o, "event", path) {
            if !self.allow.events { self.err(&format!("{path}.event"), "only a plugin's views send events".into()); return None; }
            if e.is_empty() || e.len() > MAX_EVENT { self.err(&format!("{path}.event"), format!("expected 1 to {MAX_EVENT} characters")); return None; }
            return Some(Fire::Event(self.text(e)));
        }
        if o.contains_key("args") { self.err(&format!("{path}.args"), "args without an action".into()) }
        None
    }

    fn node(&mut self, v: &Value, path: &str, depth: usize) -> Option<Node> {
        self.nodes += 1;
        let id = self.nodes.min(u16::MAX as usize) as u16;
        if depth > MAX_DEPTH { self.err(path, format!("nested deeper than {MAX_DEPTH} levels")); return None; }
        let Some(o) = v.as_object() else { self.err(path, "expected an object".into()); return None };
        let kinds: Vec<&str> = KINDS.iter().copied().filter(|k| o.contains_key(*k)).collect();
        let [kind] = kinds[..] else {
            self.err(path, if kinds.is_empty() { format!("expected one of {}", KINDS.join(", ")) } else { format!("more than one kind: {}", kinds.join(", ")) });
            return None;
        };
        let p = format!("{path}.{kind}");
        let own: &[&str] = match kind {
            "row" | "column" => &["gap", "align"],
            "text" => &["font", "weight", "color", "hover_color", "wrap", "halign"],
            "icon" => &["size", "color", "hover_color"],
            "separator" => &["color"],
            _ => &[],
        };
        let extra: &[&str] = if self.allow.events { &["event", "args"] } else { &["args"] };
        for k in o.keys() {
            if k != kind && !COMMON.contains(&k.as_str()) && !own.contains(&k.as_str()) && !extra.contains(&k.as_str()) { self.err(&format!("{path}.{k}"), format!("unknown key for {kind}")) }
        }
        let kids = |c: &mut Cx| -> Vec<Node> {
            match o[kind].as_array() {
                Some(a) => a.iter().enumerate().filter_map(|(i, x)| c.node(x, &format!("{p}[{i}]"), depth + 1)).collect(),
                None => { c.err(&p, "expected a list of nodes".into()); vec![] }
            }
        };
        let k = match kind {
            "row" | "column" => {
                let gap = self.num(o, "gap", path).unwrap_or(0.0);
                let align = match self.str(o, "align", path) { Some(s) => self.align(s, &format!("{path}.align")), None => if kind == "row" { Align::Center } else { Align::Stretch } };
                Kind::Flow { axis: if kind == "row" { Axis::Row } else { Axis::Column }, gap, align, kids: kids(self) }
            }
            "stack" => Kind::Stack { kids: kids(self) },
            "text" => {
                let text = match o[kind].as_str() { Some(s) => self.text(s), None => { self.err(&p, "expected a text".into()); String::new() } };
                let font = self.font(o, path);
                let color = self.color(o, "color", path).unwrap_or(Col::Role(|t| t.text1));
                let halign = match self.str(o, "halign", path) { Some(s) => self.align(s, &format!("{path}.halign")), None => Align::Start };
                Kind::Text { text, font, color, hover_color: self.color(o, "hover_color", path), wrap: self.flag(o, "wrap", path), halign }
            }
            "icon" => {
                let name = match o[kind].as_str() { Some(s) => crate::assets::icons::static_name(s), None => None };
                if name.is_none() { self.err(&p, format!("unknown icon {}", o[kind])) }
                let size = self.num(o, "size", path).unwrap_or(16.0);
                Kind::Icon { name: name.unwrap_or(""), size, color: self.color(o, "color", path).unwrap_or(Col::Role(|t| t.text2)), hover_color: self.color(o, "hover_color", path) }
            }
            "separator" => {
                let vertical = match o[kind].as_str() { Some("vertical") => true, Some("horizontal") => false, _ => { self.err(&p, "expected \"horizontal\" or \"vertical\"".into()); false } };
                Kind::Separator { vertical, color: self.color(o, "color", path).unwrap_or(Col::Role(|t| t.sep)) }
            }
            _ => Kind::Spacer,
        };
        let pad = match o.get("pad") {
            None => [0.0; 4],
            Some(v) => {
                let l: Vec<f32> = match v { Value::Array(a) => a.iter().filter_map(|x| self.len(x, &format!("{path}.pad"))).collect(), x => self.len(x, &format!("{path}.pad")).into_iter().collect() };
                match l[..] { [a] => [a; 4], [x, y] => [x, y, x, y], [l, t, r, b] => [l, t, r, b], _ => { self.err(&format!("{path}.pad"), "expected 1, 2 or 4 numbers".into()); [0.0; 4] } }
            }
        };
        let offset = match o.get("offset") {
            None => Vec2::ZERO,
            Some(v) => match v.as_array().map(|a| a.iter().filter_map(Value::as_f64).map(|x| x as f32).filter(|x| x.abs() <= MAX_LEN).collect::<Vec<_>>()) {
                Some(l) if l.len() == 2 => Vec2::new(l[0], l[1]),
                _ => { self.err(&format!("{path}.offset"), "expected [dx, dy]".into()); Vec2::ZERO }
            },
        };
        let anchor = match self.str(o, "anchor", path) {
            None | Some("fill") => (Align::Stretch, Align::Stretch),
            Some(s) => {
                let (y, x) = s.split_once('_').unwrap_or(match s { "left" | "right" => ("center", s), _ => (s, "center") });
                let a = |c: &mut Cx, w: &str| match w { "top" | "left" => Align::Start, "center" => Align::Center, "bottom" | "right" => Align::End,
                    _ => { c.err(&format!("{path}.anchor"), format!("unknown anchor \"{s}\"")); Align::Center } };
                (a(self, x), a(self, y))
            }
        };
        let look = if ["fill", "hover_fill", "stroke", "radius", "circle", "fade"].iter().any(|k| o.contains_key(*k)) {
            let stroke = o.get("stroke").and_then(|s| {
                let a = s.as_array().filter(|a| a.len() == 2);
                let w = a.and_then(|a| a[0].as_f64()).map(|w| w as f32).filter(|w| (0.0..=8.0).contains(w));
                let c = a.and_then(|a| a[1].as_str()).map(|c| { let m: Map<String, Value> = [("c".to_string(), Value::from(c))].into_iter().collect(); self.color(&m, "c", &format!("{path}.stroke")) });
                match (w, c) { (Some(w), Some(Some(c))) => Some((w, c)), (_, Some(None)) => None, _ => { self.err(&format!("{path}.stroke"), "expected [width 0 to 8, colour]".into()); None } }
            });
            Some(Box::new(Look { fill: self.color(o, "fill", path), hover: self.color(o, "hover_fill", path), stroke, radius: self.num(o, "radius", path).unwrap_or(0.0),
                circle: self.flag(o, "circle", path), fade: self.num(o, "fade", path).unwrap_or(0.0).min(2.0) }))
        } else { None };
        let tooltip = self.str(o, "tooltip", path).map(|t| self.text(t));
        Some(Node { id, kind: k, w: self.num(o, "w", path), h: self.num(o, "h", path), grow: self.flag(o, "grow", path), pad, offset, anchor, look,
            fire: self.fire(o, path).map(Box::new), tooltip })
    }
}
