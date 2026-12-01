//! The window's side of views: it draws the views a layout places, each in an egui panel on the side its region touches (so
//! the components' panels keep the rest and every popup still finds its place), runs what their buttons fire through the
//! action bus, and tells plugins which of their views are on screen (`ui.view.shown`).
//!
//! A theme's views read the data store (locked while they are drawn, so the frame sees one consistent state), the theme's
//! params and sources (`data::Runtime`, run again only after the store or a param changed), and the window's own data for
//! what the model hands out as handles: pictures, and the presence line under a name.
use super::bind::{Env, V};
use super::data::Runtime;
use super::{draw, Arg, Fire, Set};
use crate::app::bus::{Origin, StateKey, StateVal};
use crate::extras::data::model::Kind as Entity;
use crate::extras::data::query::{self, Path};
use crate::extras::data::store::{Id, Store};
use crate::*;
use std::borrow::Cow;
use std::sync::Arc;

struct H<'a> { icons: &'a mut icons::Icons, fired: Vec<(Fire, Rect)> }
impl draw::Host for H<'_> {
    fn icon(&mut self, ui: &egui::Ui, name: &'static str, r: Rect, c: Color32) { self.icons.paint(ui, name, r, c) }
    fn fire(&mut self, f: &Fire, rect: Rect) { self.fired.push((f.clone(), rect)) }
}

/// What a component hands a view it draws in one of its slots (a list row): a key that keeps the egui ids of its rows apart,
/// values by the slot's field names, and the picture for `{"avatar": "{row}"}`.
pub(crate) struct Given<'a> { pub key: &'a str, pub vals: Vec<V<'a>>, pub avatar: Option<Pic<'a>> }
/// A picture drawn as the built-in list draws it.
pub(crate) struct Pic<'a> { pub name: &'a str, pub space: bool, pub bg: Option<Color32>, pub status: Option<&'a str>, pub photo: Option<egui::TextureId> }

/// What a theme's click does once its arguments are known: an action (and the clicked box, where a menu opens).
enum Done { Act(Act, Rect), Set(u16, serde_json::Value) }

/// The host of a theme's views.
struct T<'a, 'g> {
    app: &'a mut App,
    t: &'a Th,
    store: &'a Store,
    rt: &'a mut Runtime,
    given: Option<&'a Given<'g>>,
    /// List items, innermost last.
    items: Vec<(Entity, Id)>,
    done: Vec<Done>,
    params: serde_json::Map<String, serde_json::Value>,
}

impl T<'_, '_> {
    fn base(&self) -> usize { usize::from(self.given.is_some()) }
    fn person(&self, id: &str) -> Option<Person> { self.app.person_by_id(id) }
}

impl App {
    /// A person by the data model's id (`Person.id`, or `email:<address>`): me, the people list, then space members.
    pub(crate) fn person_by_id(&self, id: &str) -> Option<Person> {
        let mail = id.strip_prefix("email:");
        let hit = |p: &&Person| (!p.id.is_empty() && p.id == id) || mail.is_some_and(|m| p.email.eq_ignore_ascii_case(m));
        std::iter::once(&self.me).find(hit).or_else(|| self.people.iter().find(hit))
            .or_else(|| self.spaces.iter().flat_map(|s| s.participants.iter()).find(hit)).cloned()
    }
}

impl Env for T<'_, '_> {
    fn var(&self, i: u8) -> V<'_> {
        let i = i as usize;
        if i < self.base() { return V::Host(i as u8) }
        self.items.get(i - self.base()).map_or(V::Null, |(k, id)| V::Ref(*k, Cow::Borrowed(&**id)))
    }
    fn field(&self, i: u8, kind: Entity, path: &Path) -> V<'_> {
        let Some((k, id)) = self.items.get((i as usize).wrapping_sub(self.base())) else { return V::Null };
        if *k != kind { return V::Null }
        let env = query::Env { store: self.store, params: &self.params, now_ms: 0 };
        V::of(env.resolve(kind, id, path), super::bind::target(path))
    }
    fn me(&self, path: Option<&Path>) -> V<'_> {
        let Some(p) = path else { return V::Ref(Entity::Me, Cow::Borrowed("me")) };
        let env = query::Env { store: self.store, params: &self.params, now_ms: 0 };
        V::of(env.resolve(Entity::Me, "me", p), super::bind::target(p))
    }
    fn host(&self, _: u8, f: u8) -> V<'_> { self.given.and_then(|g| g.vals.get(f as usize)).cloned().unwrap_or(V::Null) }
    fn param(&self, i: u16) -> V<'_> { self.rt.params.get(i as usize).map_or(V::Null, |v| V::of(Cow::Borrowed(v), None)) }
    fn state(&self, k: StateKey) -> V<'_> {
        match self.app.state(k) { StateVal::None => V::Null, StateVal::Bool(b) => V::Bool(b), StateVal::Num(n) => V::Num(n), StateVal::Str(s) => V::Str(Cow::Borrowed(s)) }
    }
    fn count(&self, src: u16) -> usize { self.rt.items.get(src as usize).map_or(0, Vec::len) }
    fn status_line(&self, person: &str) -> String { self.person(person).map(|p| self.app.presence_line(&p, crate::ui::chrome::now_ms())).unwrap_or_default() }
}

