//! The Discord theme's colour schemes: Discord's standard themes (Light, Ash, Dark, Onyx) and its gradient themes, read on
//! this computer from Discord's web client by the importer ([`super::import_discord`]) and kept as `schemes.json` in the
//! theme's user-assets folder. Neither Webox nor its repository contain them.
//!
//! - Standard schemes: the custom properties of Discord's theme classes (`.theme-light`, `.theme-dark`, `.theme-darker`,
//!   `.theme-midnight`) in its style files, resolved through the primitives in `:root` / `.visual-refresh` (`var()`,
//!   `hsl()`, `calc(var(--saturation-factor, 1)*N%)`, `color-mix()` without a custom theme) to colours. Only the variables
//!   Webox maps ([`MAP`]) are kept.
//! - Gradient schemes: the presets in the main script (`{type:…BACKGROUND_GRADIENT_PRESET,id:….MINT_APPLE,theme:…LIGHT,
//!   colors:[{token:"BG_GRADIENT_MINT_APPLE_1",stop:6.15},…],angle:180,…,midpointPercentage:27}`) with their colour tokens
//!   (`BG_GRADIENT_MINT_APPLE_1:"#56b69f"`), and the overlay opacities of `.theme-dark.custom-theme-background` /
//!   `.theme-light.custom-theme-background` (how much black or white each surface lays over the gradient).
//!
//! A scheme maps Discord's variables onto Webox's colours ([`Scheme::mode`]): roles, core tokens and theme values, applied over
//! the Discord theme's own colours. A gradient scheme also gives the backdrop (`ui/theme/backdrop.rs`): the gradient behind
//! the window with Discord's overlays on the surfaces. What the importer could not find is simply not offered.
use super::package::{colour, straight, unmultiplied, Mode};
use crate::ui::theme::values::Value;
use eframe::egui::Color32;
use std::collections::BTreeMap;
use std::path::Path;

/// The file the importer writes.
pub const FILE: &str = "schemes.json";
/// The largest `schemes.json` Webox reads.
const FILE_MAX: usize = 256 << 10;

/// Discord's standard themes: (CSS class suffix, scheme id, name, light). Discord calls `theme-dark` "Ash", `theme-darker`
/// "Dark" and `theme-midnight` "Onyx".
pub const STANDARD: &[(&str, &str, &str, bool)] = &[("light", "light", "Light", true), ("dark", "ash", "Ash", false), ("darker", "dark", "Dark", false), ("midnight", "onyx", "Onyx", false)];

/// What a Webox colour takes from Discord.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To { Role(&'static str), Token(&'static str), Value(&'static str) }

