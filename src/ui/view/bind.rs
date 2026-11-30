//! Bindings of theme views (docs/data-api.md §3.2): small expressions over the data model, compiled once against the model
//! and the view's variables, sources and params, then evaluated while the view is drawn. `{p.name}`, `{s.unread ? 'text1' :
//! 'text2'}`, `{t('Online') | upper} — {count(online)}`, `{@me.person | status_line}`.
//!
//! The language has paths from a variable (a list's item, `@me`, or a variable the host provides such as a list row),
//! `$params` (the view's own, or the state keys of the action bus), literals, `not` / `and` / `or`, comparisons,
//! `c ? a : b`, the functions `t()`, `count()`, `len()`, and formatters after `|`. There is no string concatenation inside an
//! expression and nothing that reaches the network or a file. Every path is checked against the model and the theme's data
//! scopes when it is compiled: a field outside the declared scopes is an error, one declared but not granted reads as absent.
use crate::app::bus::StateKey;
use crate::extras::data::model::Kind;
use crate::extras::data::query::{self, Path, Step};
use eframe::egui::Color32;
use serde_json::Value;
use std::borrow::Cow;

/// A variable an expression can name: an entity of the store, or values the host hands in (field names in order).
#[derive(Clone, Debug)]
#[allow(dead_code)] // Host: the values a component hands the view in its slot (Night Chat's rows)
pub(crate) enum VarDef { Entity(Kind), Host(&'static [&'static str]) }

/// Whether a theme may read a scope.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Access { Granted, Denied, Undeclared }

/// What names mean while compiling.
pub(crate) struct Names<'a> {
    pub vars: &'a [(String, VarDef)],
    pub params: &'a [String],
    pub sources: &'a [String],
    pub access: &'a dyn Fn(&str) -> Access,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Op { Eq, Ne, Lt, Le, Gt, Ge }
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fmt { Upper, Lower, Date, DateTime, Rel, Presence, StatusLine, Default }

/// A compiled expression.
#[derive(Clone, Debug)]
pub(crate) enum E {
    Null, Bool(bool), Num(f64), Str(String),
    /// `t('English')`: translated when drawn.
    T(String),
    /// A variable itself (an entity reference, or the host's row).
    Var(u8),
    /// A path from an entity variable.
    Field(u8, Kind, Path),
    /// A field of a host variable.
    Host(u8, u8),
    /// `@me`, `@me.<path>`.
    Me(Option<Path>),
    Param(u16),
    State(StateKey),
    Count(u16),
    Len(Box<E>),
    Not(Box<E>), And(Box<E>, Box<E>), Or(Box<E>, Box<E>),
    Cmp(Op, Box<E>, Box<E>),
    If(Box<E>, Box<E>, Box<E>),
    Fmt(Fmt, Box<E>, Option<Box<E>>),
    /// A field the theme declared but the user did not grant: always absent.
    Denied,
}

/// A value while drawing.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // Color: a colour a component hands its slot's view (Night Chat's rows)
pub(crate) enum V<'a> {
    Null, Bool(bool), Num(f64), Str(Cow<'a, str>), Ref(Kind, Cow<'a, str>), Color(Color32), List(usize),
    /// A variable the host provides (a component's row).
    Host(u8),
}
impl V<'_> {
    pub(crate) fn truthy(&self) -> bool {
        match self { V::Null => false, V::Bool(b) => *b, V::Num(n) => *n != 0.0, V::Str(s) => !s.is_empty(), V::List(n) => *n > 0, _ => true }
    }
    pub(crate) fn as_str(&self) -> Option<&str> { match self { V::Str(s) | V::Ref(_, s) => Some(s), _ => None } }
    /// The text a template shows.
    pub(crate) fn text(&self) -> Cow<'_, str> {
        match self {
            V::Null | V::Color(_) | V::Host(_) => Cow::Borrowed(""),
            V::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            V::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => Cow::Owned(format!("{}", *n as i64)),
            V::Num(n) => Cow::Owned(format!("{n}")),
            V::Str(s) | V::Ref(_, s) => Cow::Borrowed(s),
            V::List(n) => Cow::Owned(n.to_string()),
        }
    }
    pub(crate) fn owned(self) -> V<'static> {
        match self {
            V::Null => V::Null, V::Bool(b) => V::Bool(b), V::Num(n) => V::Num(n), V::Color(c) => V::Color(c), V::List(n) => V::List(n), V::Host(i) => V::Host(i),
            V::Str(s) => V::Str(Cow::Owned(s.into_owned())), V::Ref(k, s) => V::Ref(k, Cow::Owned(s.into_owned())),
        }
    }
    /// A store value; a string that is a relation (`rel`) becomes a reference.
    pub(crate) fn of(v: Cow<'_, Value>, rel: Option<Kind>) -> V<'_> {
        let s: Cow<'_, str> = match v {
            Cow::Borrowed(Value::String(s)) => Cow::Borrowed(s.as_str()),
            Cow::Owned(Value::String(s)) => Cow::Owned(s),
            v => return match &*v { Value::Bool(b) => V::Bool(*b), Value::Number(n) => V::Num(n.as_f64().unwrap_or(0.0)), Value::Array(a) => V::List(a.len()), _ => V::Null },
        };
        match rel { Some(k) => V::Ref(k, s), None => V::Str(s) }
    }
}

