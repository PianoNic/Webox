//! Declarative widgets (docs/theming-engine.md §4): a small widget tree, sent as JSON by a plugin (`ui.view.set`) or
//! written in a layout, that Webox draws with its own primitives. No egui crosses the plugin ABI, and nothing in a view can
//! name a colour or a font outside the theme: colours are theme roles or component colours, fonts are the type scale.
//!
//! The JSON is parsed, validated and compiled **once** into a [`Node`] tree ([`compile`]); a frame only lays that tree out
//! and paints it (`draw.rs`). Invalid input is refused as a whole with every finding and its JSON path. Limits: at most
//! [`MAX_NODES`] nodes, [`MAX_DEPTH`] levels and [`MAX_TEXT`] bytes of text per view.
//!
//! A theme's views (in its layout) also bind data (docs/data-api.md §3): texts and values with `{expressions}` (`bind.rs`),
//! sources of the data store with params (`data.rs`), and the data widgets `list` (virtualised), `repeat`, `switch`,
//! `avatar` and `input`.
use crate::extras::data::model::Kind as Entity;
use crate::ui::theme::values::{C, F};
use crate::ui::theme::Th;
use bind::{Names, Pick, Txt, VarDef, E};
use eframe::egui::{Color32, CornerRadius, Vec2};
use serde_json::{Map, Value};

mod app;
pub(crate) use app::{Given, Pic};
pub(crate) mod bind;
pub(crate) mod data;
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
/// Most items a `repeat` draws.
pub(crate) const REPEAT_MAX: usize = 64;
/// The values `space_list` hands the view in its `row` slot, as `row.<field>` (docs/plugins.md, "Views"). `direct`: a 1:1
/// conversation; `channel`: a group space listed under its team (the list shows a team); `pinned`: a favourite in the list of
/// conversations (no team shown).
pub(crate) const ROW_FIELDS: [&str; 13] = ["id", "title", "sub", "sub_color", "selected", "unread", "hovered", "pressed", "draft", "menu", "direct", "channel", "pinned"];
/// The values `space_list` hands the view in its `top` slot, as `list.<field>`: `team`, the name of the team the list
/// shows ("" for the list of conversations); `page`, the page it is shown on (as in `nav.page`).
pub(crate) const LIST_FIELDS: [&str; 2] = ["team", "page"];
/// The values `conversation` hands the view in its `header` slot, as `chat.<field>`: the selected space's `id`, `title`,
/// `direct`, `sub` (a 1:1 partner's presence line, else the team's name) and `sub_color`, `favorite`, `closed`, `meeting`
/// (a meeting runs in it), `in_call` (I am in a call), `tab` (the shown tab: messages, people, content, meetings, apps),
/// `members` (how many people are in it) and `can_call` (calls / a meeting can be started or joined there; hide the call
/// buttons when false).
pub(crate) const CHAT_FIELDS: [&str; 12] = ["id", "title", "direct", "sub", "sub_color", "favorite", "closed", "meeting", "in_call", "tab", "members", "can_call"];
/// The values `conversation` hands the view in its `composer_tools` slot, as `composer.<field>`: whether the GIF and emoji
/// pickers are open and whether there is text to send.
pub(crate) const COMPOSER_FIELDS: [&str; 3] = ["gif_open", "emoji_open", "has_text"];

/// What a component's slot hands the view in it: the variable's name and its fields.
pub(crate) fn slot_fields(c: crate::ui::layout::Component, slot: &str) -> Option<(&'static str, &'static [&'static str])> {
    use crate::ui::layout::Component as Cp;
    Some(match (c, slot) {
        (Cp::SpaceList, "row") => ("row", &ROW_FIELDS),
        (Cp::SpaceList, "top") => ("list", &LIST_FIELDS),
        (Cp::Conversation, "header") => ("chat", &CHAT_FIELDS),
        (Cp::Conversation, "composer_tools") => ("composer", &COMPOSER_FIELDS),
        _ => return None,
    })
}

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
    pub fill: Option<Pick<Col>>,
    /// The fill while the pointer is over the node, or over the interactive node it is part of (over `fill`, faded in over
    /// `fade` seconds when `fade` > 0).
    pub hover: Option<Pick<Col>>,
    pub stroke: Option<(f32, Col)>,
    pub radius: CornerRadius,
    /// A circle in the node's box instead of a rounded rectangle.
    pub circle: bool,
    pub fade: f32,
}