/// Webox colour <- Discord variable. The Discord theme's own manifest is Discord's "Dark" (`theme-darker`) in these terms.
pub const MAP: &[(To, &str)] = &[
    (To::Role("win"), "background-base-lowest"), (To::Role("win_b"), "background-base-lowest"), (To::Role("top"), "background-base-lowest"),
    (To::Role("card"), "background-base-lowest"), (To::Role("card_b"), "background-base-lowest"),
    (To::Role("conv"), "background-base-lower"), (To::Role("conv_b"), "background-base-lower"),
    (To::Role("banner_a"), "background-base-lower"), (To::Role("banner_b"), "background-base-lower"),
    (To::Role("composer"), "chat-background-default"), (To::Role("search"), "background-base-low"),
    (To::Role("toast_bg"), "background-surface-highest"), (To::Role("toast_text"), "text-strong"),
    (To::Role("text1"), "text-default"), (To::Role("text2"), "text-muted"), (To::Role("tab_off"), "text-muted"),
    (To::Role("selected"), "background-mod-strong"), (To::Role("rail_sel"), "background-mod-strong"), (To::Role("tab_on"), "background-mod-strong"),
    (To::Role("hover"), "background-mod-subtle"), (To::Role("pill"), "background-mod-subtle"),
    (To::Role("sep"), "border-subtle"), (To::Role("outline"), "border-subtle"),
    (To::Role("green"), "status-positive"), (To::Role("badge"), "status-danger"), (To::Role("link"), "text-link"),
    (To::Token("popover-primary-background"), "background-surface-highest"), (To::Token("label-primary-text"), "text-strong"),
    (To::Token("globalHeader-SearchEditField-background"), "background-base-low"),
    (To::Token("theme-gradient-dialog-secondary-0-background"), "background-base-lower"),
    (To::Token("button-hyperlink-text"), "text-link"), (To::Token("global-focus-outline"), "border-focus"),
    (To::Value("dialog.background"), "modal-background"), (To::Value("dialog.footer.background"), "background-base-low"),
    (To::Value("dialog.title.text"), "text-strong"), (To::Value("dialog.body.text"), "text-subtle"),
    (To::Value("dialog.close.icon"), "interactive-icon-default"), (To::Value("dialog.close.icon:hovered"), "interactive-icon-hover"),
    (To::Value("dialog.input.background"), "input-background-default"), (To::Value("dialog.input.text"), "text-default"),
    (To::Value("mention_popup.background"), "background-surface-high"), (To::Value("mention_popup.row.background:selected"), "background-mod-normal"),
    (To::Value("scroll.thumb"), "scrollbar-thin-thumb"), (To::Value("scroll.thumb:hovered"), "scrollbar-auto-thumb"),
    (To::Value("menu.background"), "background-surface-higher"), (To::Value("menu.border"), "border-subtle"),
    (To::Value("menu.item.text"), "interactive-text-default"), (To::Value("menu.separator"), "border-subtle"),
    (To::Value("menu.danger.text"), "text-feedback-critical"), (To::Value("tooltip.background"), "background-surface-highest"),
    (To::Value("select.background"), "input-background-default"), (To::Value("select.background:hovered"), "background-mod-subtle"),
    (To::Value("select.text"), "text-default"), (To::Value("select.list.background"), "background-surface-higher"),
    (To::Value("select.list.border"), "border-subtle"), (To::Value("select.row.background:hovered"), "background-mod-subtle"),
    (To::Value("message_list.diff.added"), "text-feedback-positive"), (To::Value("search.field.background"), "input-background-default"),
    (To::Value("composer.popup.border"), "border-normal"), (To::Value("composer.send.border"), "border-normal"),
    (To::Value("composer.icon.dim"), "channels-default"), (To::Value("spinner.track"), "background-mod-strong"),
    // The edges Discord draws, and only those: the user panel's border (`.panels`: `border: 1px solid var(--border-muted)`),
    // the channel list's top and left line (`.sidebarList`: `var(--app-frame-border)`) and the member list's seam
    // (`.container` of the member list: `border-inline-start: 1px solid var(--border-subtle)`).
    (To::Value("night.panel.background"), "background-base-low"), (To::Value("night.panel.border"), "border-muted"),
    (To::Value("space_list.border"), "app-frame-border"), (To::Value("member_list.border"), "border-subtle"),
    // The profile sidebar beside a DM is a raised surface, lighter than the conversation (and its avatar's cut-out ring with it).
    (To::Value("profile_panel.background"), "background-surface-high"),
];