/// What evaluation reads.
pub(crate) trait Env {
    /// Variable `i` itself.
    fn var(&self, i: u8) -> V<'_>;
    /// `path` from entity variable `i` (of `kind`).
    fn field(&self, i: u8, kind: Kind, path: &Path) -> V<'_>;
    fn me(&self, path: Option<&Path>) -> V<'_>;
    fn host(&self, i: u8, f: u8) -> V<'_>;
    fn param(&self, i: u16) -> V<'_>;
    fn state(&self, k: StateKey) -> V<'_>;
    fn count(&self, source: u16) -> usize;
    /// The person's line under the name (`status_line`): custom status, presence with its end, or "Active 5 min ago".
    fn status_line(&self, person: &str) -> String;
}

/// The kind a path's value refers to, when it ends in a relation (not a list).
pub(crate) fn target(p: &Path) -> Option<Kind> { match p.steps.last() { Some(Step::Field { rel: Some(k), list: false, .. }) => Some(*k), _ => None } }

pub(crate) fn eval<'a>(e: &E, env: &'a dyn Env) -> V<'a> {
    match e {
        E::Null | E::Denied => V::Null,
        E::Bool(b) => V::Bool(*b),
        E::Num(n) => V::Num(*n),
        E::Str(s) => V::Str(Cow::Owned(s.clone())),
        E::T(s) => V::Str(Cow::Owned(crate::ui::widgets::tr(s).to_string())),
        E::Var(i) => env.var(*i),
        E::Field(i, k, p) => env.field(*i, *k, p),
        E::Host(i, f) => env.host(*i, *f),
        E::Me(p) => env.me(p.as_ref()),
        E::Param(i) => env.param(*i),
        E::State(k) => env.state(*k),
        E::Count(s) => V::Num(env.count(*s) as f64),
        E::Len(x) => match eval(x, env) { V::List(n) => V::Num(n as f64), V::Str(s) => V::Num(s.chars().count() as f64), V::Null => V::Num(0.0), _ => V::Num(1.0) },
        E::Not(x) => V::Bool(!eval(x, env).truthy()),
        E::And(a, b) => V::Bool(eval(a, env).truthy() && eval(b, env).truthy()),
        E::Or(a, b) => V::Bool(eval(a, env).truthy() || eval(b, env).truthy()),
        E::If(c, a, b) => if eval(c, env).truthy() { eval(a, env) } else { eval(b, env) },
        E::Cmp(op, a, b) => {
            let (a, b) = (eval(a, env), eval(b, env));
            let o = match (&a, &b) {
                (V::Num(x), V::Num(y)) => x.partial_cmp(y),
                (V::Null, V::Null) => Some(std::cmp::Ordering::Equal),
                (V::Bool(x), V::Bool(y)) => Some(x.cmp(y)),
                _ => match (a.as_str(), b.as_str()) { (Some(x), Some(y)) => Some(x.cmp(y)), _ => None },
            };
            V::Bool(match op {
                Op::Eq => o == Some(std::cmp::Ordering::Equal), Op::Ne => o != Some(std::cmp::Ordering::Equal),
                Op::Lt => o == Some(std::cmp::Ordering::Less), Op::Le => matches!(o, Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)),
                Op::Gt => o == Some(std::cmp::Ordering::Greater), Op::Ge => matches!(o, Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)),
            })
        }
        E::Fmt(f, x, arg) => {
            let v = eval(x, env);
            let ms = |v: &V| match v { V::Num(n) => Some(*n as i64), _ => None };
            let s = match f {
                Fmt::Default => return if matches!(v, V::Null) || v.as_str() == Some("") { arg.as_ref().map_or(V::Null, |a| eval(a, env)) } else { v },
                Fmt::Upper => v.text().to_uppercase(),
                Fmt::Lower => v.text().to_lowercase(),
                Fmt::DateTime => ms(&v).map_or(String::new(), |m| crate::i18n::format_date_time(m, crate::i18n::DateStyle::DateTime)),
                Fmt::Date => ms(&v).map_or(String::new(), |m| crate::i18n::format_date_time(m, crate::i18n::DateStyle::Date)),
                Fmt::Rel => ms(&v).map_or(String::new(), |m| rel(m, crate::i18n::now_ms())),
                Fmt::Presence => presence_label(v.as_str().unwrap_or("")).to_string(),
                Fmt::StatusLine => match &v { V::Ref(Kind::Person, id) => env.status_line(id), _ => String::new() },
            };
            V::Str(Cow::Owned(s))
        }
    }
}

