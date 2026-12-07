#![allow(dead_code)] // contract items (needs, variants, node ids) serve theme packages and lint (theming phase 7)
//! The layout engine (docs/theming-engine.md, "Layout layer"): a window is a declarative tree of regions (docks, splits,
//! stacks, switches, cards) whose leaves are components. The tree comes as data (`webox-ui-layout/1` JSON); the built-in
//! Webex arrangement is [`DEFAULT_LAYOUT`], in the same format a theme uses.
//!
//! The pipeline: [`parse`] (JSON with its path in every error) → [`validate`] (known components, required ones placed)
//! → [`compile`] (a flat node array in draw order, state keys and conditions resolved to ids) → [`Compiled::solve`] (rects
//! for the visible leaves). Parsing and compiling run once per layout change; a frame only solves, and only when the
//! window size, the state bits or a dynamic size changed, into a reused buffer. No strings, no JSON, no allocation per frame.
use eframe::egui::{pos2, Rect};
use serde_json::Value;

pub(crate) mod main;
mod parse;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod behaviour;
pub(crate) use parse::parse;

/// The built-in layout of the main window: header, rail, then per page the list and conversation cards, the settings
/// navigation and page, or a page.
pub(crate) const DEFAULT_LAYOUT: &str = include_str!("default.json");

/// The built-in call surfaces (`surfaces.call_window`, `surfaces.dock`, `surfaces.call_inline`), used for a layout that has
/// none: the call window's stage with the participants panel docked right while it is open, the calling dock's call card,
/// and the call inside the conversation (shown where a layout chooses `conversation` variant `call: inline`).
pub(crate) const DEFAULT_CALL: &str = include_str!("call.json");

/// The window a surface tree arranges.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Surface { Main, CallWindow, Dock, Inline }
impl Surface {
    pub(crate) fn key(self) -> &'static str { match self { Surface::Main => "main", Surface::CallWindow => "call_window", Surface::Dock => "dock", Surface::Inline => "call_inline" } }
}

/// A component a layout can place. Each keeps all of its behaviour; a layout only places it (theming engine §1).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum Component {
    Header, Rail, SpaceList, Conversation, SettingsNav, SettingsPage, Page,
    /// Parts of the conversation composite (contract `conversation@1`).
    ChatHeader, SpaceTabs, MessageList, Composer,
    /// The call surfaces (the call window and the calling dock).
    CallStage, CallRoster,
}

/// How much a layout must offer a component.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Need {
    /// Placed in every state (the page content).
    Required,
    /// Placed somewhere, or reachable through a toggle (the list, the rail, the settings navigation).
    RequiredReachable,
    /// A part of a composite: drawn with it. Placing parts on their own follows in a later contract version.
    PartOf(Component),
    /// Placed only by layouts that want it.
    Optional,
}

/// A component's contract (docs/plugins.md, "UI components"): what a layout or theme may rely on. Additions keep the
/// version; a change of meaning gets a new id.
pub(crate) struct Spec {
    pub id: &'static str,
    pub version: u16,
    pub need: Need,
    /// Smallest region it works in (points), for lint at the smallest window.
    pub min: [f32; 2],
    /// State keys it shows (docs/plugins.md, "Actions and state keys").
    pub reads: &'static [&'static str],
    /// Actions it dispatches.
    pub emits: &'static [&'static str],
    /// Where extra content may go.
    pub slots: &'static [&'static str],
    /// Enumerated looks: (variant, options); the first option is the default.
    pub variants: &'static [(&'static str, &'static [&'static str])],
    /// Stylable parts for component tokens (`<id>.<part>.<property>`).
    pub parts: &'static [&'static str],
}