/// The Discord variables Webox keeps (those [`MAP`] names), each once.
pub fn wanted() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = MAP.iter().map(|m| m.1).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// How much of the base colour (black in dark gradient themes, white in light ones) each surface lays over the gradient:
/// Discord's `--custom-background-gradient-*-opacity` at an opacity multiplier of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Overlay { pub lowest: f32, pub lower: f32, pub low: f32, pub chat: f32, pub high: f32, pub higher: f32, pub highest: f32 }
impl Overlay {
    /// When the style files do not say: the opacities of Discord's client as of this writing.
    pub const DARK: Overlay = Overlay { lowest: 0.9, lower: 0.85, low: 0.8, chat: 0.8, high: 0.75, higher: 0.7, highest: 0.65 };
    pub const LIGHT: Overlay = Overlay { lowest: 0.85, lower: 0.8, low: 0.75, chat: 0.85, high: 0.7, higher: 0.65, highest: 0.95 };
    const NAMES: [&'static str; 7] = ["lowest", "lower", "low", "chat", "high", "higher", "highest"];
    fn get_mut(&mut self, name: &str) -> Option<&mut f32> {
        Some(match name { "lowest" => &mut self.lowest, "lower" => &mut self.lower, "low" => &mut self.low, "chat" => &mut self.chat,
            "high" => &mut self.high, "higher" => &mut self.higher, "highest" => &mut self.highest, _ => return None })
    }
    fn get(&self, name: &str) -> f32 { let mut c = *self; c.get_mut(name).map_or(0.0, |v| *v) }
}

/// A gradient: its colour stops (colour, position 0..100 %), its CSS angle in degrees (0 = towards the top, clockwise) and
/// the position of its middle colour (Discord's `midpointPercentage`).
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient { pub stops: Vec<(Color32, f32)>, pub angle: f32, pub midpoint: f32 }
impl Gradient {
    /// The colour at `k` (0..100 %) along the gradient line, as CSS interpolates (sRGB, the first / last colour outside).
    pub fn at(&self, k: f32) -> Color32 {
        let s = &self.stops;
        let Some(first) = s.first() else { return Color32::TRANSPARENT };
        if k <= first.1 { return first.0 }
        for w in s.windows(2) {
            if k <= w[1].1 { let f = if w[1].1 > w[0].1 { (k - w[0].1) / (w[1].1 - w[0].1) } else { 1.0 }; return lerp(w[0].0, w[1].0, f) }
        }
        s[s.len() - 1].0
    }
    /// Where (0..100 %) the point (`x`, `y`) of a `w` x `h` box lies on the gradient line (CSS `linear-gradient(<angle>, …)`).
    pub fn position(&self, w: f32, h: f32, x: f32, y: f32) -> f32 {
        let a = self.angle.to_radians();
        let (dx, dy) = (a.sin(), -a.cos());
        let len = (w * dx).abs() + (h * dy).abs();
        if len <= 0.0 { return 0.0 }
        (((x - w / 2.0) * dx + (y - h / 2.0) * dy) / len + 0.5) * 100.0
    }
}

fn lerp(a: Color32, b: Color32, f: f32) -> Color32 {
    let f = f.clamp(0.0, 1.0);
    let (a, b) = (unmultiplied(a), unmultiplied(b));
    let m = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * f).round() as u8;
    straight(m(0), m(1), m(2), m(3))
}

/// One colour scheme: its id, name, whether it is light, Discord's variables (the standard theme it is, or a gradient's base
/// theme) and, for a gradient theme, the gradient and the overlays.
#[derive(Clone, Debug, PartialEq)]
pub struct Scheme { pub id: String, pub name: String, pub light: bool, pub vars: BTreeMap<String, Color32>, pub gradient: Option<(Gradient, Overlay)> }

/// How much of a gradient's middle colour tints the opaque surfaces of a gradient scheme (menus, popups, dialogs).
const TINT: f32 = 0.2;