/// "now", "5 min", "3 h", then the date (the list's rule for short times).
fn rel(ms: i64, now: i64) -> String {
    let mins = (now - ms).max(0) / 60_000;
    if mins < 1 { crate::ui::widgets::tr("now").to_string() }
    else if mins < 60 { crate::ui::widgets::tr("{{0}} min").replace("{{0}}", &mins.to_string()) }
    else if mins < 24 * 60 { crate::ui::widgets::tr("{{0}} h").replace("{{0}}", &(mins / 60).to_string()) }
    else { crate::i18n::format_date_time(ms, crate::i18n::DateStyle::Date) }
}

/// The label of a presence state (`presence.state`), translated.
fn presence_label(state: &str) -> std::borrow::Cow<'static, str> {
    let en = match state {
        "active" => "Available", "inactive" | "away" => "Away", "dnd" => "Do not disturb", "busy" => "Busy", "ooo" => "Out of office",
        "meeting" | "calendar" => "In a meeting", "call" => "In a call", "presenting" => "Presenting", "quiet" => "Quiet hours", _ => return Cow::Borrowed(""),
    };
    Cow::Borrowed(crate::ui::widgets::tr(en))
}

// ------------------------------------------------------------------------------------------------------------- parsing

#[derive(Clone, Debug, PartialEq)]
enum Tok { Id(String), Str(String), Num(f64), Param(String), Me, Op(&'static str), End }

fn lex(src: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = src.chars().collect();
    let (mut i, mut out) = (0, vec![]);
    let word = |i: &mut usize, extra: &str| { let s = *i; while *i < c.len() && (c[*i].is_alphanumeric() || c[*i] == '_' || extra.contains(c[*i])) { *i += 1 } c[s..*i].iter().collect::<String>() };
    while i < c.len() {
        let ch = c[i];
        if ch.is_whitespace() { i += 1; continue }
        if ch == '\'' || ch == '"' {
            let s = i + 1;
            i += 1;
            while i < c.len() && c[i] != ch { i += 1 }
            if i >= c.len() { return Err("a text is not closed".into()) }
            out.push(Tok::Str(c[s..i].iter().collect()));
            i += 1;
            continue;
        }
        if ch.is_ascii_digit() { let w = word(&mut i, "."); out.push(Tok::Num(w.parse().map_err(|_| format!("bad number '{w}'"))?)); continue }
        if ch == '$' { i += 1; let w = word(&mut i, "."); if w.is_empty() { return Err("'$' without a name".into()) } out.push(Tok::Param(w)); continue }
        if ch == '@' { i += 1; let w = word(&mut i, ""); if w != "me" { return Err(format!("unknown '@{w}' (only @me)")) } out.push(Tok::Me); continue }
        if ch.is_alphabetic() || ch == '_' { out.push(Tok::Id(word(&mut i, ""))); continue }
        let two: String = c[i..(i + 2).min(c.len())].iter().collect();
        if let Some(op) = ["==", "!=", "<=", ">="].into_iter().find(|o| *o == two) { out.push(Tok::Op(op)); i += 2; continue }
        let op = match ch { '<' => "<", '>' => ">", '(' => "(", ')' => ")", ',' => ",", '|' => "|", '?' => "?", ':' => ":", '.' => ".", _ => return Err(format!("unexpected '{ch}'")) };
        out.push(Tok::Op(op));
        i += 1;
    }
    out.push(Tok::End);
    Ok(out)
}

struct P<'a, 'n> { t: Vec<Tok>, i: usize, n: &'a Names<'n> }

impl P<'_, '_> {
    fn peek(&self) -> &Tok { &self.t[self.i] }
    fn next(&mut self) -> Tok { let t = self.t[self.i].clone(); if self.i + 1 < self.t.len() { self.i += 1 } t }
    fn eat(&mut self, op: &str) -> bool { if *self.peek() == Tok::Op(match op { "(" => "(", ")" => ")", "," => ",", "|" => "|", "?" => "?", ":" => ":", "." => ".", _ => "" }) { self.next(); true } else { false } }
    fn word(&mut self, w: &str) -> bool { if *self.peek() == Tok::Id(w.into()) { self.next(); true } else { false } }
    fn expect(&mut self, op: &str) -> Result<(), String> { if self.eat(op) { Ok(()) } else { Err(format!("expected '{op}'")) } }

    fn expr(&mut self) -> Result<E, String> {
        let c = self.or()?;
        if !self.eat("?") { return Ok(c) }
        let a = self.expr()?;
        self.expect(":")?;
        let b = self.expr()?;
        Ok(E::If(Box::new(c), Box::new(a), Box::new(b)))
    }
    fn or(&mut self) -> Result<E, String> { let mut l = self.and()?; while self.word("or") { l = E::Or(Box::new(l), Box::new(self.and()?)) } Ok(l) }
    fn and(&mut self) -> Result<E, String> { let mut l = self.not()?; while self.word("and") { l = E::And(Box::new(l), Box::new(self.not()?)) } Ok(l) }
    fn not(&mut self) -> Result<E, String> { if self.word("not") { Ok(E::Not(Box::new(self.not()?))) } else { self.cmp() } }
    fn cmp(&mut self) -> Result<E, String> {
        let l = self.pipe()?;
        let op = match self.peek() { Tok::Op("==") => Op::Eq, Tok::Op("!=") => Op::Ne, Tok::Op("<") => Op::Lt, Tok::Op("<=") => Op::Le, Tok::Op(">") => Op::Gt, Tok::Op(">=") => Op::Ge, _ => return Ok(l) };
        self.next();
        Ok(E::Cmp(op, Box::new(l), Box::new(self.pipe()?)))
    }
    fn pipe(&mut self) -> Result<E, String> {
        let mut x = self.prim()?;
        while self.eat("|") {
            let Tok::Id(name) = self.next() else { return Err("expected a formatter after '|'".into()) };
            let f = match name.as_str() {
                "upper" => Fmt::Upper, "lower" => Fmt::Lower, "date" => Fmt::Date, "datetime" => Fmt::DateTime, "rel" => Fmt::Rel,
                "presence" => Fmt::Presence, "status_line" => Fmt::StatusLine, "default" => Fmt::Default,
                _ => return Err(format!("unknown formatter '{name}' (upper, lower, date, datetime, rel, presence, status_line, default)")),
            };
            if f == Fmt::StatusLine && (self.n.access)("people.presence") == Access::Undeclared { return Err("status_line needs the data scope people.presence".into()) }
            let arg = if f == Fmt::Default { self.expect("(")?; let a = self.expr()?; self.expect(")")?; Some(Box::new(a)) } else { None };
            x = E::Fmt(f, Box::new(x), arg);
        }
        Ok(x)
    }
    fn path(&mut self) -> Vec<String> {
        let mut v = vec![];
        while self.eat(".") { match self.next() { Tok::Id(w) => v.push(w), _ => break } }
        v
    }
    fn field(&self, kind: Kind, rest: &[String]) -> Result<E, String> {
        let (path, _) = query::compile_field(kind, &rest.join(".")).map_err(|e| e.msg)?;
        let mut denied = false;
        for s in &path.steps {
            if let Step::Field { kind, idx, .. } = s {
                let f = &kind.def().fields[*idx];
                let scope = if f.scope.is_empty() { kind.def().scope } else { f.scope };
                match (self.n.access)(scope) {
                    Access::Undeclared => return Err(format!("{}.{} needs the data scope {scope}, which the theme does not declare", kind.name(), f.name)),
                    Access::Denied => denied = true,
                    Access::Granted => {}
                }
            }
        }
        Ok(if denied { E::Denied } else { E::Me(Some(path)) })
    }
    fn prim(&mut self) -> Result<E, String> {
        match self.next() {
            Tok::Str(s) => Ok(E::Str(s)),
            Tok::Num(n) => Ok(E::Num(n)),
            Tok::Op("(") => { let e = self.expr()?; self.expect(")")?; Ok(e) }
            Tok::Me => {
                let rest = self.path();
                if rest.is_empty() { return Ok(E::Me(None)) }
                self.field(Kind::Me, &rest)
            }
            Tok::Param(p) => {
                if let Some(i) = self.n.params.iter().position(|x| *x == p) { return Ok(E::Param(i as u16)) }
                StateKey::parse(&p).map(E::State).ok_or_else(|| format!("unknown param or state key '${p}'"))
            }
            Tok::Id(w) => match w.as_str() {
                "true" => Ok(E::Bool(true)), "false" => Ok(E::Bool(false)), "null" => Ok(E::Null),
                "t" | "count" | "len" if *self.peek() == Tok::Op("(") => {
                    self.next();
                    let r = match w.as_str() {
                        "t" => match self.next() { Tok::Str(s) => E::T(s), _ => return Err("t() takes a literal text".into()) },
                        "count" => match self.next() {
                            Tok::Id(s) => E::Count(self.n.sources.iter().position(|x| *x == s).ok_or_else(|| format!("unknown source '{s}'"))? as u16),
                            _ => return Err("count() takes a source name".into()),
                        },
                        _ => E::Len(Box::new(self.expr()?)),
                    };
                    self.expect(")")?;
                    Ok(r)
                }
                _ => {
                    let Some(vi) = self.n.vars.iter().rposition(|v| v.0 == w) else {
                        return Err(format!("unknown name '{w}' (variables: {})", self.n.vars.iter().map(|v| v.0.as_str()).collect::<Vec<_>>().join(", ")));
                    };
                    let rest = self.path();
                    match (&self.n.vars[vi].1, rest.is_empty()) {
                        (_, true) => Ok(E::Var(vi as u8)),
                        (VarDef::Entity(k), false) => Ok(match self.field(*k, &rest)? { E::Me(Some(p)) => E::Field(vi as u8, *k, p), e => e }),
                        (VarDef::Host(fields), false) => match (rest.len(), fields.iter().position(|f| *f == rest[0])) {
                            (1, Some(f)) => Ok(E::Host(vi as u8, f as u8)),
                            _ => Err(format!("'{w}' has the fields {}", fields.join(", "))),
                        },
                    }
                }
            },
            t => Err(format!("expected a value, found {t:?}")),
        }
    }
}

/// Compiles one expression.
pub(crate) fn compile(src: &str, n: &Names) -> Result<E, String> {
    if src.len() > 1024 { return Err("expression longer than 1024 characters".into()) }
    let mut p = P { t: lex(src)?, i: 0, n };
    let e = p.expr()?;
    if *p.peek() != Tok::End { return Err(format!("unexpected {:?}", p.peek())) }
    Ok(e)
}

/// A text with `{expr}` parts (`{{` and `}}` for braces).
#[derive(Clone, Debug)]
pub(crate) enum Txt { Lit(String), Parts(Vec<Part>) }
#[derive(Clone, Debug)]
pub(crate) enum Part { Lit(String), E(E) }

impl Txt {
    /// The text to draw.
    pub(crate) fn get<'a>(&'a self, env: &dyn Env) -> Cow<'a, str> {
        match self {
            Txt::Lit(s) => Cow::Borrowed(s),
            Txt::Parts(p) => {
                let mut s = String::new();
                for x in p { match x { Part::Lit(l) => s.push_str(l), Part::E(e) => s.push_str(&eval(e, env).text()) } }
                Cow::Owned(s)
            }
        }
    }
}

