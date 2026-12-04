//! The backdrop of a Discord gradient scheme (extras/themes/discord_schemes.rs): the gradient behind the whole window with
//! Discord's overlay (black in dark schemes, white in light ones) over it, as Discord paints `custom-theme-background`.
//! Surfaces with an overlay of their own (the conversation) paint the gradient under it again ([`surface`]), so overlays
//! never stack.
//!
//! The gradient is drawn once into a small texture (an eighth of the window in each direction; linear filtering makes it
//! smooth, a gradient has no detail to lose) and made again only when the scheme or the window's size changes. A frame
//! draws it as one textured quad: nothing is computed per frame.
use crate::extras::themes::discord_schemes::Gradient;
use eframe::egui::{self, pos2, Color32, Painter, Rect};
use std::cell::RefCell;
use std::rc::Rc;

/// The active gradient: its scheme id (the texture's key), the gradient, and the base colour and opacity of the window's
/// overlay.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Backdrop { pub id: String, pub gradient: Gradient, pub ink: Color32, pub alpha: f32 }

/// What the gradient texture was made for: scheme id and texel size.
type TexKey = (String, u32, u32);

thread_local! {
    static CUR: RefCell<Option<Rc<Backdrop>>> = const { RefCell::new(None) };
    static TEX: RefCell<Option<(TexKey, egui::TextureHandle)>> = const { RefCell::new(None) };
}

/// Sets the backdrop (`None`: the window's own background). Set by `resolve_theme`.
pub(crate) fn set(b: Option<Backdrop>) {
    CUR.with(|c| { let mut c = c.borrow_mut(); if c.as_deref() != b.as_ref() { *c = b.map(Rc::new) } });
    if !active() { TEX.with(|t| *t.borrow_mut() = None) } // the texture goes with the scheme
}

pub(crate) fn active() -> bool { CUR.with(|c| c.borrow().is_some()) }

/// The texture's size for a window of `w` x `h` points: an eighth of it, 2 to 512 texels a side.
pub(crate) fn texels(w: f32, h: f32) -> (u32, u32) { (((w / 8.0).ceil() as u32).clamp(2, 512), ((h / 8.0).ceil() as u32).clamp(2, 512)) }

/// The gradient over a `w` x `h` window as a `tw` x `th` picture (each texel the colour at its centre).
pub(crate) fn picture(g: &Gradient, w: f32, h: f32, tw: u32, th: u32) -> egui::ColorImage {
    let mut px = Vec::with_capacity((tw * th) as usize);
    for y in 0..th {
        for x in 0..tw {
            let (cx, cy) = ((x as f32 + 0.5) * w / tw as f32, (y as f32 + 0.5) * h / th as f32);
            px.push(g.at(g.position(w, h, cx, cy)));
        }
    }
    egui::ColorImage { size: [tw as usize, th as usize], pixels: px }
}

/// The gradient texture for the window `screen`, made when the scheme or the size changed.
fn texture(ctx: &egui::Context, b: &Backdrop, screen: Rect) -> egui::TextureId {
    let (tw, th) = texels(screen.width(), screen.height());
    let key = (b.id.clone(), tw, th);
    TEX.with(|t| {
        let mut t = t.borrow_mut();
        if let Some((k, tex)) = t.as_ref() { if *k == key { return tex.id() } }
        let tex = ctx.load_texture(format!("backdrop-{}", b.id), picture(&b.gradient, screen.width(), screen.height(), tw, th), egui::TextureOptions::LINEAR);
        let id = tex.id();
        *t = Some((key, tex));
        id
    })
}

/// Paints the backdrop behind the window: the gradient, then the window's overlay. False when there is none.
pub(crate) fn paint(ctx: &egui::Context) -> bool {
    let Some(b) = CUR.with(|c| c.borrow().clone()) else { return false };
    let screen = ctx.screen_rect();
    let p = ctx.layer_painter(egui::LayerId::background());
    p.image(texture(ctx, &b, screen), screen, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    p.rect_filled(screen, 0.0, crate::alpha(b.ink, b.alpha));
    true
}

/// Paints the gradient (without overlay) under a surface `r` that brings its own overlay (the conversation), so the window's
/// overlay does not show through it. Does nothing without a backdrop.
pub(crate) fn surface(p: &Painter, r: Rect) {
    let Some(b) = CUR.with(|c| c.borrow().clone()) else { return };
    let screen = p.ctx().screen_rect();
    let r = r.intersect(screen);
    if r.width() <= 0.0 || r.height() <= 0.0 { return }
    let uv = Rect::from_min_max(pos2((r.left() - screen.left()) / screen.width(), (r.top() - screen.top()) / screen.height()),
        pos2((r.right() - screen.left()) / screen.width(), (r.bottom() - screen.top()) / screen.height()));
    p.image(texture(p.ctx(), &b, screen), r, uv, Color32::WHITE);
}