impl Scheme {
    /// Webox's colours for this scheme: every [`MAP`] entry whose Discord variable is known. For a gradient scheme the
    /// window's surfaces are the overlays (the gradient is painted behind them, `ui/theme/backdrop.rs`): the window, list
    /// and header Discord's lowest overlay (painted once behind everything), the list card none of its own, the
    /// conversation its chat overlay; the opaque surfaces take a little of the gradient's middle colour.
    pub fn mode(&self) -> Mode {
        let mut m = Mode::default();
        let tint = self.gradient.as_ref().map(|(g, _)| g.at(g.midpoint));
        for (to, var) in MAP {
            let Some(mut c) = self.vars.get(*var).copied() else { continue };
            let opaque_surface = (c.a() == 255 && var.starts_with("background-surface")) || *var == "modal-background";
            if let (Some(t), true) = (tint, opaque_surface) { c = lerp(c, t, TINT); }
            match to {
                To::Role(r) => m.roles.push((r, c)),
                To::Token(k) => m.tokens.push((k, c)),
                To::Value(k) => m.values.push((k.to_string(), Value::Color(c))),
            }
        }
        // The profile panel's ring: Discord's `--shadow-border` (`0 0 0 1px`, white at 8 % in its dark themes, black at 8 % in
        // the light one), a shadow, so not among the colour variables.
        let ring = if self.light { Color32::from_black_alpha(20) } else { Color32::from_white_alpha(20) };
        m.values.push(("profile_panel.border".to_string(), Value::Color(ring)));
        if let Some((_, o)) = &self.gradient {
            // `.custom-theme-background .panels { border-color: var(--app-frame-border) }`.
            if let Some(c) = self.vars.get("app-frame-border") {
                m.values.retain(|x| x.0 != "night.panel.border");
                m.values.push(("night.panel.border".to_string(), Value::Color(*c)));
            }
            let ink = if self.light { Color32::WHITE } else { Color32::BLACK };
            let over = |a: f32| crate::alpha(ink, a);
            let mut role = |name: &'static str, c: Color32| { m.roles.retain(|x| x.0 != name); m.roles.push((name, c)) };
            for r in ["win", "win_b", "top"] { role(r, over(o.lowest)); }
            for r in ["card", "card_b"] { role(r, Color32::TRANSPARENT); }
            for r in ["conv", "conv_b", "banner_a", "banner_b"] { role(r, over(o.chat)); }
            role("composer", over(o.high * 0.25));
            // the profile panel, a raised surface, an overlay like the composer's (the same colour in the standard themes)
            m.values.retain(|x| x.0 != "profile_panel.background");
            m.values.push(("profile_panel.background".to_string(), Value::Color(over(o.high * 0.25))));
            role("search", over(o.low * 0.3));
            let mut tok = |name: &'static str, c: Color32| { m.tokens.retain(|x| x.0 != name); m.tokens.push((name, c)) };
            tok("globalHeader-SearchEditField-background", over(o.low * 0.3));
            tok("theme-gradient-dialog-secondary-0-background", over(o.chat));
        }
        m
    }
    /// The backdrop of a gradient scheme: (gradient, base colour of the overlays, the window's overlay opacity).
    pub fn backdrop(&self) -> Option<(&Gradient, Color32, f32)> {
        self.gradient.as_ref().map(|(g, o)| (g, if self.light { Color32::WHITE } else { Color32::BLACK }, o.lowest))
    }
    /// The colours of the scheme's swatch: (top colour, bottom colour) of a standard one, or the gradient.
    pub fn swatch(&self) -> Vec<(Color32, f32)> {
        match &self.gradient {
            Some((g, _)) => g.stops.clone(),
            None => {
                let c = |v: &str| self.vars.get(v).copied().unwrap_or(Color32::GRAY);
                vec![(c("background-base-lower"), 0.0), (c("background-base-lowest"), 100.0)]
            }
        }
    }
}

/// A gradient preset's id as a name: `CITRUS_SHERBERT` -> "Citrus Sherbert".
pub fn name_of(id: &str) -> String {
    id.split('_').filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c.flat_map(|x| x.to_lowercase())).collect())
    }).collect::<Vec<_>>().join(" ")
}

// ---- the style files ----

/// The flat rule blocks of a style file: (selector, declarations). At-rules (`@media`, `@supports`, `@font-face`, ...) are
/// skipped with everything in them.
pub fn blocks(css: &str) -> Vec<(&str, &str)> {
    let b = css.as_bytes();
    let (mut out, mut i, mut start) = (vec![], 0, 0);
    while i < b.len() {
        match b[i] {
            b'{' => {
                let sel = css[start..i].trim();
                if sel.starts_with('@') {
                    // skip the at-rule's whole block (nested braces)
                    let mut depth = 1;
                    i += 1;
                    while i < b.len() && depth > 0 { match b[i] { b'{' => depth += 1, b'}' => depth -= 1, _ => {} } i += 1 }
                    start = i;
                    continue;
                }
                let Some(end) = css[i + 1..].find(['{', '}']).map(|e| e + i + 1) else { break };
                if b[end] == b'{' { start = i + 1; i += 1; continue } // not a flat block: start again inside it
                out.push((sel, &css[i + 1..end]));
                i = end + 1;
                start = i;
            }
            b'}' => { i += 1; start = i; }
            _ => i += 1,
        }
    }
    out
}

/// The custom properties of a declaration block.
fn decls(body: &str) -> impl Iterator<Item = (&str, &str)> {
    body.split(';').filter_map(|d| { let (k, v) = d.split_once(':')?; let k = k.trim(); k.starts_with("--").then(|| (&k[2..], v.trim())) })
}

