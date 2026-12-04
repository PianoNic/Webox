use super::*;

fn person(id: &str, name: &str, email: &str) -> Person { Person { id: id.into(), name: name.into(), email: email.into(), ..Default::default() } }

#[test]
fn one_person_is_a_direct_chat_and_several_are_a_group() {
    let (a, b, c) = (person("a", "Anna Muster", "anna@x.example"), person("", "", "ben@x.example"), person("c", "Chris", "chris@x.example"));
    assert_eq!(plan(&[], ""), Plan::Nothing);
    assert_eq!(plan(std::slice::from_ref(&a), "ignored"), Plan::Direct("a".into()));
    // Known only by address: the address is who.
    assert_eq!(plan(std::slice::from_ref(&b), ""), Plan::Direct("ben@x.example".into()));
    assert_eq!(plan(&[a.clone(), b.clone(), c.clone()], ""), Plan::Group { title: "Anna, ben, Chris".into(), who: vec!["a".into(), "ben@x.example".into(), "c".into()] });
    assert_eq!(plan(&[a.clone(), c.clone()], "  Lunch  "), Plan::Group { title: "Lunch".into(), who: vec!["a".into(), "c".into()] });
    assert_eq!(plan(&[a, c], "   "), Plan::Group { title: "Anna, Chris".into(), who: vec!["a".into(), "c".into()] });
}

#[test]
fn the_default_group_name_is_the_first_names() {
    let ppl = [person("1", "Anna Muster", ""), person("2", "Ben", ""), person("3", "Chris van Dyke", ""), person("4", "", "dora@x.example"), person("5", "eve@x.example", "eve@x.example")];
    assert_eq!(default_name(&ppl), "Anna, Ben, Chris, dora, eve");
}

#[test]
fn recent_chats_come_first_then_contacts_then_the_directory() {
    let me = person("me", "Me Self", "me@x.example");
    let recent = vec![person("b", "Ben Meier", "ben@x.example")];
    let contacts = vec![me.clone(), person("a", "Anna Muster", "anna@x.example"), person("b2", "Ben Meier", "BEN@x.example")];
    let dir = vec![person("z", "Zoe Ammann", "zoe@x.example"), person("a", "Anna Muster", "")];
    let ids = |v: Vec<Person>| v.into_iter().map(|p| if p.id.is_empty() { p.email } else { p.id }).collect::<Vec<_>>();
    assert_eq!(ids(candidates(&recent, &contacts, &dir, &[], "", &me)), ["b", "a", "z"]);
    assert_eq!(ids(candidates(&recent, &contacts, &dir, &[], "MUST", &me)), ["a"]); // the name, any case
    assert_eq!(ids(candidates(&recent, &contacts, &dir, &[], "zoe@", &me)), ["z"]); // the e-mail
    // A chosen person from an earlier search stays in the list.
    let picked = vec![person("q", "Quinn", "q@x.example")];
    assert_eq!(ids(candidates(&recent, &contacts, &[], &picked, "", &me)), ["b", "a", "q"]);
    // An address nobody has can be added as it is; a known one is not offered twice, my own never.
    assert_eq!(ids(candidates(&recent, &contacts, &[], &[], "new@y.example", &me)), ["new@y.example"]);
    assert_eq!(ids(candidates(&recent, &contacts, &[], &[], "anna@x.example", &me)), ["a"]);
    assert!(candidates(&recent, &contacts, &[], &[], "me@x.example", &me).is_empty());
}

#[test]
fn only_addresses_are_added_by_address() {
    assert!(email_entry("ann@x.example").is_some());
    for q in ["ann", "ann@", "@x.example", "ann@x", "ann@.example", "a nn@x.example", "ann@x.example."] { assert!(email_entry(q).is_none(), "{q}"); }
}

#[test]
fn the_popout_opens_under_the_plus_and_stays_in_the_window() {
    let screen = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(1280.0, 800.0));
    let size = Vec2::new(W, height(1, 5, false));
    // The + next to "Direct messages": under it, left edges together.
    let plus = Rect::from_min_size(pos2(343.0, 230.0), Vec2::splat(16.0));
    assert_eq!(place(plus, size, screen).min, pos2(343.0, 254.0));
    // Near the right edge: moved left to stay 8 inside.
    let right = Rect::from_min_size(pos2(1200.0, 100.0), Vec2::splat(16.0));
    assert_eq!(place(right, size, screen).right(), 1272.0);
    // Low in the window: above the anchor.
    let low = Rect::from_min_size(pos2(343.0, 700.0), Vec2::splat(16.0));
    assert_eq!(place(low, size, screen).bottom(), 692.0);
    // No room above or below: as low as fits.
    let tiny = Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(600.0, 440.0));
    assert_eq!(place(Rect::from_min_size(pos2(10.0, 200.0), Vec2::splat(16.0)), size, tiny).bottom(), 432.0);
}

#[test]
fn chips_wrap_and_the_group_section_adds_height() {
    let (at, text, lines) = chip_flow(&[], 380.0);
    assert!(at.is_empty());
    assert_eq!((text, lines), (Vec2::ZERO, 1));
    let (at, text, lines) = chip_flow(&[100.0, 100.0], 380.0);
    assert_eq!(at, vec![Vec2::ZERO, Vec2::new(104.0, 0.0)]);
    assert_eq!((text, lines), (Vec2::new(208.0, 0.0), 1));
    // A third chip leaves the text field too little room: it goes to the next line.
    let (_, text, lines) = chip_flow(&[100.0, 100.0, 100.0], 380.0);
    assert_eq!((text, lines), (Vec2::new(0.0, CHIP_H + CHIP_GAP), 2));
    assert_eq!(height(2, 3, false) - height(1, 3, false), CHIP_H + CHIP_GAP);
    assert_eq!(height(1, 9, false), height(1, MAX_ROWS, false)); // the list scrolls beyond five rows
    assert_eq!(height(1, 0, false), height(1, 1, false)); // room for "No one found."
    assert_eq!(height(1, 3, true) - height(1, 3, false), 8.0 + NAME_H + 8.0 + CHECK_H);
}

#[test]
fn the_popups_follow_the_theme_switch() {
    crate::ui::look::set(crate::ui::look::Look { popups_flat: true, ..Default::default() });
    assert!(on());
    crate::ui::look::set(crate::ui::look::Look::default());
    assert!(!on());
}
