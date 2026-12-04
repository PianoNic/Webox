//! The app icons against a hand-made sample in the shape of Discord's script (`tests/fixtures/discord/app-icons-sample.js`:
//! made-up ids and pictures, no Discord data).
use super::*;

const JS: &str = include_str!("../../../../tests/fixtures/discord/app-icons-sample.js");

/// A made-up picture: a plain `w` x `h` PNG.
pub(crate) fn png(w: u32, h: u32) -> Vec<u8> {
    let mut b = vec![];
    image::RgbaImage::from_pixel(w, h, image::Rgba([200, 60, 90, 255])).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
    b
}

#[test]
fn the_icons_are_found_in_the_script() {
    let o = super::super::import_discord::ORIGIN;
    assert_eq!(find(JS), vec![
        ("DEFAULT".to_string(), format!("{o}/assets/sample0default.png")),
        ("SAMPLE_STRIPES".to_string(), format!("{o}/assets/sample1stripes.png")),
        ("SAMPLE_WIDE".to_string(), format!("{o}/assets/sample2wide.png")),
    ], "only Discord's origin, each id once");
    assert!(find("nothing here").is_empty());
}

#[test]
fn only_square_pictures_are_kept_and_large_ones_scaled_down() {
    let p = picture(&png(512, 512)).unwrap();
    let img = image::load_from_memory_with_format(&p, image::ImageFormat::Png).unwrap();
    assert_eq!((img.width(), img.height()), (256, 256));
    assert!(picture(&png(64, 64)).is_some());
    assert!(picture(&png(64, 32)).is_none(), "not square");
    assert!(picture(&png(16, 16)).is_none(), "too small");
    assert!(picture(b"<svg/>").is_none() && picture(&png(64, 64)[..30]).is_none(), "not a whole picture");
    assert_eq!(file_of("SAMPLE_STRIPES"), "app-icons/sample_stripes.png");
    let d = icon_data(&picture(&png(64, 64)).unwrap()).unwrap();
    assert_eq!((d.width, d.height, d.rgba.len()), (64, 64, 64 * 64 * 4));
}

#[test]
fn the_list_round_trips_and_odd_entries_are_left_out() {
    let dir = std::env::temp_dir().join(format!("webox-app-icons-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(DIR)).unwrap();
    for id in ["DEFAULT", "SAMPLE_STRIPES"] { std::fs::write(dir.join(file_of(id)), picture(&png(64, 64)).unwrap()).unwrap(); }
    let mut list = to_json(&["DEFAULT".into(), "SAMPLE_STRIPES".into(), "SAMPLE_GONE".into()]);
    list.as_array_mut().unwrap().push(serde_json::json!({ "id": "../x", "name": "x" }));
    std::fs::write(dir.join(FILE), list.to_string()).unwrap();
    let icons = load(&dir);
    assert_eq!(icons.iter().map(|i| (i.id.as_str(), i.name.as_str())).collect::<Vec<_>>(), [("default", "Default"), ("sample_stripes", "Sample Stripes")],
        "one without its picture and one with an odd id are left out");
    assert_eq!(clear(&dir), 2);
    assert!(load(&dir).is_empty() && !dir.join(DIR).exists());
    let _ = std::fs::remove_dir_all(dir);
}
