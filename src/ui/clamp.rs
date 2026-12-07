//! Clamping that never panics. `f32::clamp` panics when the upper bound is below the lower one or either is NaN, and layout
//! bounds such as `rect.right() - width` go below the lower bound whenever a window, panel or popup is narrower than what
//! is subtracted (a tiny window, a zoomed UI, a collapsed panel, the first pass before a layout). Use these instead of a
//! raw `.clamp(lo, hi)` whose `hi` is computed by a subtraction; `tests::no_raw_clamp_with_a_subtracted_bound` enforces it.

use crate::*;

/// `v` within `lo..=hi`; `lo` when the range is empty (`hi < lo`). A NaN bound is ignored, a NaN `v` gives `lo`.
pub(crate) fn clamp_safe(v: f32, lo: f32, hi: f32) -> f32 {
    if hi < lo { return lo; }
    v.max(lo).min(hi)
}

/// `x` kept `inset` in from both edges of `r` (where a popup's caret points at its anchor); the middle of `r` when `r` is
/// narrower than both insets.
pub(crate) fn within_x(x: f32, r: Rect, inset: f32) -> f32 {
    let (lo, hi) = (r.left() + inset, r.right() - inset);
    if hi < lo { return r.center().x; }
    clamp_safe(x, lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_or_nan_range_does_not_panic() {
        assert_eq!(clamp_safe(5.0, 0.0, 10.0), 5.0);
        assert_eq!(clamp_safe(-5.0, 0.0, 10.0), 0.0);
        assert_eq!(clamp_safe(50.0, 0.0, 10.0), 10.0);
        // The crash of WEBOX-CLIENT-3: `min = 0.0, max = -100.5`.
        assert_eq!(clamp_safe(3.0, 0.0, -100.5), 0.0);
        assert_eq!(clamp_safe(3.0, 0.0, f32::NAN), 3.0);
        assert_eq!(clamp_safe(3.0, f32::NAN, 1.0), 1.0);
        assert_eq!(clamp_safe(f32::NAN, 0.0, 1.0), 0.0);
        assert_eq!(clamp_safe(3.0, 0.0, f32::NEG_INFINITY), 0.0);
    }

    #[test]
    fn a_caret_stays_inside_any_body() {
        let body = Rect::from_min_max(pos2(100.0, 0.0), pos2(300.0, 50.0));
        assert_eq!(within_x(0.0, body, 20.0), 120.0);
        assert_eq!(within_x(200.0, body, 20.0), 200.0);
        assert_eq!(within_x(900.0, body, 20.0), 280.0);
        // Narrower than both insets, zero wide, inverted, nothing at all: no panic, a point inside (or at) the body.
        for r in [Rect::from_min_max(pos2(100.0, 0.0), pos2(110.0, 50.0)), Rect::from_min_max(pos2(100.0, 0.0), pos2(100.0, 0.0)),
                  Rect::from_min_max(pos2(100.0, 0.0), pos2(-101.0, -50.0))] {
            assert_eq!(within_x(500.0, r, 22.0), r.center().x);
        }
        let _ = within_x(500.0, Rect::NOTHING, 22.0);
        let _ = within_x(500.0, Rect::NAN, 22.0);
    }

    /// A `.clamp(lo, hi)` in the UI code whose upper bound subtracts something can panic (see the module doc): it has to
    /// keep the bound up with `.max(..)` or use [`clamp_safe`] / [`within_x`]. Integer clamps are checked the same way.
    #[test]
    fn no_raw_clamp_with_a_subtracted_bound() {
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else if p.extension().is_some_and(|x| x == "rs") { out.push(p) }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = vec![];
        for d in ["ui", "extras"] { walk(&root.join(d), &mut files); }
        let needle = concat!(".clamp", "(");
        let mut bad = vec![];
        for f in &files {
            let text = std::fs::read_to_string(f).unwrap();
            for (at, _) in text.match_indices(needle) {
                // The second argument: up to the call's closing parenthesis, after the top-level comma.
                let (mut depth, mut comma, mut end) = (0i32, None, None);
                for (i, c) in text[at + needle.len()..].char_indices() {
                    match c {
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' if depth == 0 => { end = Some(i); break; }
                        ')' | ']' | '}' => depth -= 1,
                        ',' if depth == 0 => comma = Some(i),
                        _ => {}
                    }
                }
                let (Some(comma), Some(end)) = (comma, end) else { continue };
                let args = &text[at + needle.len()..];
                let hi = &args[comma + 1..end];
                if hi.contains(" - ") && !hi.contains(".max(") {
                    let line = text[..at].lines().count();
                    bad.push(format!("{}:{line}: .clamp(..,{hi})", f.strip_prefix(&root).unwrap().display()));
                }
            }
        }
        assert!(bad.is_empty(), "a clamp whose upper bound can fall below the lower one (use ui::clamp::clamp_safe):\n{}", bad.join("\n"));
    }
}