const SPECS: [Spec; 13] = [
    Spec { id: "header", version: 1, need: Need::Required, min: [560.0, 32.0], reads: &["call.active", "unread.count"],
        emits: &["nav.back", "nav.forward", "search.open", "space.new"], slots: &["actions", "lead"],
        // `search`: what opens the search shows the header's field with its result menu (`pill`), or Discord's Quick Switcher, a
        // centred modal (`switcher`, ui/quick_switch.rs).
        variants: &[("bar", &["full", "title"]), ("profile", &["menu", "card"]), ("search", &["pill", "switcher"])],
        parts: &["search", "avatar", "device_button", "nav", "profile_card"] },
    Spec { id: "rail", version: 1, need: Need::RequiredReachable, min: [48.0, 300.0], reads: &["nav.page", "ui.rail_wide", "unread.count"],
        emits: &["nav.page", "ui.rail_wide", "settings.open"], slots: &["items", "more_menu"],
        variants: &[("orientation", &["vertical"]), ("labels", &["when_wide", "never", "always"]), ("source", &["pages", "teams_and_spaces"])],
        parts: &["item", "item.badge"] },
    Spec { id: "space_list", version: 1, need: Need::RequiredReachable, min: [220.0, 200.0], reads: &["space.selected", "unread.count"],
        emits: &["space.open", "space.favorite", "space.new", "list.tab"], slots: &["top", "row.trailing", "footer", "row", "footer_top"],
        variants: &[("row", &["two_line", "one_line"]), ("style", &["card", "flat"]), ("header", &["title", "none"]), ("sections", &["favorites", "flat"]), ("home", &["all", "no_teams"]), ("self_panel", &["inside", "span"])],
        parts: &["row", "row.avatar", "row.unread"] },
    Spec { id: "conversation", version: 1, need: Need::Required, min: [420.0, 300.0],
        reads: &["space.selected", "space.selected.direct", "space.selected.closed", "call.active", "call.space"],
        emits: &["space.favorite", "call.start", "call.hang_up", "call.popout"], slots: &["header", "composer_tools"],
        variants: &[("header", &["banner", "bar", "pills"]), ("messages", &["flat", "cozy"]), ("composer", &["bar", "box"]), ("receipts", &["row", "none"]), ("send", &["buttons", "enter"]), ("replies", &["quote", "line"]),
            ("reactions", &["chips", "pills"]), ("pickers", &["separate", "tabs"]),
            // Where a running call of this conversation shows: its own window, or a stage above the messages (`surfaces.call_inline`).
            ("call", &["window", "inline"]),
            // The composer's @mention popup: Webex's list (70 pt rows, name over e-mail), or compact rows over the whole
            // message box, with the all-mention shown as "@everyone" (ui/mention_popup.rs).
            ("mentions", &["list", "compact"]),
            // A 1:1 conversation's profile beside the messages, below the header, while `panel.toggle` `profile` has it open.
            ("profile_panel", &["none", "side"]),
            // A group space's members beside the messages (Discord's member list), below the header, while `panel.toggle`
            // `members` has it open (ui/member_list.rs); without it the header's people button opens the People page.
            ("member_list", &["none", "side"]),
            // System rows (calls, joins, renames ...): Webex's centred info rows, or chat-app lines with an icon in the avatar
            // column and the people's names in bold (ui/messages/sysrow.rs).
            ("system", &["centred", "line"]),
            // The hover toolbar of a message: Webex's bar, or the chat-app floating bar with the recent reactions
            // (ui/messages/hover_bar.rs).
            ("toolbar", &["bar", "float"]),
            // The message search: the header's search field with its result menu and the results in the list column (`menu`),
            // or a search box at the right end of the chat header with a suggestion popover and the results in a panel at the
            // right of the conversation (`side`, ui/chat_search.rs).
            ("search", &["menu", "side"])],
        parts: &["chat_header", "space_tabs", "message_list", "composer", "profile_panel", "member_list", "search_panel"] },
    Spec { id: "settings_nav", version: 1, need: Need::RequiredReachable, min: [200.0, 300.0], reads: &[], emits: &["settings.open"],
        slots: &[], variants: &[("style", &["tree", "groups"]), ("icons", &["none", "leading"])], parts: &["row", "header", "search"] },
    // `frame: overlay` draws Settings as a layer over the whole window below the header (such a layout leaves the rail out of
    // its settings case; the close button and Esc lead back); `controls: pill` gives the pages' controls the switch look.
    Spec { id: "settings_page", version: 1, need: Need::Required, min: [360.0, 300.0], reads: &[], emits: &["nav.back"], slots: &[],
        variants: &[("frame", &["page", "overlay"]), ("controls", &["webex", "pill"])],
        parts: &["title", "section", "toggle", "radio", "slider", "button", "close"] },
    Spec { id: "page", version: 1, need: Need::Required, min: [420.0, 300.0], reads: &["nav.page"], emits: &["space.open", "call.start"],
        slots: &[], variants: &[], parts: &["list", "detail"] },
    Spec { id: "chat_header", version: 1, need: Need::PartOf(Component::Conversation), min: [420.0, 60.0],
        reads: &["space.selected", "space.selected.direct", "call.active"], emits: &["space.favorite", "call.start"],
        slots: &["actions"], variants: &[], parts: &["banner", "title", "call_button", "share_button"] },
    Spec { id: "space_tabs", version: 1, need: Need::PartOf(Component::Conversation), min: [300.0, 28.0], reads: &["space.selected"],
        emits: &[], slots: &["tabs"], variants: &[], parts: &["tab"] },
    Spec { id: "message_list", version: 1, need: Need::PartOf(Component::Conversation), min: [300.0, 120.0], reads: &["space.selected"],
        emits: &["space.open"], slots: &["hover_bar"], variants: &[], parts: &["row", "bubble", "jump_button", "reaction"] },
    Spec { id: "composer", version: 1, need: Need::PartOf(Component::Conversation), min: [300.0, 60.0], reads: &["space.selected.closed"],
        emits: &["composer.command"], slots: &["toolbar"], variants: &[], parts: &["toolbar", "send", "popup"] },
    Spec { id: "call_stage", version: 1, need: Need::Required, min: [240.0, 200.0], reads: &["call.active", "call.muted", "call.state", "call.camera", "call.sharing"],
        emits: &["call.mute", "call.video", "call.share", "call.hang_up", "call.popout"], slots: &[],
        variants: &[("arrangement", &["speaker", "grid"]), ("filmstrip", &["right", "left", "bottom"]), ("controls", &["bottom", "top"]),
            ("stats", &["center", "left", "right"])],
        parts: &["tile", "control_bar", "filmstrip", "stats"] },
    Spec { id: "call_roster", version: 1, need: Need::Optional, min: [240.0, 200.0], reads: &["call.active"], emits: &[], slots: &[], variants: &[],
        parts: &["row"] },
];