/// What the importer keeps from the style files: the primitives (`:root`, `.visual-refresh`) and the four theme classes'
/// and the gradient overlays' declarations, as far as they were found.
#[derive(Default, Debug)]
pub struct CssVars { pub root: BTreeMap<String, String>, pub themes: BTreeMap<String, BTreeMap<String, String>>, pub overlay: BTreeMap<String, BTreeMap<String, String>> }
impl CssVars {
    /// Takes what it needs from one style file.
    pub fn add(&mut self, css: &str) {
        for (sel, body) in blocks(css) {
            if sel == ":root" || sel == ".visual-refresh" {
                for (k, v) in decls(body) { self.root.insert(k.into(), v.into()); }
                continue;
            }
            for (class, _, _, _) in STANDARD {
                if sel == format!(".theme-{class}") {
                    let m = self.themes.entry(class.to_string()).or_default();
                    for (k, v) in decls(body) { m.insert(k.into(), v.into()); }
                }
            }
            for class in ["dark", "light"] {
                if sel == format!(".theme-{class}.custom-theme-background") {
                    let m = self.overlay.entry(class.to_string()).or_default();
                    for (k, v) in decls(body) { m.insert(k.into(), v.into()); }
                }
            }
        }
    }
    /// Whether the four theme classes (with their background colours) and the primitives are there.
    pub fn complete(&self) -> bool {
        !self.root.is_empty() && STANDARD.iter().all(|(c, ..)| self.themes.get(*c).is_some_and(|m| m.contains_key("background-base-lowest")))
    }
    /// The colour of variable `name` in theme class `class`.
    pub fn resolve(&self, class: &str, name: &str) -> Option<Color32> {
        let theme = self.themes.get(class)?;
        let v = theme.get(name)?;
        parse_colour(&self.expand(theme, v, 0)?)
    }
    /// `var()` replaced by the variables' values (the theme's own first, then the primitives, then the fallback).
    fn expand(&self, theme: &BTreeMap<String, String>, v: &str, depth: u32) -> Option<String> {
        if depth > 16 || v.len() > 4096 { return None }
        let mut out = String::with_capacity(v.len());
        let mut rest = v;
        while let Some(i) = rest.find("var(") {
            out.push_str(&rest[..i]);
            let inner_start = i + 4;
            let close = matching(rest, i + 3)?;
            let inner = &rest[inner_start..close];
            let (name, fallback) = match top_comma(inner) { Some(c) => (inner[..c].trim(), Some(inner[c + 1..].trim())), None => (inner.trim(), None) };
            let name = name.strip_prefix("--")?;
            // Unknown and without a fallback (a custom theme's colour that is not set): left as `unset`, which only a
            // `color-mix()` survives (it takes its first colour).
            let val = theme.get(name).or_else(|| self.root.get(name)).map(String::as_str).or(fallback).unwrap_or("unset");
            out.push_str(&self.expand(theme, val, depth + 1)?);
            rest = &rest[close + 1..];
        }
        out.push_str(rest);
        Some(out)
    }
    /// The overlay opacities of the dark or light gradient themes (Discord's present values for any not found).
    pub fn overlay(&self, light: bool) -> Overlay {
        let mut o = if light { Overlay::LIGHT } else { Overlay::DARK };
        let Some(m) = self.overlay.get(if light { "light" } else { "dark" }) else { return o };
        for n in Overlay::NAMES {
            let key = if n == "chat" { "custom-background-gradient-opacity-chat".to_string() } else { format!("custom-background-gradient-{n}-opacity") };
            // clamp(0,calc(var(--custom-background-gradient-opacity-multiplier, 1)*0.8),1): the factor after the `*`
            let f = m.get(&key).and_then(|v| v.rsplit_once('*')).and_then(|(_, r)| r.split(')').next()?.trim().parse::<f32>().ok());
            if let (Some(f), Some(slot)) = (f.filter(|f| (0.0..=1.0).contains(f)), o.get_mut(n)) { *slot = f }
        }
        o
    }
}

/// The index of the `)` closing the `(` at `open`.
fn matching(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, b) in s.bytes().enumerate().skip(open) {
        match b { b'(' => depth += 1, b')' => { depth -= 1; if depth == 0 { return Some(i) } } _ => {} }
    }
    None
}

/// The first comma outside parentheses.
fn top_comma(s: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, b) in s.bytes().enumerate() {
        match b { b'(' => depth += 1, b')' => depth -= 1, b',' if depth == 0 => return Some(i), _ => {} }
    }
    None
}