/// Compiles a text; without names (`None`, plugin views) braces are plain text.
pub(crate) fn text(src: &str, n: Option<&Names>) -> Result<Txt, String> {
    let Some(n) = n else { return Ok(Txt::Lit(src.to_string())) };
    if !src.contains('{') && !src.contains('}') { return Ok(Txt::Lit(src.to_string())) }
    let (mut parts, mut lit, mut rest) = (vec![], String::new(), src);
    while let Some(i) = rest.find(['{', '}']) {
        lit.push_str(&rest[..i]);
        let r = &rest[i..];
        if r.starts_with("{{") || r.starts_with("}}") { lit.push_str(&r[..1]); rest = &r[2..]; continue }
        if r.starts_with('}') { return Err("a '}' without '{' (write '}}')".into()) }
        // the end of the expression: the first '}' outside quotes
        let (mut q, mut end) = (None, None);
        for (j, ch) in r.char_indices().skip(1) {
            match (q, ch) { (None, '\'' | '"') => q = Some(ch), (Some(c), _) if c == ch => q = None, (None, '}') => { end = Some(j); break } _ => {} }
        }
        let Some(end) = end else { return Err("a '{' is not closed".into()) };
        if !lit.is_empty() { parts.push(Part::Lit(std::mem::take(&mut lit))) }
        parts.push(Part::E(compile(&r[1..end], n)?));
        rest = &r[end + 1..];
    }
    lit.push_str(rest);
    if !lit.is_empty() { parts.push(Part::Lit(lit)) }
    Ok(Txt::Parts(parts))
}