impl draw::Host for T<'_, '_> {
    fn icon(&mut self, ui: &egui::Ui, name: &'static str, r: Rect, c: Color32) { self.app.icons.paint(ui, name, r, c) }
    fn fire(&mut self, f: &Fire, rect: Rect) {
        // Arguments are read now: the item the click was on is still the list's variable.
        let val = |a: &Arg, me: &Self| match a { Arg::Lit(v) => v.clone(), Arg::E(e) => match super::bind::eval(e, me) {
            V::Null | V::Host(_) | V::Color(_) => serde_json::Value::Null, V::Bool(b) => b.into(), V::Num(n) => n.into(), V::List(n) => n.into(),
            V::Str(s) | V::Ref(_, s) => s.into_owned().into() } };
        match f {
            Fire::Host(a) => self.done.push(Done::Act(a.clone(), rect)),
            Fire::Bound { id, args } => {
                let args: serde_json::Map<String, serde_json::Value> = args.iter().map(|(k, a)| (k.clone(), val(a, self))).collect();
                match Act::parse(id, &serde_json::Value::Object(args)) {
                    Some(a) => self.done.push(Done::Act(a, rect)),
                    None => self.app.plugin_log.push(format!("theme action {id}: missing arguments")),
                }
            }
            Fire::Set(i, a) => { let v = val(a, self); self.done.push(Done::Set(*i, v)) }
            Fire::Event(_) => {}
        }
    }
    fn env(&self) -> Option<&dyn Env> { Some(self) }
    fn avatar(&mut self, ui: &mut egui::Ui, r: Rect, of: &V, presence: bool) {
        let mut c = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let size = r.width();
        match of {
            V::Host(_) => if let Some(p) = self.given.and_then(|g| g.avatar.as_ref()) {
                avatar_photo(&mut c, &mut self.app.icons, self.t, p.name, size, p.space, p.bg, p.status.filter(|_| presence), p.photo);
            },
            V::Ref(Entity::Person, id) => if let Some(p) = self.person(id) {
                let photo = self.app.photo_for(ui.ctx(), &p.id, &p.email);
                avatar_photo(&mut c, &mut self.app.icons, self.t, &p.name, size, false, None, presence.then_some(p.status.as_str()), photo);
            },
            V::Ref(Entity::Space, id) => if let Some(s) = self.app.spaces.iter().find(|s| *s.id == **id) {
                let title = s.title.clone();
                avatar_photo(&mut c, &mut self.app.icons, self.t, &title, size, true, None, None, None);
            },
            _ => {}
        }
    }
    fn len(&self, src: u16) -> usize { self.count(src) }
    fn item(&self, src: u16, i: usize) -> Option<(Entity, Id)> { self.rt.items.get(src as usize)?.get(i).cloned() }
    fn push(&mut self, k: Entity, id: Id) { self.items.push((k, id)) }
    fn pop(&mut self) { self.items.pop(); }
    fn param_text(&self, i: u16) -> String { self.rt.params.get(i as usize).and_then(|v| v.as_str()).unwrap_or_default().to_string() }
    fn set_param(&mut self, i: u16, v: serde_json::Value) { self.rt.set_param(i as usize, v) }
}

impl App {
    /// Draws the view `name` in `rect`: a plugin's ("<plugin key>/<view id>") or the layout's own (with `given`, the values
    /// of the component slot it fills). False when there is no such view (yet).
    pub(crate) fn draw_view(&mut self, ui: &mut egui::Ui, t: &Th, name: &str, rect: Rect, given: Option<&Given>) -> bool {
        let Some((key, id)) = name.split_once('/') else { return self.draw_theme_view(ui, t, name, rect, given) };
        let Some(node) = self.plugins.view(key, id) else { return false };
        let mut h = H { icons: &mut self.icons, fired: vec![] };
        draw::show(ui, t, rect, &node, egui::Id::new(("view", name)), &mut h);
        self.plugins.view_drawn(key, id);
        for (f, _) in h.fired {
            match f {
                Fire::Host(a) => { let _ = self.dispatch(a, Origin::Plugin, ui.ctx()); }
                Fire::Event(e) => self.plugins.view_action(key, id, &e),
                Fire::Bound { .. } | Fire::Set(..) => {}
            }
        }
        true
    }

