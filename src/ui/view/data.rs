//! A theme's data (docs/data-api.md §3, §6): the params its widgets write (`$tab`, `$q`), its sources (queries of the data
//! store, compiled once with the data API's query language), the data scopes and action tiers it declares, and at runtime
//! the param values and each source's items. Sources run again only when the store changed or a param did, never per frame.
use super::bind::Access;
use super::Error;
use crate::extras::data::model::Kind;
use crate::extras::data::query::{self, Query};
use crate::extras::data::store::{Id, Store};
use serde_json::{Map, Value};

/// Scopes a theme reads only when the user grants them (docs/data-api.md §6.1); the others it reads once declared.
pub(crate) const SENSITIVE: [&str; 8] = ["messages.content", "messages.receipts", "files", "people.email", "search", "calls.history", "me.devices", "me.features"];
/// At most this many sources and params per theme.
const SOURCES_MAX: usize = 32;
const PARAMS_MAX: usize = 32;

pub(crate) struct Source {
    pub name: String,
    pub query: Query,
    /// It reads a scope the user did not grant: always empty.
    pub denied: bool,
}
impl Source {
    /// The entity kinds its items have, in part order (each once).
    pub(crate) fn kinds(&self) -> Vec<Kind> {
        let mut v: Vec<Kind> = vec![];
        for p in &self.query.parts { if !v.contains(&p.kind) { v.push(p.kind) } }
        v
    }
}

#[derive(Default)]
pub(crate) struct Data {
    pub params: Vec<(String, Value)>,
    pub sources: Vec<Source>,
    pub scopes: Vec<String>,
    pub granted: Vec<String>,
    /// Write tiers its actions may use (`write.calls`, ...).
    pub tiers: Vec<String>,
}

impl Data {
    pub(crate) fn access(&self, scope: &str) -> Access {
        if !self.scopes.iter().any(|s| s == scope) { Access::Undeclared }
        else if SENSITIVE.contains(&scope) && !self.granted.iter().any(|s| s == scope) { Access::Denied }
        else { Access::Granted }
    }
    pub(crate) fn param_names(&self) -> Vec<String> { self.params.iter().map(|p| p.0.clone()).collect() }
    pub(crate) fn source_names(&self) -> Vec<String> { self.sources.iter().map(|s| s.name.clone()).collect() }
}

/// The scope of a model field.
fn scope_of(k: Kind, idx: usize) -> &'static str { let f = &k.def().fields[idx]; if f.scope.is_empty() { k.def().scope } else { f.scope } }