impl Component {
    pub(crate) const ALL: [Component; 13] = [Component::Header, Component::Rail, Component::SpaceList, Component::Conversation,
        Component::SettingsNav, Component::SettingsPage, Component::Page, Component::ChatHeader, Component::SpaceTabs,
        Component::MessageList, Component::Composer, Component::CallStage, Component::CallRoster];
    /// The surface kind a component belongs on: the main window, or the call surfaces.
    pub(crate) fn on_call(self) -> bool { matches!(self, Component::CallStage | Component::CallRoster) }
    /// The component's contract.
    pub(crate) fn spec(self) -> &'static Spec { &SPECS[self as usize] }
    pub(crate) fn id(self) -> &'static str { self.spec().id }
    pub(crate) fn parse(s: &str) -> Option<Component> { Self::ALL.into_iter().find(|c| c.id() == s) }
    pub(crate) fn need(self) -> Need { self.spec().need }
    /// The variants this component knows, with their options.
    pub(crate) fn variants(self) -> &'static [(&'static str, &'static [&'static str])] { self.spec().variants }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side { Left, Right, Top, Bottom }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Axis { Row, Column }

/// A length: points, or a named value resolved by the caller per solve (`{metrics.header_h}`, `{rail.width}`).
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Len { Px(f32), Named(String) }

/// Size constraints of a region along its parent's axis.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Size { pub min: f32, pub pref: Option<Len>, pub max: f32, pub resizable: bool }
impl Default for Size { fn default() -> Self { Size { min: 0.0, pref: None, max: f32::INFINITY, resizable: false } } }

/// A condition on state keys.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Cond { Key(String, Option<String>), Not(Box<Cond>), All(Vec<Cond>), Any(Vec<Cond>) }