/// An action argument: a value, or an expression evaluated at the click.
#[derive(Clone, Debug)]
pub(crate) enum Arg { Lit(Value), E(E) }

/// What a click does: a host action through the action bus (with the same guards as the built-in UI), an event for the
/// plugin that owns the view (`ui.action`), or a new value for one of the theme's params.
#[derive(Clone, Debug)]
pub(crate) enum Fire {
    Host(crate::Act),
    /// A host action whose arguments are evaluated at the click (a theme's view).
    Bound { id: &'static str, args: Vec<(String, Arg)> },
    Event(String),
    Set(u16, Arg),
}

/// One `item` template of a list: for every item, or for the items of one entity kind (a source over several collections).
#[derive(Clone, Debug)]
pub(crate) struct Items { pub by_kind: Vec<(Entity, Node)> }
impl Items { pub(crate) fn node(&self, k: Entity) -> Option<&Node> { self.by_kind.iter().find(|x| x.0 == k).map(|x| &x.1) } }

#[derive(Clone, Debug)]
pub(crate) enum Kind {
    /// Children one after another along `axis`, `gap` apart, placed across it by `align`.
    Flow { axis: Axis, gap: f32, align: Align, kids: Vec<Node> },
    /// Children on top of each other, each placed by its `anchor`.
    Stack { kids: Vec<Node> },
    /// One line (cut with "…" to the box) or wrapped text, vertically centred in its box.
    Text { text: Txt, font: Font, color: Pick<Col>, hover_color: Option<Pick<Col>>, wrap: bool, halign: Align },
    Icon { name: Pick<&'static str>, size: f32, color: Pick<Col>, hover_color: Option<Pick<Col>> },
    /// A 1 pt line along the box's left edge (vertical) or top edge (horizontal).
    Separator { vertical: bool, color: Col },
    Spacer,
    /// A virtualised list of a source's items, `row_h` high each; only the visible rows are laid out.
    List { src: u16, items: Items, row_h: f32, empty: Option<Box<Node>>, thin: bool },
    /// A source's items one after another down a column (at most `REPEAT_MAX`); items that do not fit whole are left out.
    Repeat { src: u16, items: Items, gap: f32, empty: Option<Box<Node>> },
    /// The case whose key equals the value, else `default`.
    Switch { on: E, cases: Vec<(String, Node)>, default: Option<Box<Node>> },
    /// A person's or space's picture (initials until it loads), with the presence badge.
    Avatar { of: E, size: f32, presence: bool },
    /// A one-line text field that writes a param.
    Input { param: u16, hint: Txt, font: Font },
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
    pub tooltip: Option<Txt>,
    /// Shown only while this holds.
    pub when: Option<E>,
    /// Clickable only while this holds.
    pub enabled: Option<E>,
}
impl Node {
    /// Whether it reacts to the pointer itself (a click or a tooltip).
    pub(crate) fn interactive(&self) -> bool { self.fire.is_some() || self.tooltip.is_some() }
}

/// What a view may use: plugin views send events; a theme's views bind its data, with the variables their host provides.
#[derive(Clone, Copy, Default)]
pub(crate) struct Allow<'a> { pub events: bool, pub data: Option<&'a data::Data>, pub vars: &'a [(String, VarDef)] }

/// Compiles a view's JSON tree; every finding with its JSON path (starting at `path`).
pub(crate) fn compile(v: &Value, path: &str, allow: Allow) -> Result<Node, Vec<Error>> {
    let (params, sources) = allow.data.map_or((vec![], vec![]), |d| (d.param_names(), d.source_names()));
    let mut c = Cx { errs: vec![], nodes: 0, text: 0, allow, vars: allow.vars.to_vec(), params, sources };
    let n = c.node(v, path, 1);
    if c.nodes > MAX_NODES { c.err(path, format!("{} nodes, at most {MAX_NODES}", c.nodes)) }
    if c.text > MAX_TEXT { c.err(path, format!("{} bytes of text, at most {MAX_TEXT}", c.text)) }
    match n { Some(n) if c.errs.is_empty() => Ok(n), _ => Err(c.errs) }
}

const KINDS: [&str; 12] = ["row", "column", "stack", "text", "icon", "separator", "spacer", "list", "repeat", "switch", "avatar", "input"];
const COMMON: [&str; 16] = ["w", "h", "grow", "pad", "offset", "anchor", "fill", "hover_fill", "stroke", "radius", "circle", "fade", "tooltip", "action", "when", "enabled"];

struct Cx<'a> { errs: Vec<Error>, nodes: usize, text: usize, allow: Allow<'a>, vars: Vec<(String, VarDef)>, params: Vec<String>, sources: Vec<String> }

impl Cx<'_> {
    fn err(&mut self, path: &str, msg: String) { self.errs.push(Error { path: path.to_string(), msg }) }