/// A value chosen when drawing: one, by a condition, or the expression's own value (a colour or a number a host hands in).
#[derive(Clone, Debug)]
pub(crate) enum Pick<T> { One(T), If(E, Box<Pick<T>>, Box<Pick<T>>), Dyn(E) }

impl<T: Copy> Pick<T> {
    pub(crate) fn get(&self, env: Option<&dyn Env>, dynamic: impl Fn(V) -> Option<T> + Copy, fallback: T) -> T {
        match (self, env) {
            (Pick::One(x), _) => *x,
            (Pick::If(c, a, b), Some(e)) => if eval(c, e).truthy() { a.get(env, dynamic, fallback) } else { b.get(env, dynamic, fallback) },
            (Pick::Dyn(x), Some(e)) => dynamic(eval(x, e)).unwrap_or(fallback),
            _ => fallback,
        }
    }
}

/// Compiles a value that may be `{expr}`: literal leaves of `c ? a : b` go through `leaf`, other expressions stay dynamic.
pub(crate) fn pick<T>(src: &str, n: Option<&Names>, leaf: &dyn Fn(&str) -> Result<T, String>) -> Result<Pick<T>, String> {
    let inner = src.strip_prefix('{').and_then(|s| s.strip_suffix('}'));
    let (Some(inner), Some(n)) = (inner, n) else { return leaf(src).map(Pick::One) };
    fn conv<T>(e: E, leaf: &dyn Fn(&str) -> Result<T, String>) -> Result<Pick<T>, String> {
        Ok(match e {
            E::Str(s) => Pick::One(leaf(&s)?),
            E::Num(x) => Pick::One(leaf(&x.to_string())?),
            E::If(c, a, b) => Pick::If(*c, Box::new(conv(*a, leaf)?), Box::new(conv(*b, leaf)?)),
            e => Pick::Dyn(e),
        })
    }
    conv(compile(inner, n)?, leaf)
}
