//! System rows in the chat-app look (`conversation` variant `system: line`, WebCord and Discord): one line left-aligned with
//! the messages, a small coloured icon centred in the avatar column, the sentence from the text column on in the muted colour
//! with each person's name in bold in the normal text colour (a click opens their profile), and the time at the end in a
//! smaller muted font ("Alex Muster started a call that lasted 16 minutes. yesterday at 19:54"). The row has the messages'
//! hover fill and starts a new group, so the next message shows its header again.
use super::*;
use crate::cloud::{SysArg, SysKind, SysPerson};
use rows::{COZY_AVATAR, COZY_AVATAR_X, COZY_GROUP_GAP, COZY_LINE, COZY_PAD, COZY_RIGHT, COZY_TEXT_X};

/// A piece of a system row's sentence: its text, and the person it names (bold, clickable) or `None` for plain text.
#[derive(Debug, PartialEq)]
pub(super) struct Piece { pub text: String, pub person: Option<SysPerson> }

/// A call's length in Discord's words (moment.js's `humanize` steps): "a few seconds" under 45 s, "a minute" under 90 s,
/// "N minutes" (rounded) under 45 min, "an hour" under 90 min, "N hours" under 22 h, then "a day" / "N days".
pub(super) fn call_length(secs: u64) -> String {
    let round = |unit: u64| (secs + unit / 2) / unit;
    match secs {
        0..=44 => crate::trq!("a few seconds").into_owned(),
        45..=89 => crate::trq!("a minute").into_owned(),
        _ if secs < 45 * 60 => crate::trq!("{{0}} minutes", round(60)),
        _ if secs < 90 * 60 => crate::trq!("an hour").into_owned(),
        _ if secs < 22 * 3600 => crate::trq!("{{0}} hours", round(3600)),
        _ if secs < 36 * 3600 => crate::trq!("a day").into_owned(),
        _ => crate::trq!("{{0}} days", round(86_400)),
    }
}

/// The sentence of a system row as pieces: `template` (already translated, `{{0}}`... placeholders) filled with `args`, a
/// person by their name (I am named by `my_name` when it is known, Discord style), a duration in words; neighbouring plain
/// parts are joined. A placeholder without an argument stays.
pub(super) fn pieces(template: &str, args: &[SysArg], my_name: &str) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut push = |text: String, person: Option<SysPerson>| {
        if text.is_empty() { return; }
        match out.last_mut() {
            Some(last) if person.is_none() && last.person.is_none() => last.text.push_str(&text),
            _ => out.push(Piece { text, person }),
        }
    };
    let mut rest = template;
    while let Some(i) = rest.find("{{") {
        let arg = rest[i + 2..].find("}}").and_then(|j| rest[i + 2..i + 2 + j].parse::<usize>().ok().map(|n| (n, i + 2 + j + 2)));
        let Some((n, end)) = arg.filter(|(n, _)| *n < args.len()) else {
            push(rest[..i + 2].to_string(), None);
            rest = &rest[i + 2..];
            continue;
        };
        push(rest[..i].to_string(), None);
        match &args[n] {
            SysArg::Person(p) => push(if p.me && !my_name.trim().is_empty() { my_name.to_string() } else { p.name.clone() }, Some(p.clone())),
            SysArg::Duration(s) => push(call_length(*s), None),
            SysArg::Text(t) => push(t.clone(), None),
        }
        rest = &rest[end..];
    }
    push(rest.to_string(), None);
    out
}

/// The pieces of a system row as shown: its data in the active language, or the Webex sentence (`notice`) as plain text
/// when the row has no data.
pub(super) fn row_pieces(m: &Message, my_name: &str) -> Vec<Piece> {
    match &m.sys {
        Some(ev) => pieces(&crate::trq!(ev.template), &ev.args, my_name),
        None => vec![Piece { text: m.notice.clone(), person: None }],
    }
}