/// A number of a colour function: `12.5`, `12.5%`, `none` (0), or `calc(a*b%)` (multiplied).
fn number(s: &str) -> Option<f32> {
    let s = s.trim();
    if s == "none" { return Some(0.0) }
    if let Some(inner) = s.strip_prefix("calc(").and_then(|x| x.strip_suffix(')')) {
        return inner.split('*').map(number).try_fold(1.0, |acc, x| x.map(|x| acc * x));
    }
    let n = s.strip_suffix('%').unwrap_or(s).trim();
    n.parse::<f32>().ok().filter(|x| x.is_finite())
}

/// A resolved CSS colour: `#hex`, `hsl(h s l / a)`, `rgb(r g b / a)`, or `color-mix(in …, A 100%, …)` (Discord's mix
/// with a custom theme colour; without one it is A).
pub fn parse_colour(v: &str) -> Option<Color32> {
    let v = v.trim();
    if v.starts_with('#') { return colour(v).or_else(|| short_hex(v)) }
    let (f, open) = (v.split('(').next()?.trim(), v.find('(')?);
    let close = matching(v, open)?;
    let inner = &v[open + 1..close];
    match f {
        "color-mix" => {
            let c = top_comma(inner)?;
            let rest = &inner[c + 1..];
            let first = match top_comma(rest) { Some(c2) => &rest[..c2], None => rest };
            let first = first.trim();
            let col = first.rsplit_once(' ').filter(|(_, p)| p.ends_with('%')).map_or(first, |(c, _)| c);
            parse_colour(col)
        }
        "hsl" | "hsla" | "rgb" | "rgba" => {
            let (main, alpha) = match inner.split_once('/') { Some((m, a)) => (m, Some(a)), None => (inner, None) };
            let parts: Vec<&str> = if main.contains(',') { main.split(',').collect() } else { split_ws(main) };
            if parts.len() < 3 { return None }
            let a = match alpha.or(parts.get(3).copied()) { Some(a) => alpha_of(a)?, None => 1.0 };
            let (x, y, z) = (number(parts[0])?, number(parts[1])?, number(parts[2])?);
            let [r, g, b] = if f.starts_with("hsl") { hsl(x, y / 100.0, z / 100.0) } else { [x / 255.0, y / 255.0, z / 255.0] };
            let q = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
            Some(straight(q(r), q(g), q(b), q(a)))
        }
        _ => None,
    }
}

fn short_hex(v: &str) -> Option<Color32> {
    let h = v.strip_prefix('#').filter(|h| h.len() == 3 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    colour(&format!("#{}", h.chars().flat_map(|c| [c, c]).collect::<String>()))
}

fn alpha_of(s: &str) -> Option<f32> {
    let s = s.trim();
    let n = number(s)?;
    Some(if s.ends_with('%') { n / 100.0 } else { n })
}

/// Splits on spaces outside parentheses.
fn split_ws(s: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (vec![], 0, None);
    for (i, b) in s.bytes().enumerate() {
        match b {
            b'(' => { depth += 1; start.get_or_insert(i); }
            b')' => depth -= 1,
            b' ' | b'\t' | b'\n' if depth == 0 => { if let Some(s0) = start.take() { out.push(&s[s0..i]) } }
            _ => { start.get_or_insert(i); }
        }
    }
    if let Some(s0) = start { out.push(&s[s0..]) }
    out
}

fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0);
    let a = s.clamp(0.0, 1.0) * l.min(1.0 - l);
    let f = |n: f32| { let k = (n + h / 30.0) % 12.0; l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0) };
    [f(0.0), f(8.0), f(4.0)]
}

// ---- the script ----

/// A gradient preset as the script has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset { pub id: String, pub light: bool, pub gradient: Gradient }

/// The gradient colour tokens of a script (`BG_GRADIENT_MINT_APPLE_1:"#56b69f"`).
pub fn gradient_tokens(js: &str, out: &mut BTreeMap<String, Color32>) {
    let key = "BG_GRADIENT_";
    let mut from = 0;
    while let Some(i) = js[from..].find(key) {
        let at = from + i;
        from = at + key.len();
        if at > 0 && is_ident(js.as_bytes()[at - 1]) { continue }
        let name_end = js[at..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).map_or(js.len(), |e| at + e);
        let name = &js[at..name_end];
        let Some(v) = js[name_end..].strip_prefix(":\"") else { continue };
        let Some(q) = v.find('"').filter(|q| *q <= 9) else { continue };
        if let Some(c) = colour(&v[..q]).or_else(|| short_hex(&v[..q])) { out.insert(name.to_string(), c); }
    }
}