    /// The size the layout's view `name` wants in `max` (with `given`, the values of the component slot it fills); None when
    /// there is no such view.
    pub(crate) fn view_size(&mut self, ui: &egui::Ui, t: &Th, name: &str, max: Vec2, given: Option<&Given>) -> Option<Vec2> {
        let set: Arc<Set> = self.layout.set.clone()?;
        let node = set.view(name)?;
        let hub = self.plugins.hub.clone();
        let mut rt = std::mem::take(&mut self.layout.rt);
        let s = hub.read(|store| {
            rt.refresh(&set.data, store, crate::ui::chrome::now_ms());
            let mut h = T { app: self, t, store, rt: &mut rt, given, items: vec![], done: vec![], params: Default::default() };
            draw::size(ui, t, node, max, &mut h)
        });
        self.layout.rt = rt;
        Some(s)
    }

    fn draw_theme_view(&mut self, ui: &mut egui::Ui, t: &Th, name: &str, rect: Rect, given: Option<&Given>) -> bool {
        let Some(set): Option<Arc<Set>> = self.layout.set.clone() else { return false };
        let Some(node) = set.view(name) else { return false };
        let hub = self.plugins.hub.clone();
        let mut rt = std::mem::take(&mut self.layout.rt);
        let salt = egui::Id::new(("view", name, given.map_or("", |g| g.key)));
        let done = hub.read(|store| {
            rt.refresh(&set.data, store, crate::ui::chrome::now_ms());
            let mut h = T { app: self, t, store, rt: &mut rt, given, items: vec![], done: vec![], params: Default::default() };
            draw::show(ui, t, rect, node, salt, &mut h);
            h.done
        });
        for d in done {
            match d {
                // Only from a click in this frame (the gesture rule of docs/data-api.md §5.2), through the same guards; a
                // menu opens at the clicked box.
                Done::Act(a, at) => {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("view-anchor"), at));
                    let _ = self.dispatch(a, Origin::Theme, ui.ctx());
                }
                Done::Set(i, v) => rt.set_param(i as usize, v),
            }
        }
        self.layout.rt = rt;
        true
    }

    /// The views the layout places: each at the edge of the remaining area its region touches becomes a side panel; with
    /// `center`, only the one filling what is left, as the central panel (call it after the components' side panels).
    pub(crate) fn view_panels(&mut self, ctx: &egui::Context, t: &Th, center: bool) {
        let placed: Vec<(String, Rect, bool)> = self.layout.views().map(|(n, r, card)| (n.to_string(), r, card)).collect();
        for (name, r, card) in placed {
            let a = ctx.available_rect();
            let id = egui::Id::new(("view-panel", name.as_str()));
            let near = |x: f32, y: f32| (x - y).abs() < 0.5;
            let frame = egui::Frame::NONE;
            let mut body = |ui: &mut egui::Ui| {
                let rect = ui.available_rect_before_wrap();
                let _ = ui.allocate_rect(rect, Sense::hover());
                // A view in a card sits on the content card's surface.
                if card { vgrad(ui.painter(), rect, L::CardRadius.get(), t.conv, t.conv_b); }
                self.draw_view(ui, t, &name, rect, None);
            };
            let side = |p: egui::SidePanel| p.exact_width(r.width()).resizable(false).show_separator_line(false).frame(frame);
            let bar = |p: egui::TopBottomPanel| p.exact_height(r.height()).resizable(false).show_separator_line(false).frame(frame);
            if near(r.right(), a.right()) && r.left() > a.left() + 0.5 { if !center { side(egui::SidePanel::right(id)).show(ctx, |ui| body(ui)); } }
            else if near(r.left(), a.left()) && r.right() < a.right() - 0.5 { if !center { side(egui::SidePanel::left(id)).show(ctx, |ui| body(ui)); } }
            else if near(r.top(), a.top()) && r.bottom() < a.bottom() - 0.5 { if !center { bar(egui::TopBottomPanel::top(id)).show(ctx, |ui| body(ui)); } }
            else if near(r.bottom(), a.bottom()) && r.top() > a.top() + 0.5 { if !center { bar(egui::TopBottomPanel::bottom(id)).show(ctx, |ui| body(ui)); } }
            else if center && near(r.left(), a.left()) && near(r.right(), a.right()) { egui::CentralPanel::default().frame(frame).show(ctx, |ui| body(ui)); }
        }
    }
}