/// The parsed tree.
#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Node {
    /// `child` on one side of the area, `rest` in what remains.
    Dock { id: Option<String>, side: Side, size: Size, child: Box<Node>, rest: Box<Node> },
    /// Items side by side along `axis`; an item without a preferred size takes what is left.
    Split { id: Option<String>, axis: Axis, gap: f32, items: Vec<SplitItem> },
    /// Children one after another at their preferred size; `grow` children share the rest.
    Stack { id: Option<String>, axis: Axis, gap: f32, children: Vec<StackItem> },
    /// One case chosen by a state key's value; `"*"` is the default.
    Switch { on: String, cases: Vec<(String, Node)>, default: Option<Box<Node>> },
    /// A surface card around a child.
    Card { style: String, child: Box<Node> },
    /// A component, its variant choices and the views that fill its slots (slot, view name).
    Slot { component: Component, variants: Vec<(String, String)>, slots: Vec<(String, String)> },
    /// A declarative view (ui/view/): a plugin's, by `<plugin key>/<view id>`.
    View(String),
}
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct SplitItem { pub size: Size, pub when: Option<Cond>, pub node: Node }
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct StackItem { pub size: Size, pub grow: bool, pub node: Node }

/// A parsed layout file: the main window's tree, and the call surfaces' trees when it has them.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Layout { pub id: String, pub name: String, pub main: Node, pub call_window: Option<Node>, pub dock: Option<Node>, pub call_inline: Option<Node> }

