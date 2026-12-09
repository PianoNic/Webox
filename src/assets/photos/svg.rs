//! SVG pictures in messages (issue #172): recognised by their content, checked with the theme-icon rules
//! (`icons::check_svg`: no scripts, no external references, size cap) plus caps on elements, nesting and declared size, and
//! rasterised once per decode on the image worker (photos/mod.rs), never per frame. A refused SVG is shown as a file card.
use std::borrow::Cow;
use std::io::Read;

/// Largest side of a thumbnail raster: a message picture is at most 320 pt wide, so 640 px is sharp at 200 % scale.
pub const THUMB_SIDE: u32 = 640;
/// Largest side of the viewer's raster (the full-size view scales the drawing up to this).
pub const FULL_SIDE: u32 = 2048;
/// Most elements (tags) an SVG may have.
const MAX_ELEMENTS: usize = 20_000;
/// Deepest element nesting allowed (real drawings nest a few dozen groups at most).
const MAX_DEPTH: usize = 128;
/// Largest side an SVG may declare (width / height / viewBox), the same as for a raster picture from the network.
const MAX_DECLARED_SIDE: f32 = super::NET_IMAGE_SIDE as f32;

/// Whether `name` / `mime` say SVG (`image/svg+xml`, `.svg`, `.svgz`).
pub fn named_svg(mime: &str, name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    mime.eq_ignore_ascii_case("image/svg+xml") || n.ends_with(".svg") || n.ends_with(".svgz")
}

/// Whether the bytes are SVG markup: `<svg` after an optional BOM, whitespace, XML declaration, comments and doctype; or a
/// gzip stream (`.svgz`) that unpacks to that.
pub fn is_svg(bytes: &[u8]) -> bool { text(bytes).is_some() }

/// The SVG markup in `bytes` (unpacked when gzip, at most `icons::SVG_MAX` bytes), or `None` when it is not SVG.
fn text(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    let data: Cow<[u8]> = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = vec![];
        let cap = crate::assets::icons::SVG_MAX as u64 + 1;
        flate2::read::GzDecoder::new(bytes).take(cap).read_to_end(&mut out).ok()?;
        Cow::Owned(out)
    } else { Cow::Borrowed(bytes) };
    starts_as_svg(&data).then_some(data)
}

fn starts_as_svg(data: &[u8]) -> bool {
    let head = &data[..data.len().min(4096)];
    let head = head.strip_prefix(b"\xef\xbb\xbf").unwrap_or(head);
    let mut s = String::from_utf8_lossy(head).into_owned();
    loop {
        let t = s.trim_start();
        // Skip one prolog item: <?xml ...?>, <!-- ... -->, <!DOCTYPE ...>.
        let end = if t.starts_with("<?") { t.find("?>").map(|i| i + 2) }
            else if t.starts_with("<!--") { t.find("-->").map(|i| i + 3) }
            // `get`, not `[..n]`: binary pictures turn into U+FFFD here, and slicing inside one panics (killed every decode worker)
            else if t.get(..9).is_some_and(|p| p.eq_ignore_ascii_case("<!doctype")) { t.find('>').map(|i| i + 1) }
            else { return t.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("<svg")) && t[4..].starts_with(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/') };
        let Some(end) = end else { return false };
        s = t[end..].to_string();
    }
}

/// Elements and their deepest nesting (a plain scan of the tags; the real parse is usvg's, this only caps the work it gets).
fn structure(s: &str) -> (usize, usize) {
    let (mut count, mut depth, mut deepest) = (0usize, 0usize, 0usize);
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = rest.find('>').unwrap_or(rest.len());
        let tag = &rest[..end];
        if tag.starts_with('/') { depth = depth.saturating_sub(1); }
        else if !(tag.starts_with('?') || tag.starts_with('!')) {
            count += 1;
            if !tag.ends_with('/') { depth += 1; deepest = deepest.max(depth); }
        }
        rest = &rest[end..];
    }
    (count, deepest)
}

/// Checks the SVG and rasterises it: its own size, scaled down to fit `max_side` (thumbnails), or scaled to `max_side` when
/// `fill` (the viewer). Err tells why it was refused (for the log only).
pub fn rasterise(bytes: &[u8], max_side: u32, fill: bool) -> Result<image::RgbaImage, String> {
    #[cfg(test)]
    RASTERS.with(|n| n.set(n.get() + 1));
    let data = text(bytes).ok_or("not SVG markup")?;
    crate::assets::icons::check_svg(&data)?;
    let (elements, depth) = structure(&String::from_utf8_lossy(&data));
    if elements > MAX_ELEMENTS { return Err(format!("{elements} elements (at most {MAX_ELEMENTS})")); }
    if depth > MAX_DEPTH { return Err(format!("nested {depth} deep (at most {MAX_DEPTH})")); }
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default()).map_err(|e| e.to_string())?;
    let (w, h) = (tree.size().width(), tree.size().height());
    if !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0) { return Err("no size".into()); }
    if w.max(h) > MAX_DECLARED_SIDE { return Err(format!("declares {w} x {h} (at most {MAX_DECLARED_SIDE} per side)")); }
    let s = max_side as f32 / w.max(h);
    let s = if fill { s } else { s.min(1.0) };
    let (pw, ph) = (((w * s).round() as u32).clamp(1, max_side), ((h * s).round() as u32).clamp(1, max_side));
    let mut pix = resvg::tiny_skia::Pixmap::new(pw, ph).ok_or("no canvas")?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(pw as f32 / w, ph as f32 / h), &mut pix.as_mut());
    let raw: Vec<u8> = pix.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect();
    image::RgbaImage::from_raw(pw, ph, raw).ok_or_else(|| "raster size".into())
}

/// The SVG as a still picture for copies and grey versions (thumbnail size); `None` when refused.
pub fn still(bytes: &[u8]) -> Option<image::DynamicImage> { rasterise(bytes, THUMB_SIDE, false).ok().map(image::DynamicImage::ImageRgba8) }

#[cfg(test)]
thread_local! {
    /// How many rasterisations ran on this thread (unit tests decode in place, on the test's thread).
    pub static RASTERS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