/// Compiles a layout's `data` object; `granted` are the sensitive scopes the user allowed.
pub(crate) fn compile(v: &Value, path: &str, granted: &[String]) -> Result<Data, Vec<Error>> {
    let mut errs = vec![];
    let mut err = |p: String, m: String| errs.push(Error { path: p, msg: m });
    let mut d = Data { granted: granted.to_vec(), ..Default::default() };
    let Some(o) = v.as_object() else { return Err(vec![Error { path: path.into(), msg: "expected an object".into() }]) };
    for k in o.keys() { if !["scopes", "actions", "params", "sources"].contains(&k.as_str()) { err(format!("{path}.{k}"), "unknown key".into()) } }
    let list = |k: &str, err: &mut dyn FnMut(String, String)| -> Vec<String> {
        match o.get(k) {
            None => vec![],
            Some(Value::Array(a)) => a.iter().filter_map(|x| { let s = x.as_str(); if s.is_none() { err(format!("{path}.{k}"), "expected texts".into()) } s.map(String::from) }).collect(),
            Some(_) => { err(format!("{path}.{k}"), "expected a list".into()); vec![] }
        }
    };
    d.scopes = list("scopes", &mut err);
    d.tiers = list("actions", &mut err);
    for s in &d.scopes {
        let known = Kind::ALL.iter().any(|k| k.def().scope == s || k.def().fields.iter().any(|f| f.scope == s));
        if !known { err(format!("{path}.scopes"), format!("unknown scope \"{s}\"")) }
    }
    for t in &d.tiers { if !["write.spaces", "write.messages", "write.presence", "write.calls"].contains(&t.as_str()) { err(format!("{path}.actions"), format!("unknown action tier \"{t}\"")) } }
    if let Some(p) = o.get("params") {
        match p.as_object() {
            Some(m) if m.len() <= PARAMS_MAX => for (k, v) in m {
                if !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || crate::app::bus::StateKey::parse(k).is_some() { err(format!("{path}.params.{k}"), "a param name is letters, digits and '_'".into()) }
                if !(v.is_string() || v.is_number() || v.is_boolean() || v.is_null()) { err(format!("{path}.params.{k}"), "expected a text, number, true / false or null".into()) }
                d.params.push((k.clone(), v.clone()));
            },
            _ => err(format!("{path}.params"), format!("expected an object of at most {PARAMS_MAX} params")),
        }
    }
    if let Some(s) = o.get("sources") {
        match s.as_object() {
            Some(m) if m.len() <= SOURCES_MAX => for (name, q) in m {
                let sp = format!("{path}.sources.{name}");
                let query = match query::compile_value(q) { Ok(q) => q, Err(e) => { err(sp, e.to_string()); continue } };
                // every field it reads must be declared; one not granted empties it
                let mut denied = false;
                for k in Kind::ALL {
                    let mask = query.reads[k.idx()];
                    for i in (0..k.def().fields.len().min(64)).filter(|i| mask & (1u64 << i) != 0) {
                        match d.access(scope_of(k, i)) {
                            Access::Undeclared => err(sp.clone(), format!("{}.{} needs the data scope {}, which the theme does not declare", k.name(), k.def().fields[i].name, scope_of(k, i))),
                            Access::Denied => denied = true,
                            Access::Granted => {}
                        }
                    }
                }
                // params it names must exist
                for p in params_in(q) { if !d.params.iter().any(|x| x.0 == p) && crate::app::bus::StateKey::parse(&p).is_none() && !["space.selected", "nav.page", "team.selected"].contains(&p.as_str()) { err(format!("{path}.sources.{name}"), format!("unknown param ${p}")) } }
                d.sources.push(Source { name: name.clone(), query, denied });
            },
            _ => err(format!("{path}.sources"), format!("expected an object of at most {SOURCES_MAX} sources")),
        }
    }
    if errs.is_empty() { Ok(d) } else { Err(errs) }
}

/// The `$params` a query text names.
fn params_in(q: &Value) -> Vec<String> {
    let mut out = vec![];
    let mut walk = |s: &str| {
        let c: Vec<char> = s.chars().collect();
        let mut i = 0;
        while i < c.len() {
            if c[i] == '$' { let st = i + 1; i += 1; while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_' || c[i] == '.') { i += 1 } out.push(c[st..i].iter().collect()) } else { i += 1 }
        }
    };
    fn texts<'a>(v: &'a Value, f: &mut dyn FnMut(&'a str)) { match v { Value::String(s) => f(s), Value::Array(a) => a.iter().for_each(|x| texts(x, f)), Value::Object(m) => m.values().for_each(|x| texts(x, f)), _ => {} } }
    texts(q, &mut walk);
    out
}

/// A theme's state while it is active: param values and each source's items.
#[derive(Default)]
pub(crate) struct Runtime {
    pub params: Vec<Value>,
    pub items: Vec<Vec<(Kind, Id)>>,
    /// The store revision the items were made from; None = run again.
    rev: Option<u64>,
}

impl Runtime {
    pub(crate) fn new(d: &Data) -> Runtime { Runtime { params: d.params.iter().map(|p| p.1.clone()).collect(), items: vec![vec![]; d.sources.len()], rev: None } }

    /// Sets param `i`; the sources run again on the next refresh.
    pub(crate) fn set_param(&mut self, i: usize, v: Value) { if self.params.get(i).is_some_and(|x| *x != v) { self.params[i] = v; self.rev = None; } }

    /// Runs the sources again when the store or a param changed since the last run.
    pub(crate) fn refresh(&mut self, d: &Data, store: &Store, now_ms: i64) {
        if self.rev == Some(store.rev) && store.ready { return; }
        self.rev = store.ready.then_some(store.rev);
        let params: Map<String, Value> = d.params.iter().zip(&self.params).map(|(p, v)| (p.0.clone(), v.clone())).collect();
        let env = query::Env { store, params: &params, now_ms };
        for (i, s) in d.sources.iter().enumerate() {
            let out = &mut self.items[i];
            out.clear();
            if s.denied { continue }
            for part in &s.query.parts { out.extend(env.run(part).0.into_iter().map(|id| (part.kind, id))); }
        }
    }
}