/// A finding with the JSON path it is about ("surfaces.main.rest.child").
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Error { pub path: String, pub msg: String }
impl std::fmt::Display for Error { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{}: {}", self.path, self.msg) } }

/// Checks what parsing cannot: every required component is placed, every component's variants exist.
pub(crate) fn validate(l: &Layout) -> Result<(), Vec<Error>> {
    let mut errs = vec![];
    validate_surface(&l.main, Surface::Main, &mut errs);
    for (s, n) in [(Surface::CallWindow, &l.call_window), (Surface::Dock, &l.dock), (Surface::Inline, &l.call_inline)] {
        if let Some(n) = n { validate_surface(n, s, &mut errs) }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

/// One surface: its components belong there, the required ones are placed, slots and variants exist.
fn validate_surface(root: &Node, surface: Surface, errs: &mut Vec<Error>) {
    let call = surface != Surface::Main;
    let top = format!("surfaces.{}", surface.key());
    let mut found = vec![];
    walk(root, &top, &mut |n, path| {
        if matches!(n, Node::View(_)) && call { errs.push(Error { path: path.into(), msg: "views are not placed on the call surfaces yet".into() }) }
        if let Node::Slot { component, variants, slots } = n {
            if component.on_call() != call {
                errs.push(Error { path: path.into(), msg: format!("{} belongs on {}", component.id(), if call { "surfaces.main" } else { "surfaces.call_window or surfaces.dock (or surfaces.call_inline)" }) });
            }
            found.push(*component);
            for (k, _) in slots {
                if !component.spec().slots.contains(&k.as_str()) { errs.push(Error { path: path.into(), msg: format!("{} has no slot \"{k}\" (contract {}@1)", component.id(), component.id()) }) }
            }
            for (k, v) in variants {
                match component.variants().iter().find(|(id, _)| id == k) {
                    None => errs.push(Error { path: path.into(), msg: format!("{} has no variant \"{k}\" (contract {}@1)", component.id(), component.id()) }),
                    Some((_, opts)) if !opts.contains(&v.as_str()) => errs.push(Error { path: path.into(), msg: format!("{}.{k} has no option \"{v}\"", component.id()) }),
                    _ => {}
                }
            }
        }
    });
    for c in Component::ALL.into_iter().filter(|c| c.on_call() == call) {
        if let Need::PartOf(whole) = c.need() {
            // Parts draw inside their composite; placing them on their own needs the composite's next contract version.
            if found.contains(&c) {
                errs.push(Error { path: top.clone(), msg: format!("{} is drawn by {} and cannot be placed on its own yet ({}@{})", c.id(), whole.id(), whole.id(), whole.spec().version) })
            }
            continue;
        }
        if c.need() == Need::Optional { continue }
        if !found.contains(&c) { errs.push(Error { path: top.clone(), msg: format!("{} is not placed ({:?})", c.id(), c.need()) }) }
    }
}

fn walk(n: &Node, path: &str, f: &mut impl FnMut(&Node, &str)) {
    f(n, path);
    match n {
        Node::Dock { child, rest, .. } => { walk(child, &format!("{path}.child"), f); walk(rest, &format!("{path}.rest"), f); }
        Node::Split { items, .. } => for (i, it) in items.iter().enumerate() { walk(&it.node, &format!("{path}.items[{i}].node"), f) },
        Node::Stack { children, .. } => for (i, it) in children.iter().enumerate() { walk(&it.node, &format!("{path}.children[{i}]"), f) },
        Node::Switch { cases, default, .. } => {
            for (k, c) in cases { walk(c, &format!("{path}.cases.{k}"), f) }
            if let Some(d) = default { walk(d, &format!("{path}.cases.*"), f) }
        }
        Node::Card { child, .. } => walk(child, &format!("{path}.child"), f),
        Node::Slot { .. } | Node::View(_) => {}
    }
}

// ---- compiled form ----

/// A state key's value as the layout compares it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum KeyVal<'a> { None, Bool(bool), Str(&'a str) }

/// What a solve reads: state keys by their compiled index, and named lengths.
pub(crate) trait Env {
    fn key(&self, k: usize) -> KeyVal<'_>;
    fn len(&self, n: usize) -> f32;
}

#[derive(Clone, Debug)]
enum CLen { Px(f32), Named(usize) }
#[derive(Clone, Debug)]
struct CSize { min: f32, pref: Option<CLen>, max: f32 }
#[derive(Clone, Debug)]
enum CCond { Key(usize, Option<String>), Not(Box<CCond>), All(Vec<CCond>), Any(Vec<CCond>) }

#[derive(Clone, Debug)]
enum CNode {
    Dock { side: Side, size: CSize, child: usize, rest: usize },
    Split { axis: Axis, gap: f32, items: Vec<(CSize, Option<CCond>, usize)> },
    Stack { axis: Axis, gap: f32, children: Vec<(CSize, bool, usize)> },
    Switch { on: usize, cases: Vec<(String, usize)>, default: Option<usize> },
    Card { child: usize },
    /// A component and its variant choices (validated, so the values point into the contract's option lists), and the views
    /// in its slots.
    Slot { component: Component, variants: Vec<(&'static str, &'static str)>, slots: Vec<(String, String)> },
    /// A view, by its index in `Compiled::views`.
    View(u32),
}

/// A compiled layout: nodes by index (0 is the root), the state keys and named lengths it reads.
pub(crate) struct Compiled {
    nodes: Vec<CNode>,
    /// State key names, in the order `Env::key` is asked.
    pub keys: Vec<String>,
    /// Named lengths, in the order `Env::len` is asked.
    pub lens: Vec<String>,
    /// The views it places, by name.
    pub views: Vec<String>,
    /// Its own views and data (`views`, `data`), compiled once.
    pub set: Option<std::sync::Arc<crate::ui::view::Set>>,
    /// The call window's, the calling dock's and the inline call's trees (the layout's own, else [`DEFAULT_CALL`]'s).
    pub call: Option<Box<[Compiled; 3]>>,
}

/// A visible leaf of a solve: a component in its rect, or a card's rect (painted before what it holds).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Placed {
    /// A component in its rect, with the index of the node that placed it (for its variants, [`Compiled::variant`]).
    Component(Component, Rect, u32),
    Card(Rect),
    /// A view (its index in `Compiled::views`) in its rect.
    View(u32, Rect),
}

pub(crate) fn compile(l: &Layout) -> Compiled {
    let one = |n: &Node| { let mut c = Compiled { nodes: vec![], keys: vec![], lens: vec![], views: vec![], set: None, call: None }; c.add(n); c };
    let mut c = one(&l.main);
    // The call surfaces: the layout's own, else the built-in ones (validated by the tests).
    let builtin = || parse::surfaces(&serde_json::from_str(DEFAULT_CALL).expect("ui/layout/call.json is JSON")).expect("ui/layout/call.json is valid");
    let d = (l.call_window.is_none() || l.dock.is_none() || l.call_inline.is_none()).then(builtin);
    let pick = |own: &Option<Node>, i: usize| one(own.as_ref().unwrap_or_else(|| { let d = d.as_ref().expect("built-in surfaces"); [&d.0, &d.1, &d.2][i] }));
    c.call = Some(Box::new([pick(&l.call_window, 0), pick(&l.dock, 1), pick(&l.call_inline, 2)]));
    c
}

impl Compiled {
    fn intern(list: &mut Vec<String>, s: &str) -> usize {
        list.iter().position(|x| x == s).unwrap_or_else(|| { list.push(s.to_string()); list.len() - 1 })
    }
    fn size(&mut self, s: &Size) -> CSize {
        let pref = s.pref.as_ref().map(|l| match l { Len::Px(v) => CLen::Px(*v), Len::Named(n) => CLen::Named(Self::intern(&mut self.lens, n)) });
        CSize { min: s.min, pref, max: s.max }
    }
    fn cond(&mut self, c: &Cond) -> CCond {
        match c {
            Cond::Key(k, v) => CCond::Key(Self::intern(&mut self.keys, k), v.clone()),
            Cond::Not(x) => CCond::Not(Box::new(self.cond(x))),
            Cond::All(v) => CCond::All(v.iter().map(|x| self.cond(x)).collect()),
            Cond::Any(v) => CCond::Any(v.iter().map(|x| self.cond(x)).collect()),
        }
    }
    /// Adds `n` and its subtree; returns its index. Parents come before children (draw order).
    fn add(&mut self, n: &Node) -> usize {
        let at = self.nodes.len();
        self.nodes.push(CNode::Card { child: 0 }); // placeholder
        let c = match n {
            Node::Dock { side, size, child, rest, .. } => { let size = self.size(size); let child = self.add(child); let rest = self.add(rest); CNode::Dock { side: *side, size, child, rest } }
            Node::Split { axis, gap, items, .. } => {
                let items = items.iter().map(|it| { let s = self.size(&it.size); let w = it.when.as_ref().map(|c| self.cond(c)); (s, w, self.add(&it.node)) }).collect();
                CNode::Split { axis: *axis, gap: *gap, items }
            }
            Node::Stack { axis, gap, children, .. } => {
                let children = children.iter().map(|it| { let s = self.size(&it.size); (s, it.grow, self.add(&it.node)) }).collect();
                CNode::Stack { axis: *axis, gap: *gap, children }
            }
            Node::Switch { on, cases, default } => {
                let on = Self::intern(&mut self.keys, on);
                let cases = cases.iter().map(|(k, c)| (k.clone(), self.add(c))).collect();
                let default = default.as_ref().map(|d| self.add(d));
                CNode::Switch { on, cases, default }
            }
            Node::Card { child, .. } => CNode::Card { child: self.add(child) },
            Node::View(name) => CNode::View(Self::intern(&mut self.views, name) as u32),
            Node::Slot { component, variants, slots } => CNode::Slot { component: *component, variants: variants.iter().filter_map(|(k, v)| {
                component.variants().iter().find(|(id, _)| id == k).and_then(|(id, opts)| opts.iter().find(|o| *o == v).map(|o| (*id, *o)))
            }).collect(), slots: slots.clone() },
        };
        self.nodes[at] = c;
        at
    }

    /// The option a placement chose for `variant`, or the contract's default (its first option).
    pub(crate) fn variant(&self, node: u32, c: Component, variant: &str) -> &'static str {
        let chosen = match self.nodes.get(node as usize) { Some(CNode::Slot { variants, .. }) => variants.iter().find(|(k, _)| *k == variant).map(|x| x.1), _ => None };
        chosen.or_else(|| c.variants().iter().find(|(k, _)| *k == variant).and_then(|(_, o)| o.first().copied())).unwrap_or("")
    }

    /// Whether the layout places `c` anywhere (a part: its composite).
    pub(crate) fn places(&self, c: Component) -> bool {
        let c = match c.need() { Need::PartOf(whole) => whole, _ => c };
        self.nodes.iter().any(|n| matches!(n, CNode::Slot { component, .. } if *component == c))
    }

    /// Whether some placement of `c` chooses `option` for `variant` (look switches that hold for the whole layout).
    pub(crate) fn chooses(&self, c: Component, variant: &str, option: &str) -> bool {
        self.nodes.iter().any(|n| matches!(n, CNode::Slot { component, variants, .. } if *component == c && variants.iter().any(|(k, v)| *k == variant && *v == option)))
    }

    /// The view a placement put into `c`'s slot `slot`, if any.
    pub(crate) fn slot_view(&self, node: u32, slot: &str) -> Option<&str> {
        match self.nodes.get(node as usize) { Some(CNode::Slot { slots, .. }) => slots.iter().find(|s| s.0 == slot).map(|s| s.1.as_str()), _ => None }
    }

    /// The rects of the visible leaves in draw order, written into `out` (cleared first; its capacity is reused).
    pub(crate) fn solve(&self, area: Rect, env: &dyn Env, out: &mut Vec<Placed>) {
        out.clear();
        if !self.nodes.is_empty() { self.place(0, area, env, out); }
    }

    fn pref(&self, s: &CSize, env: &dyn Env) -> Option<f32> {
        s.pref.as_ref().map(|p| match p { CLen::Px(v) => *v, CLen::Named(i) => env.len(*i) }.clamp(s.min, s.max.max(s.min)))
    }

    fn holds(&self, c: &CCond, env: &dyn Env) -> bool {
        match c {
            CCond::Key(k, None) => matches!(env.key(*k), KeyVal::Bool(true) | KeyVal::Str(_)),
            CCond::Key(k, Some(v)) => matches!(env.key(*k), KeyVal::Str(s) if s == v),
            CCond::Not(x) => !self.holds(x, env),
            CCond::All(v) => v.iter().all(|x| self.holds(x, env)),
            CCond::Any(v) => v.iter().any(|x| self.holds(x, env)),
        }
    }

    fn place(&self, i: usize, r: Rect, env: &dyn Env, out: &mut Vec<Placed>) {
        match &self.nodes[i] {
            CNode::Slot { component, .. } => out.push(Placed::Component(*component, r, i as u32)),
            CNode::Card { child } => { out.push(Placed::Card(r)); self.place(*child, r, env, out); }
            CNode::View(v) => out.push(Placed::View(*v, r)),
            CNode::Switch { on, cases, default } => {
                let v = env.key(*on);
                let hit = cases.iter().find(|(k, _)| match v {
                    KeyVal::Str(s) => s == k,
                    KeyVal::Bool(b) => (k == "true") == b,
                    KeyVal::None => k == "none",
                });
                if let Some(n) = hit.map(|h| h.1).or(*default) { self.place(n, r, env, out) }
            }
            CNode::Dock { side, size, child, rest } => {
                let s = self.pref(size, env).unwrap_or(0.0);
                let (a, b) = match side {
                    Side::Left => { let x = (r.left() + s).min(r.right()); (Rect::from_min_max(r.min, pos2(x, r.bottom())), Rect::from_min_max(pos2(x, r.top()), r.max)) }
                    Side::Right => { let x = (r.right() - s).max(r.left()); (Rect::from_min_max(pos2(x, r.top()), r.max), Rect::from_min_max(r.min, pos2(x, r.bottom()))) }
                    Side::Top => { let y = (r.top() + s).min(r.bottom()); (Rect::from_min_max(r.min, pos2(r.right(), y)), Rect::from_min_max(pos2(r.left(), y), r.max)) }
                    Side::Bottom => { let y = (r.bottom() - s).max(r.top()); (Rect::from_min_max(pos2(r.left(), y), r.max), Rect::from_min_max(r.min, pos2(r.right(), y))) }
                };
                self.place(*child, a, env, out);
                self.place(*rest, b, env, out);
            }
            CNode::Split { axis, gap, items } => {
                // Visible items; those with a preferred size get it, the others share what is left (at least their minimum).
                let total = match axis { Axis::Row => r.width(), Axis::Column => r.height() };
                let mut n = 0; let mut fixed = 0.0; let mut flex = 0;
                for (s, w, _) in items {
                    if w.as_ref().is_some_and(|c| !self.holds(c, env)) { continue }
                    n += 1;
                    match self.pref(s, env) { Some(p) => fixed += p, None => flex += 1 }
                }
                if n == 0 { return }
                let free = (total - fixed - gap * (n - 1) as f32).max(0.0);
                let mut at = match axis { Axis::Row => r.left(), Axis::Column => r.top() };
                for (s, w, child) in items {
                    if w.as_ref().is_some_and(|c| !self.holds(c, env)) { continue }
                    let len = self.pref(s, env).unwrap_or_else(|| (free / flex.max(1) as f32).clamp(s.min, s.max.max(s.min)));
                    let cr = match axis {
                        Axis::Row => Rect::from_min_max(pos2(at, r.top()), pos2(at + len, r.bottom())),
                        Axis::Column => Rect::from_min_max(pos2(r.left(), at), pos2(r.right(), at + len)),
                    };
                    self.place(*child, cr, env, out);
                    at += len + gap;
                }
            }
            CNode::Stack { axis, gap, children } => {
                let total = match axis { Axis::Row => r.width(), Axis::Column => r.height() };
                let fixed: f32 = children.iter().filter(|c| !c.1).map(|c| self.pref(&c.0, env).unwrap_or(0.0)).sum();
                let grow = children.iter().filter(|c| c.1).count();
                let free = (total - fixed - gap * children.len().saturating_sub(1) as f32).max(0.0);
                let mut at = match axis { Axis::Row => r.left(), Axis::Column => r.top() };
                for (s, g, child) in children {
                    let len = if *g { free / grow as f32 } else { self.pref(s, env).unwrap_or(0.0) };
                    let cr = match axis {
                        Axis::Row => Rect::from_min_max(pos2(at, r.top()), pos2(at + len, r.bottom())),
                        Axis::Column => Rect::from_min_max(pos2(r.left(), at), pos2(r.right(), at + len)),
                    };
                    self.place(*child, cr, env, out);
                    at += len + gap;
                }
            }
        }
    }
}

/// Parses, validates and compiles a layout file; every finding with its JSON path.
pub(crate) fn load(json: &str) -> Result<(Layout, Compiled), Vec<Error>> {
    let v: Value = serde_json::from_str(json).map_err(|e| vec![Error { path: format!("line {} column {}", e.line(), e.column()), msg: e.to_string() }])?;
    let l = parse(&v)?;
    validate(&l)?;
    let mut c = compile(&l);
    // The layout's own views and data (ui/view/). Built-in layouts get the sensitive scopes they declare; theme packages
    // get what the user granted on install.
    let (data, views) = (v.get("data"), v.get("views"));
    // Views in component slots: (view, component, slot); a list row's view gets the row's values (`row`).
    let mut in_slots = vec![];
    walk(&l.main, "", &mut |n, _| if let Node::Slot { component, slots, .. } = n { for (s, view) in slots { in_slots.push((view.clone(), *component, s.clone())) } });
    if data.is_some() || views.is_some() {
        let granted: Vec<String> = data.and_then(|d| d.get("scopes")).and_then(Value::as_array).into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
        // A view in a component's slot gets the values that slot hands it (`row` for a list row, `chat` for the header, ...).
        let vars = |name: &str| -> Vec<(String, crate::ui::view::bind::VarDef)> {
            in_slots.iter().filter(|x| x.0 == name).find_map(|x| crate::ui::view::slot_fields(x.1, &x.2))
                .map(|(var, fields)| vec![(var.to_string(), crate::ui::view::bind::VarDef::Host(fields))]).unwrap_or_default()
        };
        let set = crate::ui::view::compile_set(data, views, &granted, &vars)
            .map_err(|e| e.into_iter().map(|e| Error { path: e.path, msg: e.msg }).collect::<Vec<_>>())?;
        let missing: Vec<Error> = c.views.iter().chain(in_slots.iter().map(|x| &x.0)).filter(|n| !n.contains('/') && set.view(n).is_none()).map(|n| Error { path: "surfaces.main".into(), msg: format!("no view \"{n}\" in views") }).collect();
        if !missing.is_empty() { return Err(missing) }
        c.set = Some(std::sync::Arc::new(set));
    } else if let Some(n) = c.views.iter().chain(in_slots.iter().map(|x| &x.0)).find(|n| !n.contains('/')) {
        return Err(vec![Error { path: "surfaces.main".into(), msg: format!("no view \"{n}\" in views") }]);
    }
    Ok((l, c))
}