/// The time at the end of a system row: "today at 19:54", "yesterday at 19:54", else "30.11.2026 22:17".
pub(super) fn sys_time(date: &str, time: &str, today: &str, yesterday: &str) -> String {
    if date.is_empty() || date == today { crate::trq!("today at {{0}}", time) }
    else if date == yesterday { crate::trq!("yesterday at {{0}}", time) }
    else { format!("{} {time}", date_de(date)) }
}

/// The icon of a system row (asked for by name: a theme may draw its own, else Momentum's), its colour, and its tilt.
fn kind_icon(kind: SysKind, t: &Th, c: &Mc) -> (&'static str, Color32, f32) {
    match kind {
        SysKind::Call => ("handset-filled", t.green, 0.0),
        // Discord's missed call: the phone grey and tilted.
        SysKind::MissedCall => ("handset-filled", t.text2, std::f32::consts::FRAC_PI_4 * 3.0),
        // Discord's join / leave arrows: the theme's own arrow when it draws one (the Discord theme), else Momentum's tailed
        // arrow turned to point right (in) or left (out); Momentum's own right / left arrows are chevrons.
        SysKind::Join if crate::icons::has_override("arrow-right-bold") => ("arrow-right-bold", t.green, 0.0),
        SysKind::Leave if crate::icons::has_override("arrow-left-bold") => ("arrow-left-bold", c.danger, 0.0),
        SysKind::Join => ("arrow-tail-down-bold", t.green, -std::f32::consts::FRAC_PI_2),
        SysKind::Leave => ("arrow-tail-down-bold", c.danger, std::f32::consts::FRAC_PI_2),
        SysKind::Rename => ("edit-filled", t.text2, 0.0),
        SysKind::Other => ("info-circle-regular", t.text2, 0.0),
    }
}

/// The icon size in the avatar column.
const ICON: f32 = 18.0;

impl App {
    /// Whether the layout asks for chat-app system rows (`conversation` variant `system: line`, WebCord and Discord).
    pub(crate) fn system_lines(&self) -> bool { self.layout.variant(crate::ui::layout::Component::Conversation, "system") == "line" }