    /// Runs `f` with the names expressions may use (None for a plugin's view: no bindings).
    fn with_names<R>(&self, f: impl FnOnce(Option<&Names>) -> R) -> R {
        match self.allow.data {
            None if self.vars.is_empty() => f(None),
            d => {
                let access = |s: &str| d.map_or(bind::Access::Undeclared, |d| d.access(s));
                f(Some(&Names { vars: &self.vars, params: &self.params, sources: &self.sources, access: &access }))
            }
        }
    }
    fn expr(&mut self, src: &str, path: &str) -> Option<E> {
        let src = src.strip_prefix('{').and_then(|s| s.strip_suffix('}')).unwrap_or(src);
        let r = self.with_names(|n| match n { Some(n) => bind::compile(src, n), None => Err("bindings are for a theme's views".into()) });
        r.map_err(|e| self.err(path, e)).ok()
    }
    fn txt(&mut self, s: &str, path: &str) -> Txt {
        self.text += s.len();
        let r = self.with_names(|n| bind::text(s, n));
        r.unwrap_or_else(|e| { self.err(path, e); Txt::Lit(String::new()) })
    }

    fn len(&mut self, v: &Value, path: &str) -> Option<f32> {
        let n = v.as_f64().map(|x| x as f32).filter(|x| x.is_finite() && (0.0..=MAX_LEN).contains(x));
        if n.is_none() { self.err(path, format!("expected a number of points from 0 to {MAX_LEN}")) }
        n
    }
    fn num(&mut self, o: &Map<String, Value>, k: &str, path: &str) -> Option<f32> { o.get(k).and_then(|v| self.len(v, &format!("{path}.{k}"))) }
    fn flag(&mut self, o: &Map<String, Value>, k: &str, path: &str) -> bool {
        match o.get(k) { None => false, Some(Value::Bool(b)) => *b, Some(_) => { self.err(&format!("{path}.{k}"), "expected true or false".into()); false } }
    }
    fn str<'v>(&mut self, o: &'v Map<String, Value>, k: &str, path: &str) -> Option<&'v str> {
        let v = o.get(k)?;
        let s = v.as_str();
        if s.is_none() { self.err(&format!("{path}.{k}"), "expected a text".into()) }
        s
    }

    fn col(s: &str) -> Result<Col, String> {
        match s {
            "white" => Ok(Col::Fixed(Color32::WHITE)), "black" => Ok(Col::Fixed(Color32::BLACK)), "transparent" => Ok(Col::Fixed(Color32::TRANSPARENT)),
            _ => crate::ui::theme::ROLES.iter().find(|r| r.0 == s).map(|r| Col::Role(r.1)).or_else(|| C::by_name(s).map(Col::Comp))
                .ok_or_else(|| format!("unknown colour \"{s}\": a theme role ({}), a component colour or white, black, transparent",
                    crate::ui::theme::ROLES.iter().map(|r| r.0).collect::<Vec<_>>().join(", "))),
        }
    }
    fn color(&mut self, o: &Map<String, Value>, k: &str, path: &str) -> Option<Pick<Col>> {
        let s = self.str(o, k, path)?;
        let r = self.with_names(|n| bind::pick(s, n, &Cx::col));
        r.map_err(|e| self.err(&format!("{path}.{k}"), e)).ok()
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

    fn arg(&mut self, v: &Value, path: &str) -> Arg {
        match v.as_str() {
            Some(s) if s.starts_with('{') && s.ends_with('}') && !s.starts_with("{{") => self.expr(s, path).map_or(Arg::Lit(Value::Null), Arg::E),
            _ => Arg::Lit(v.clone()),
        }
    }

    fn fire(&mut self, o: &Map<String, Value>, path: &str) -> Option<Fire> {
        let theme = self.allow.data.is_some();
        if let Some(id) = self.str(o, "action", path) {
            let args = o.get("args").cloned().unwrap_or(Value::Object(Map::new()));
            let Some(am) = args.as_object() else { self.err(&format!("{path}.args"), "expected an object".into()); return None };
            if !theme {
                return match crate::Act::parse(id, &args) {
                    Some(a) => Some(Fire::Host(a)),
                    None => { self.err(&format!("{path}.action"), format!("unknown action \"{id}\" or missing arguments (docs/plugins.md, \"Actions\")")); None }
                };
            }
            // A theme: the action must be in the theme catalogue, its write tier declared (docs/data-api.md §5.2).
            let Some((id, tier)) = crate::app::bus::theme_tier(id) else { self.err(&format!("{path}.action"), format!("\"{id}\" is not an action themes can use")); return None };
            if let Some(t) = tier { if !self.allow.data.is_some_and(|d| d.tiers.iter().any(|x| x == t)) { self.err(&format!("{path}.action"), format!("\"{id}\" needs the action tier {t}, which the theme does not declare")); return None } }
            let args = am.iter().map(|(k, v)| (k.clone(), self.arg(v, &format!("{path}.args.{k}")))).collect();
            return Some(Fire::Bound { id, args });
        }
        if let Some(e) = self.str(o, "event", path) {
            if !self.allow.events { self.err(&format!("{path}.event"), "only a plugin's views send events".into()); return None; }
            if e.is_empty() || e.len() > MAX_EVENT { self.err(&format!("{path}.event"), format!("expected 1 to {MAX_EVENT} characters")); return None; }
            self.text += e.len();
            return Some(Fire::Event(e.to_string()));
        }
        if let Some(s) = o.get("set") {
            let m = s.as_object().filter(|m| m.len() == 1);
            let Some((k, v)) = m.and_then(|m| m.iter().next()) else { self.err(&format!("{path}.set"), "expected {\"<param>\": value}".into()); return None };
            let Some(i) = self.params.iter().position(|p| p == k) else { self.err(&format!("{path}.set"), format!("unknown param \"{k}\"")); return None };
            let a = self.arg(v, &format!("{path}.set.{k}"));
            return Some(Fire::Set(i as u16, a));
        }
        if o.contains_key("args") { self.err(&format!("{path}.args"), "args without an action".into()) }
        None
    }

    fn source(&mut self, o: &Map<String, Value>, kind: &str, path: &str) -> Option<(u16, Vec<Entity>)> {
        let name = o[kind].as_str().unwrap_or_default();
        let Some(d) = self.allow.data else { self.err(&format!("{path}.{kind}"), "lists are for a theme's views".into()); return None };
        match d.sources.iter().position(|s| s.name == name) {
            Some(i) => Some((i as u16, d.sources[i].kinds())),
            None => { self.err(&format!("{path}.{kind}"), format!("unknown source \"{name}\" ({})", self.sources.join(", "))); None }
        }
    }

    /// The `item` template(s) of a list or repeat, compiled with the item variable `as`.
    fn items(&mut self, o: &Map<String, Value>, kinds: &[Entity], path: &str, depth: usize) -> Items {
        let var = self.str(o, "as", path).unwrap_or("it").to_string();
        let item = o.get("item").cloned().unwrap_or(Value::Null);
        let by_name = item.as_object().filter(|m| !m.is_empty() && m.keys().all(|k| Entity::by_name(k).is_some()));
        let mut by_kind = vec![];
        for k in kinds {
            let (v, p) = match by_name { Some(m) => (m.get(k.name()), format!("{path}.item.{}", k.name())), None => (Some(&item), format!("{path}.item")) };
            let Some(v) = v else { self.err(&format!("{path}.item"), format!("no template for the source's {} items", k.name())); continue };
            self.vars.push((var.clone(), VarDef::Entity(*k)));
            let n = self.node(v, &p, depth + 1);
            self.vars.pop();
            if let Some(n) = n { by_kind.push((*k, n)) }
        }
        Items { by_kind }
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
            "list" => &["as", "item", "row_h", "empty", "scrollbar"],
            "repeat" => &["as", "item", "gap", "empty"],
            "switch" => &["cases", "default"],
            "avatar" => &["size", "presence"],
            "input" => &["hint", "font", "weight"],
            _ => &[],
        };
        let extra: &[&str] = if self.allow.events { &["event", "args"] } else { &["args", "set"] };
        for k in o.keys() {
            if k != kind && !COMMON.contains(&k.as_str()) && !own.contains(&k.as_str()) && !extra.contains(&k.as_str()) { self.err(&format!("{path}.{k}"), format!("unknown key for {kind}")) }
        }
        let kids = |c: &mut Cx, key: &str| -> Vec<Node> {
            match o[key].as_array() {
                Some(a) => a.iter().enumerate().filter_map(|(i, x)| c.node(x, &format!("{p}[{i}]"), depth + 1)).collect(),
                None => { c.err(&p, "expected a list of nodes".into()); vec![] }
            }
        };
        let opt_node = |c: &mut Cx, key: &str| o.get(key).and_then(|x| c.node(x, &format!("{path}.{key}"), depth + 1)).map(Box::new);
        let k = match kind {
            "row" | "column" => {
                let gap = self.num(o, "gap", path).unwrap_or(0.0);
                let align = match self.str(o, "align", path) { Some(s) => self.align(s, &format!("{path}.align")), None => if kind == "row" { Align::Center } else { Align::Stretch } };
                Kind::Flow { axis: if kind == "row" { Axis::Row } else { Axis::Column }, gap, align, kids: kids(self, kind) }
            }
            "stack" => Kind::Stack { kids: kids(self, kind) },
            "text" => {
                let text = match o[kind].as_str() { Some(s) => self.txt(s, &p), None => { self.err(&p, "expected a text".into()); Txt::Lit(String::new()) } };
                let font = self.font(o, path);
                let color = self.color(o, "color", path).unwrap_or(Pick::One(Col::Role(|t| t.text1)));
                let halign = match self.str(o, "halign", path) { Some(s) => self.align(s, &format!("{path}.halign")), None => Align::Start };
                Kind::Text { text, font, color, hover_color: self.color(o, "hover_color", path), wrap: self.flag(o, "wrap", path), halign }
            }
            "icon" => {
                let src = o[kind].as_str().unwrap_or_default();
                let r = self.with_names(|n| bind::pick(src, n, &|s: &str| crate::assets::icons::static_name(s).ok_or_else(|| format!("unknown icon \"{s}\""))));
                let name = r.map_err(|e| self.err(&p, e)).unwrap_or(Pick::One(""));
                let size = self.num(o, "size", path).unwrap_or(16.0);
                Kind::Icon { name, size, color: self.color(o, "color", path).unwrap_or(Pick::One(Col::Role(|t| t.text2))), hover_color: self.color(o, "hover_color", path) }
            }
            "separator" => {
                let vertical = match o[kind].as_str() { Some("vertical") => true, Some("horizontal") => false, _ => { self.err(&p, "expected \"horizontal\" or \"vertical\"".into()); false } };
                let color = match self.str(o, "color", path) { Some(s) => Cx::col(s).map_err(|e| self.err(&format!("{path}.color"), e)).unwrap_or(Col::Role(|t| t.sep)), None => Col::Role(|t| t.sep) };
                Kind::Separator { vertical, color }
            }
            "list" | "repeat" => {
                let (src, kinds) = self.source(o, kind, path)?;
                let items = self.items(o, &kinds, path, depth);
                let empty = opt_node(self, "empty");
                if kind == "list" {
                    let row_h = self.num(o, "row_h", path).filter(|h| *h >= 1.0).unwrap_or_else(|| { self.err(&format!("{path}.row_h"), "a list needs its row height".into()); 1.0 });
                    let thin = match self.str(o, "scrollbar", path) { None | Some("default") => false, Some("thin") => true, Some(s) => { self.err(&format!("{path}.scrollbar"), format!("expected default or thin, not \"{s}\"")); false } };
                    Kind::List { src, items, row_h, empty, thin }
                } else { Kind::Repeat { src, items, gap: self.num(o, "gap", path).unwrap_or(0.0), empty } }
            }
            "switch" => {
                let on = self.expr(o[kind].as_str().unwrap_or_default(), &p)?;
                let mut cases = vec![];
                match o.get("cases").and_then(Value::as_object) {
                    Some(m) => for (key, c) in m { if let Some(n) = self.node(c, &format!("{path}.cases.{key}"), depth + 1) { cases.push((key.clone(), n)) } },
                    None => self.err(&format!("{path}.cases"), "expected an object of cases".into()),
                }
                Kind::Switch { on, cases, default: opt_node(self, "default") }
            }
            "avatar" => {
                let of = self.expr(o[kind].as_str().unwrap_or_default(), &p)?;
                let presence = self.flag(o, "presence", path);
                if presence && self.allow.data.is_some_and(|d| d.access("people.presence") == bind::Access::Undeclared) { self.err(&format!("{path}.presence"), "needs the data scope people.presence".into()) }
                Kind::Avatar { of, size: self.num(o, "size", path).unwrap_or(32.0), presence }
            }
            "input" => {
                let name = o[kind].as_str().and_then(|s| s.strip_prefix('$')).unwrap_or_default();
                let Some(param) = self.params.iter().position(|x| x == name) else { self.err(&p, format!("expected \"$<param>\" of the theme's params ({})", self.params.join(", "))); return None };
                let hint = self.str(o, "hint", path).map(|h| self.txt(h, &format!("{path}.hint"))).unwrap_or(Txt::Lit(String::new()));
                Kind::Input { param: param as u16, hint, font: self.font(o, path) }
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
        // One edge: placed at that edge and stretched along it; a corner or the centre: placed there at its own size.
        let anchor = match self.str(o, "anchor", path) {
            None | Some("fill") => (Align::Stretch, Align::Stretch),
            Some("left") => (Align::Start, Align::Stretch), Some("right") => (Align::End, Align::Stretch),
            Some("top") => (Align::Stretch, Align::Start), Some("bottom") => (Align::Stretch, Align::End),
            Some(s) => {
                let (y, x) = s.split_once('_').unwrap_or((s, s));
                let a = |c: &mut Cx, w: &str| match w { "top" | "left" => Align::Start, "center" => Align::Center, "bottom" | "right" => Align::End,
                    _ => { c.err(&format!("{path}.anchor"), format!("unknown anchor \"{s}\"")); Align::Center } };
                (a(self, x), a(self, y))
            }
        };
        let look = if ["fill", "hover_fill", "stroke", "radius", "circle", "fade"].iter().any(|k| o.contains_key(*k)) {
            let stroke = o.get("stroke").and_then(|s| {
                let a = s.as_array().filter(|a| a.len() == 2);
                let w = a.and_then(|a| a[0].as_f64()).map(|w| w as f32).filter(|w| (0.0..=8.0).contains(w));
                let c = a.and_then(|a| a[1].as_str()).map(Cx::col);
                match (w, c) { (Some(w), Some(Ok(c))) => Some((w, c)), (_, Some(Err(e))) => { self.err(&format!("{path}.stroke"), e); None } _ => { self.err(&format!("{path}.stroke"), "expected [width 0 to 8, colour]".into()); None } }
            });
            // one radius, or [top-left, top-right, bottom-right, bottom-left]
            let radius = match o.get("radius") {
                None => CornerRadius::ZERO,
                Some(Value::Array(a)) if a.len() == 4 => {
                    let r: Vec<u8> = a.iter().filter_map(|x| self.len(x, &format!("{path}.radius")).map(|x| x.min(255.0).round() as u8)).collect();
                    if r.len() == 4 { CornerRadius { nw: r[0], ne: r[1], se: r[2], sw: r[3] } } else { CornerRadius::ZERO }
                }
                Some(x) => CornerRadius::from(self.len(x, &format!("{path}.radius")).unwrap_or(0.0)),
            };
            Some(Box::new(Look { fill: self.color(o, "fill", path), hover: self.color(o, "hover_fill", path), stroke, radius,
                circle: self.flag(o, "circle", path), fade: self.num(o, "fade", path).unwrap_or(0.0).min(2.0) }))
        } else { None };
        let tooltip = self.str(o, "tooltip", path).map(|t| self.txt(t, &format!("{path}.tooltip")));
        let when = self.str(o, "when", path).and_then(|s| self.expr(s, &format!("{path}.when")));
        let enabled = self.str(o, "enabled", path).and_then(|s| self.expr(s, &format!("{path}.enabled")));
        Some(Node { id, kind: k, w: self.num(o, "w", path), h: self.num(o, "h", path), grow: self.flag(o, "grow", path), pad, offset, anchor, look,
            fire: self.fire(o, path).map(Box::new), tooltip, when, enabled })
    }
}

/// A layout's own views and data (docs/data-api.md §3): compiled once with the layout.
pub(crate) struct Set {
    pub data: data::Data,
    pub views: Vec<(String, Node)>,
}
impl Set {
    pub(crate) fn view(&self, name: &str) -> Option<&Node> { self.views.iter().find(|v| v.0 == name).map(|v| &v.1) }
}

/// Compiles a layout's `data` and `views`; `vars(name)` are the variables the host gives that view (a component's row).
pub(crate) fn compile_set(data: Option<&Value>, views: Option<&Value>, granted: &[String], vars: &dyn Fn(&str) -> Vec<(String, VarDef)>) -> Result<Set, Vec<Error>> {
    let data = match data { Some(d) => data::compile(d, "data", granted)?, None => data::Data::default() };
    let mut errs = vec![];
    let mut out = vec![];
    if let Some(v) = views {
        match v.as_object() {
            Some(m) => for (name, tree) in m {
                if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') { errs.push(Error { path: format!("views.{name}"), msg: "a view name is letters, digits, '_' and '-'".into() }); continue }
                let vs = vars(name);
                match compile(tree, &format!("views.{name}"), Allow { events: false, data: Some(&data), vars: &vs }) { Ok(n) => out.push((name.clone(), n)), Err(e) => errs.extend(e) }
            },
            None => errs.push(Error { path: "views".into(), msg: "expected an object".into() }),
        }
    }
    if errs.is_empty() { Ok(Set { data, views: out }) } else { Err(errs) }
}
