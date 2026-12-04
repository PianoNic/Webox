//! Default avatars for people without a profile picture, from the active theme's `avatarFallback` set (docs/theming-engine.md).
//!
//! The picture for a person is picked from a stable hash of their Webex person id, so it stays the same across starts,
//! renames and computers. Discord picks its default avatar as `(user_id >> 22) % 6` (or `discriminator % 5` for legacy
//! accounts, see <https://docs.discord.com/developers/reference>, "Default User Avatar"); Webex ids are no Discord snowflakes,
//! so the id's FNV-1a hash takes the snowflake's place. Never Rust's `DefaultHasher`, which is seeded per process.
use super::round;
use base64::Engine;
use eframe::egui;

/// 64-bit FNV-1a.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

/// The person id in one form: a public API id (base64 of `ciscospark://us/PEOPLE/<uuid>`) becomes its uuid; lower case.
pub fn canonical(id: &str) -> String {
    let id = id.trim();
    let raw = id.trim_end_matches('=');
    let decoded = base64::engine::general_purpose::STANDARD_NO_PAD.decode(raw)
        .or_else(|_| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw)).ok().and_then(|b| String::from_utf8(b).ok());
    match decoded.as_deref().filter(|d| d.starts_with("ciscospark://")).and_then(|d| d.rsplit('/').next()).filter(|u| !u.is_empty()) {
        Some(uuid) => uuid.to_ascii_lowercase(),
        None => id.to_ascii_lowercase(),
    }
}

/// Which of `n` pictures person `id` gets.
pub fn index(id: &str, n: usize) -> usize { if n == 0 { 0 } else { (fnv1a(canonical(id).as_bytes()) % n as u64) as usize } }

/// The textures of the active set; rebuilt when the set changes (another theme, a new import).
#[derive(Default)]
pub struct Textures { hash: u64, tex: Vec<Option<egui::TextureHandle>> }

impl Textures {
    /// The picture for person `id` from `set` (texture of the round-avatar source, like a profile picture's); `None` when
    /// it cannot be decoded.
    pub fn get(&mut self, ctx: &egui::Context, set: &crate::extras::themes::package::AvatarSet, id: &str) -> Option<egui::TextureId> {
        if set.pictures.is_empty() { return None }
        if self.hash != set.hash || self.tex.len() != set.pictures.len() {
            for t in self.tex.drain(..).flatten() { round::forget(ctx, t.id()) }
            self.hash = set.hash;
            self.tex = set.pictures.iter().enumerate().map(|(i, b)| {
                let img = super::decode_limited(b, 1024, 16 << 20).ok()?.to_rgba8();
                let small = image::imageops::thumbnail(&img, super::PHOTO_TEX_SIDE.min(img.width()), super::PHOTO_TEX_SIDE.min(img.height()));
                let t = ctx.load_texture(format!("avatar-fallback:{i}"), egui::ColorImage::from_rgba_unmultiplied([small.width() as usize, small.height() as usize], small.as_raw()), egui::TextureOptions::LINEAR);
                round::register(ctx, t.id(), &img);
                Some(t)
            }).collect();
        }
        self.tex.get(index(id, set.pictures.len()))?.as_ref().map(|t| t.id())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_person_always_gets_the_same_picture() {
        // Fixed values: a change here would give everybody another picture.
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        let id = "8a1b2c3d-0000-4000-8000-123456789abc";
        let i = index(id, 6);
        assert_eq!(i, (fnv1a(id.as_bytes()) % 6) as usize);
        for _ in 0..3 { assert_eq!(index(id, 6), i) }
        // The public API's form of the same id and other cases pick the same picture.
        let hydra = base64::engine::general_purpose::STANDARD.encode(format!("ciscospark://us/PEOPLE/{id}"));
        assert_eq!(canonical(&hydra), id);
        assert_eq!(index(&hydra, 6), i);
        assert_eq!(index(&id.to_uppercase(), 6), i);
        // Spread over the six: a hundred made-up ids use every one.
        let mut seen = [false; 6];
        for k in 0..100 { seen[index(&format!("00000000-0000-4000-8000-{k:012}"), 6)] = true }
        assert!(seen.iter().all(|s| *s));
        assert_eq!(index(id, 0), 0);
        assert_eq!(canonical("Person@Example.com"), "person@example.com");
    }
}