fn is_ident(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' || b == b'$' }

/// The gradient presets of a script, with their colours from `tokens` ([`gradient_tokens`]). A preset that is incomplete
/// or odd is left out.
pub fn presets(js: &str, tokens: &BTreeMap<String, Color32>) -> Vec<Preset> {
    let key = "BACKGROUND_GRADIENT_PRESET,id:";
    let mut out: Vec<Preset> = vec![];
    let mut from = 0;
    while let Some(i) = js[from..].find(key) {
        let at = from + i + key.len();
        from = at;
        let end = (at + 1200).min(js.len());
        let mut end = end;
        while !js.is_char_boundary(end) { end -= 1 }
        let obj = &js[at..end];
        let obj = obj.find("BACKGROUND_GRADIENT_PRESET").map_or(obj, |n| &obj[..n]); // not into the next preset
        if let Some(p) = preset(js, obj, tokens) { if !out.iter().any(|x| x.id == p.id) && out.len() < 64 { out.push(p) } }
    }
    out
}

fn preset(js: &str, obj: &str, tokens: &BTreeMap<String, Color32>) -> Option<Preset> {
    let id_expr = obj.split(',').next()?;
    let id = id_expr.rsplit('.').next()?.trim();
    if id.is_empty() || id.len() > 40 || !id.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') { return None }
    let theme = obj.split(",theme:").nth(1)?.split(',').next()?.trim();
    let light = theme_name(js, theme)? == "LIGHT";
    let colors = obj.split("colors:[").nth(1)?.split(']').next()?;
    let mut stops = vec![];
    for c in colors.split("{token:\"").skip(1) {
        let (tok, rest) = c.split_once('"')?;
        let stop = rest.split("stop:").nth(1)?.split(['}', ',']).next()?.trim().parse::<f32>().ok()?;
        stops.push((*tokens.get(tok)?, stop));
    }
    if !(2..=8).contains(&stops.len()) || stops.iter().any(|s| !(0.0..=100.0).contains(&s.1)) || stops.windows(2).any(|w| w[1].1 < w[0].1) { return None }
    let num = |k: &str| obj.split(k).nth(1).and_then(|r| r.split([',', '}']).next()?.trim().parse::<f32>().ok());
    let angle = num(",angle:")?;
    if !(0.0..=360.0).contains(&angle) { return None }
    let midpoint = num("midpointPercentage:").filter(|m| (0.0..=100.0).contains(m)).unwrap_or(50.0);
    Some(Preset { id: id.to_string(), light, gradient: Gradient { stops, angle, midpoint } })
}

/// The theme a preset names (`l.NJ.LIGHT`, or a name bound to one earlier: `_=l.NJ.DARK`).
fn theme_name<'a>(js: &'a str, expr: &'a str) -> Option<&'a str> {
    if expr.contains('.') { return expr.rsplit('.').next() }
    if expr.is_empty() || !expr.bytes().all(is_ident) { return None }
    let key = format!("{expr}=");
    let mut from = 0;
    while let Some(i) = js[from..].find(&key) {
        let at = from + i;
        from = at + key.len();
        if at > 0 && is_ident(js.as_bytes()[at - 1]) || js.as_bytes().get(from) == Some(&b'=') { continue }
        let v = js[from..].split([',', ';']).next()?;
        if v.contains(".NJ.") || v.ends_with("LIGHT") || v.ends_with("DARK") { return v.rsplit('.').next() }
    }
    None
}

// ---- schemes.json ----

/// What the importer found, as written to `schemes.json`: the standard themes' variables ([`wanted`] only), the gradient
/// presets and the overlays. `None` when nothing usable was found.
pub fn to_json(css: &CssVars, presets: &[Preset]) -> Option<serde_json::Value> {
    let hex = |c: Color32| { let [r, g, b, a] = unmultiplied(c); if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") } };
    let want = wanted();
    let mut standard = serde_json::Map::new();
    for (class, id, _, _) in STANDARD {
        let vars: serde_json::Map<String, serde_json::Value> = want.iter().filter_map(|v| Some((v.to_string(), serde_json::json!(hex(css.resolve(class, v)?))))).collect();
        // A scheme needs its backgrounds and text at least.
        if ["background-base-lowest", "background-base-lower", "text-default", "text-muted"].iter().all(|k| vars.contains_key(*k)) { standard.insert(id.to_string(), serde_json::Value::Object(vars)); }
    }
    let ov = |o: Overlay| serde_json::json!(Overlay::NAMES.iter().map(|n| (n.to_string(), serde_json::json!(o.get(n)))).collect::<serde_json::Map<_, _>>());
    let gradients: Vec<serde_json::Value> = presets.iter().map(|p| serde_json::json!({
        "id": p.id, "light": p.light, "angle": p.gradient.angle, "midpoint": p.gradient.midpoint,
        "stops": p.gradient.stops.iter().map(|(c, s)| serde_json::json!([hex(*c), s])).collect::<Vec<_>>(),
    })).collect();
    if standard.is_empty() && gradients.is_empty() { return None }
    Some(serde_json::json!({ "standard": standard, "gradients": gradients, "overlay": { "dark": ov(css.overlay(false)), "light": ov(css.overlay(true)) } }))
}

/// The schemes in `schemes.json` (in the theme's user-assets folder `dir`): the standard ones in Discord's order, then the
/// gradients. A gradient needs its base theme (Ash for dark ones, Light for light ones). Anything odd is left out; a
/// missing or unreadable file gives none.
pub fn load(dir: &Path) -> Vec<Scheme> {
    let Ok(b) = std::fs::read(dir.join(FILE)) else { return vec![] };
    if b.len() > FILE_MAX { return vec![] }
    serde_json::from_slice::<serde_json::Value>(&b).map(|v| from_json(&v)).unwrap_or_default()
}

/// [`load`] from the parsed file.
pub fn from_json(v: &serde_json::Value) -> Vec<Scheme> {
    let want = wanted();
    let vars_of = |id: &str| -> Option<BTreeMap<String, Color32>> {
        let o = v["standard"][id].as_object()?;
        let m: BTreeMap<String, Color32> = o.iter().filter(|(k, _)| want.contains(&k.as_str())).filter_map(|(k, c)| Some((k.clone(), colour(c.as_str()?)?))).collect();
        (!m.is_empty()).then_some(m)
    };
    let mut out = vec![];
    for (_, id, name, light) in STANDARD {
        if let Some(vars) = vars_of(id) { out.push(Scheme { id: id.to_string(), name: name.to_string(), light: *light, vars, gradient: None }) }
    }
    let overlay = |light: bool| {
        let mut o = if light { Overlay::LIGHT } else { Overlay::DARK };
        for n in Overlay::NAMES {
            if let (Some(f), Some(slot)) = (v["overlay"][if light { "light" } else { "dark" }][n].as_f64().map(|f| f as f32).filter(|f| (0.0..=1.0).contains(f)), o.get_mut(n)) { *slot = f }
        }
        o
    };
    for g in v["gradients"].as_array().into_iter().flatten().take(64) {
        let Some(id) = g["id"].as_str().filter(|s| !s.is_empty() && s.len() <= 40 && s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')) else { continue };
        let light = g["light"].as_bool().unwrap_or(false);
        let Some(base) = vars_of(if light { "light" } else { "ash" }) else { continue };
        let stops: Option<Vec<(Color32, f32)>> = g["stops"].as_array().map(|a| a.iter().map(|s| Some((colour(s[0].as_str()?)?, s[1].as_f64()? as f32))).collect()).unwrap_or(None);
        let Some(stops) = stops.filter(|s| (2..=8).contains(&s.len()) && s.iter().all(|x| (0.0..=100.0).contains(&x.1)) && s.windows(2).all(|w| w[1].1 >= w[0].1)) else { continue };
        let Some(angle) = g["angle"].as_f64().map(|a| a as f32).filter(|a| (0.0..=360.0).contains(a)) else { continue };
        let midpoint = g["midpoint"].as_f64().map(|m| m as f32).filter(|m| (0.0..=100.0).contains(m)).unwrap_or(50.0);
        let key = id.to_ascii_lowercase();
        if out.iter().any(|s: &Scheme| s.id == key) { continue }
        out.push(Scheme { id: key, name: name_of(id), light, vars: base, gradient: Some((Gradient { stops, angle, midpoint }, overlay(light))) });
    }
    out
}

#[cfg(test)]
mod tests;