    /// A system row in the chat-app look (see the module). A collapsed join/leave row (`Message.group`) opens its list of
    /// people on a click outside the names, like the Webex row.
    pub(super) fn sys_row(&mut self, ui: &mut egui::Ui, t: &Th, c: &Mc, m: &Message) {
        let w = ui.available_width();
        let (today, yesterday) = day_ref(self.client.is_some());
        let parts = row_pieces(m, &self.me.name);
        let kind = m.sys.as_ref().map_or(SysKind::Other, |e| e.kind);
        let size = BODY * super::super::widgets::msg_scale();
        let (muted, bold) = (FontId::proportional(size), FontId::new(size, egui::FontFamily::Name("bold".into())));
        let mut job = egui::text::LayoutJob::default();
        let mut names: Vec<(std::ops::Range<usize>, SysPerson)> = Vec::new();
        let mut at = 0usize;
        let line = |font: &FontId| (font.size * COZY_LINE / BODY).round();
        for p in &parts {
            let (font, col) = if p.person.is_some() { (bold.clone(), t.text1) } else { (muted.clone(), t.text2) };
            let n = p.text.chars().count();
            if let Some(who) = &p.person { names.push((at..at + n, who.clone())); }
            at += n;
            job.append(&p.text, 0.0, egui::TextFormat { font_id: font.clone(), color: col, line_height: Some(line(&font)), ..Default::default() });
        }
        let small = FontId::proportional(12.0 * super::super::widgets::msg_scale());
        job.append(&sys_time(&m.date, &m.time, &today, &yesterday), 4.0, egui::TextFormat { font_id: small, color: t.text2, line_height: Some(line(&muted)), ..Default::default() });
        let tx = COZY_TEXT_X;
        job.wrap.max_width = (w - SB_W - COZY_RIGHT - tx).max(40.0);
        let g = ui.fonts(|f| f.layout_job(job));
        let row_h = COZY_GROUP_GAP + COZY_PAD + g.size().y.max(COZY_LINE) + COZY_PAD;
        let (row, resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click());
        record_row(ui.ctx(), &m.id, row);
        self.info_row_select(ui, m, row);
        let boxr = Rect::from_min_max(pos2(row.left(), row.top() + COZY_GROUP_GAP), pos2(row.right() - SB_W, row.bottom()));
        if !ui.is_rect_visible(row.expand(40.0)) { return; }
        let hovered = super::super::widgets::hover_ok(ui, boxr);
        let p = ui.painter().clone();
        if hovered { p.rect_filled(boxr, egui::CornerRadius { nw: 0, sw: 0, ne: 4, se: 4 }, t.hover); }
        let top = boxr.top() + COZY_PAD;
        let (icon, col, tilt) = kind_icon(kind, t, c);
        let ir = Rect::from_center_size(pos2(row.left() + COZY_AVATAR_X + COZY_AVATAR / 2.0, top + COZY_LINE / 2.0), Vec2::splat(ICON));
        if tilt == 0.0 { self.icons.paint(ui, icon, ir, col) } else { self.icons.paint_rotated(ui, icon, ir, col, tilt) }
        let origin = pos2(row.left() + tx, top);
        let name_at = |pt: egui::Pos2| -> Option<SysPerson> {
            if !Rect::from_min_size(origin, g.size()).contains(pt) { return None; }
            let i = g.cursor_from_pos(pt - origin).ccursor.index;
            names.iter().find(|(r, _)| r.contains(&i)).map(|(_, who)| who.clone())
        };
        let hit = resp.hover_pos().and_then(name_at);
        if hit.is_some() || (resp.hovered() && !m.group.is_empty()) { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        // A hovered name is underlined, as in Discord.
        if let Some(who) = &hit {
            if let Some((r, _)) = names.iter().find(|(_, x)| x == who) {
                for s in sel_rects(&g, r.start, r.end) { p.hline(origin.x + s.left()..=origin.x + s.right(), origin.y + s.bottom() - 2.0, Stroke::new(1.0_f32, t.text1)); }
            }
        }
        p.galley(origin, g.clone(), t.text2);
        if resp.clicked() {
            if let Some(who) = resp.interact_pointer_pos().and_then(name_at) {
                let key = if who.id.is_empty() { who.email.clone() } else { who.id.clone() };
                self.mention_open(&ui.ctx().clone(), &format!("{key}\u{1}{}", who.name));
                return;
            }
        }
        if !m.group.is_empty() { self.group_popover(ui, c, m, &resp, pos2(row.left() + tx, boxr.bottom())); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str, me: bool) -> SysArg { SysArg::Person(SysPerson { name: name.into(), id: format!("{name}-id"), email: String::new(), me }) }
    /// The pieces as (text, bold) pairs.
    fn shown(p: &[Piece]) -> Vec<(String, bool)> { p.iter().map(|x| (x.text.clone(), x.person.is_some())).collect() }

    #[test]
    fn call_lengths_in_words() {
        assert_eq!(call_length(0), crate::trq!("a few seconds"));
        assert_eq!(call_length(44), crate::trq!("a few seconds"));
        assert_eq!(call_length(45), crate::trq!("a minute"));
        assert_eq!(call_length(89), crate::trq!("a minute"));
        assert_eq!(call_length(90), crate::trq!("{{0}} minutes", 2), "rounded, as moment.js does");
        assert_eq!(call_length(16 * 60 + 10), crate::trq!("{{0}} minutes", 16));
        assert_eq!(call_length(44 * 60 + 59), crate::trq!("{{0}} minutes", 45));
        assert_eq!(call_length(45 * 60), crate::trq!("an hour"));
        assert_eq!(call_length(90 * 60), crate::trq!("{{0}} hours", 2));
        assert_eq!(call_length(22 * 3600), crate::trq!("a day"));
        assert_eq!(call_length(3 * 86_400), crate::trq!("{{0}} days", 3));
    }

    #[test]
    fn sentence_pieces_name_people_in_bold() {
        let p = pieces("{{0}} started a call that lasted {{1}}.", &[person("Trävis", false), SysArg::Duration(16 * 60)], "Alex Muster");
        assert_eq!(shown(&p), [("Trävis".to_string(), true), (format!(" started a call that lasted {}.", call_length(16 * 60)), false)]);
        assert_eq!(p[0].person.as_ref().map(|x| x.id.as_str()), Some("Trävis-id"), "the name keeps who it is, for the profile");
        // Missed: "You" stays a word, the caller is the name.
        let p = pieces("You missed a call from {{0}} that lasted {{1}}.", &[person("Trävis", false), SysArg::Duration(3)], "Alex Muster");
        assert_eq!(shown(&p), [("You missed a call from ".into(), false), ("Trävis".into(), true), (format!(" that lasted {}.", call_length(3)), false)]);
        // Two people and plain text; the order of the placeholders follows the (translated) sentence.
        let p = pieces("{{1}} wurde von {{0}} hinzugefügt ({{2}}).", &[person("Ann", false), person("Ben", false), SysArg::Text("3".into())], "");
        assert_eq!(shown(&p), [("Ben".into(), true), (" wurde von ".into(), false), ("Ann".into(), true), (" hinzugefügt (3).".into(), false)]);
        // A placeholder without an argument stays as it is; no placeholder at all is one plain piece.
        assert_eq!(shown(&pieces("{{0}} and {{5}}", &[person("Ann", false)], "")), [("Ann".into(), true), (" and {{5}}".into(), false)]);
        assert_eq!(shown(&pieces("This starts the space.", &[], "")), [("This starts the space.".into(), false)]);
    }

    #[test]
    fn my_own_name_not_you() {
        // Discord names me like anyone else: my own name (the account's), bold and clickable.
        let p = pieces("{{0}} started a call that lasted {{1}}.", &[person("me@example.com", true), SysArg::Duration(125)], "Alex Muster");
        assert_eq!(shown(&p)[0], ("Alex Muster".into(), true));
        assert!(p[0].person.as_ref().is_some_and(|x| x.me));
        // Without a known own name, the name the activity gave.
        let p = pieces("{{0}} left the space.", &[person("Alex M.", true)], " ");
        assert_eq!(shown(&p)[0], ("Alex M.".into(), true));
    }

    #[test]
    fn rows_without_data_show_their_webex_sentence() {
        let m = Message { notice: "Jonas Weber was unavailable.".into(), ..Default::default() };
        assert_eq!(shown(&row_pieces(&m, "Alex Muster")), [("Jonas Weber was unavailable.".into(), false)]);
        let ev = crate::cloud::SysEvent { kind: SysKind::Leave, template: "{{0}} left the space.", args: vec![person("Mara Lind", false)] };
        let m = Message { notice: "x".into(), sys: Some(Box::new(ev)), ..Default::default() };
        assert_eq!(shown(&row_pieces(&m, "Alex Muster")), [("Mara Lind".into(), true), (crate::trq!("{{0}} left the space.").replace("{{0}}", ""), false)]);
    }

    #[test]
    fn time_at_the_end() {
        assert_eq!(sys_time("2026-12-04", "19:54", "2026-12-04", "2026-12-03"), crate::trq!("today at {{0}}", "19:54"));
        assert_eq!(sys_time("2026-12-03", "19:54", "2026-12-04", "2026-12-03"), crate::trq!("yesterday at {{0}}", "19:54"));
        assert_eq!(sys_time("2026-11-30", "22:17", "2026-12-04", "2026-12-03"), "30.11.2026 22:17");
    }
}
