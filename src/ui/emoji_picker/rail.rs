//! The emoji picker as the tabbed popout's "Emojis" tab (conversation variant `pickers: tabs`, WebCord): the search field
//! (accent border while focused) with the skin-tone button beside it (a hand in the chosen tone), a category rail on the
//! left that scrolls the grid to its section, sections with an icon, a name and a collapse chevron ("Recently used" first),
//! a grid of 40 pt cells with 32 pt emoji, and a footer naming the emoji under the pointer with its shortcode. Same data,
//! recents and tone as the popup picker (`super`). Colours are the theme's roles and `popout.*`.
use super::*;
use crate::ui::theme::values::C;

const SEARCH_H: f32 = 36.0;
const RAIL_W: f32 = 48.0;
const FOOT_H: f32 = 48.0;
/// The hand on the skin-tone button and in its chooser.
const HAND: &str = "\u{270B}";

enum R { Head(usize, String), Cells(Vec<usize>) }

/// The tabbed popout's frame in `ui`: shadow, surface (`popout.background`), border, and the tab pills (label, selected)
/// at its top. Returns the index of a clicked pill.
pub(crate) fn popout_frame(ui: &mut egui::Ui, t: &Th, rect: Rect, tabs: &[(String, bool)]) -> Option<usize> {
    let p = ui.painter().clone();
    // A theme's flat look (ui/menu/flat.rs): the menus' shadow, no border, smaller tab corners.
    let fl = crate::ui::menu::flat();
    let shadow = if fl { egui::Shadow { offset: [0, 8], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 61 }) } }
                 else { egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.light { 40 } else { 110 }) } };
    p.add(shadow.as_shape(rect, 8.0));
    p.rect_filled(rect, 8.0, t.c(C::Popout));
    if !fl { p.rect_stroke(rect, 8.0, Stroke::new(1.0_f32, t.sep), egui::StrokeKind::Inside); }
    let tab_r = if fl { 4.0 } else { 8.0 };
    let mut x = rect.left() + 12.0;
    let mut hit = None;
    for (i, (label, on)) in tabs.iter().enumerate() {
        let font = if *on { F::Secondary.semibold() } else { F::Secondary.font() };
        let tw = p.layout_no_wrap(label.clone(), font.clone(), t.text1).size().x;
        let tr = Rect::from_min_size(pos2(x, rect.top() + 9.0), Vec2::new(tw + 24.0, 28.0));
        let resp = ui.interact(tr, egui::Id::new(("popout-tab", i)), Sense::click());
        if *on { p.rect_filled(tr, tab_r, t.selected); } else if resp.hovered() { p.rect_filled(tr, tab_r, t.hover); }
        p.text(tr.center(), egui::Align2::CENTER_CENTER, label, font, if *on { t.text1 } else { t.text2 });
        if resp.hovered() { ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand); }
        if resp.clicked() { hit = Some(i); }
        x += tr.width() + 4.0;
    }
    p.hline((rect.left() + 1.0)..=(rect.right() - 1.0), rect.top() + crate::ui::gif_picker::TABS_HEAD - 4.0, Stroke::new(1.0_f32, t.sep));
    hit
}

impl App {
    /// The emoji picker alone in the tabbed popout (reacting to a message with `pickers: tabs`): its Emojis tab only, above
    /// `anchor`; Esc, a click elsewhere or a pick closes it.
    pub(super) fn emoji_popout(&mut self, ui: &mut egui::Ui, anchor: Rect, on_pick: &mut dyn FnMut(&str)) {
        let ctx = ui.ctx().clone();
        let open_id = egui::Id::new("emoji-open");
        if !ctx.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false) { return; }
        let t = self.applied.unwrap_or_else(crate::dark);
        let rect = crate::ui::gif_picker::tabs_rect(ctx.screen_rect(), anchor);
        egui::Area::new(egui::Id::new("emoji-popout")).fixed_pos(rect.min).order(egui::Order::Foreground).interactable(true).show(&ctx, |ui| {
            ui.set_clip_rect(rect.expand(24.0));
            let _ = ui.allocate_exact_size(rect.size(), Sense::click());
            popout_frame(ui, &t, rect, &[(crate::trq!("Emojis").into_owned(), true)]);
        });
        let mut got: Option<String> = None;
        self.emoji_picker_rail(ui, Rect::from_min_max(pos2(rect.left(), rect.top() + crate::ui::gif_picker::TABS_HEAD - 6.0), rect.max), &mut |e| got = Some(e.to_string()));
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape)) || got.is_some();
        if let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
            let tones = Rect::from_min_size(pos2(rect.right() - 60.0, rect.top()), Vec2::new(60.0, 300.0)); // the skin-tone chooser may hang out
            if !rect.contains(pos) && !anchor.contains(pos) && !tones.contains(pos) { close = true; }
        }
        if let Some(e) = got { on_pick(&e); }
        if close { ctx.data_mut(|d| d.insert_temp(open_id, false)); }
    }

    /// Draws the tab in `rect` (inside the popout, which owns Esc and outside clicks); `on_pick` gets the chosen emoji.
    pub(super) fn emoji_picker_rail(&mut self, ui: &mut egui::Ui, rect: Rect, on_pick: &mut dyn FnMut(&str)) {
        let ctx = ui.ctx().clone();
        let ui_id = egui::Id::new("emoji-ui");
        let mut st: Ui = ctx.data(|d| d.get_temp(ui_id)).unwrap_or_default();
        let tone: usize = self.settings["emoji_tone"].as_u64().unwrap_or(0).min(5) as usize;
        let t = self.applied.unwrap_or_else(crate::dark);

        let search = Rect::from_min_size(rect.min + Vec2::new(12.0, 6.0), Vec2::new(rect.width() - 24.0 - SEARCH_H - 8.0, SEARCH_H));
        let tone_btn = Rect::from_min_size(pos2(search.right() + 8.0, search.top()), Vec2::splat(SEARCH_H));
        let body = Rect::from_min_max(pos2(rect.left(), search.bottom() + 10.0), pos2(rect.right(), rect.bottom() - FOOT_H));
        let rail = Rect::from_min_max(body.min, pos2(body.left() + RAIL_W, body.bottom()));
        let grid = Rect::from_min_max(pos2(rail.right() + 8.0, body.top()), pos2(body.right() - 2.0, body.bottom()));
        let foot = Rect::from_min_max(pos2(rect.left(), body.bottom()), rect.max);
        let cols = (((grid.width() - 12.0) / CELL).floor() as usize).max(1);

        // Rows: the search results, or recents + every category (a collapsed one keeps only its heading).
        let all = entries();
        let q = st.query.trim().to_lowercase();
        let mut rows: Vec<R> = Vec::new();
        let mut flat: Vec<usize> = Vec::new();
        let push = |rows: &mut Vec<R>, flat: &mut Vec<usize>, tab: usize, title: String, idx: Vec<usize>, open: bool| {
            if idx.is_empty() { return; }
            rows.push(R::Head(tab, title));
            if !open { return; }
            for c in idx.chunks(cols) { flat.extend_from_slice(c); rows.push(R::Cells(c.to_vec())); }
        };
        if q.is_empty() {
            let rec: Vec<usize> = self.emoji_recents().iter().filter_map(|r| all.iter().position(|e| &e.ch == r)).collect();
            push(&mut rows, &mut flat, 0, tr(TITLES[0]).to_string(), rec, st.collapsed & 1 == 0);
            for (g, title) in TITLES.iter().enumerate().take(8).skip(1) { push(&mut rows, &mut flat, g, tr(title).to_string(), (0..all.len()).filter(|i| all[*i].group as usize == g).collect(), st.collapsed & (1 << g) == 0); }
        } else {
            let hits: Vec<usize> = (0..all.len()).filter(|i| all[*i].hay.contains(&q)).collect();
            push(&mut rows, &mut flat, 0, crate::trq!("%1 search results", hits.len()), hits, true);
        }
        let row_h = |r: &R| if matches!(r, R::Head(..)) { HEAD_H } else { CELL };
        let total: f32 = rows.iter().map(row_h).sum::<f32>() + 8.0;
        let mut head_y: Vec<(usize, f32)> = Vec::new();
        { let mut y = 0.0; for r in &rows { if let R::Head(k, _) = r { head_y.push((*k, y)); } y += row_h(r); } }

        // Keyboard: arrows move the selection (Left / Right only while the search is empty), Enter picks.
        let mut pick: Option<String> = None;
        let n = flat.len();
        if n > 0 {
            let step = |st: &mut Ui, d: isize| { let cur = st.sel.map_or(-1, |s| s as isize); st.sel = Some((cur + d).min(n as isize - 1).max(0) as usize); st.scroll_to_sel = true; };
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) { step(&mut st, cols as isize); }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) { step(&mut st, -(cols as isize)); }
            if q.is_empty() {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)) { step(&mut st, 1); }
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) { step(&mut st, -1); }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                let e = &all[flat[st.sel.unwrap_or(0).min(n - 1)]];
                pick = Some(toned(&e.ch, tone).unwrap_or_else(|| e.ch.clone()));
            }
        }
        let mut hovered: Option<usize> = None;
        let mut toggle: Option<usize> = None;

        // Above the popout's frame, also after a click on the frame's tab row brought that one forward.
        ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("emoji-rail")));
        egui::Area::new(egui::Id::new("emoji-rail")).fixed_pos(rect.min).order(egui::Order::Foreground).interactable(true).show(&ctx, |ui| {
            ui.set_clip_rect(rect);
            let _ = ui.allocate_exact_size(rect.size(), Sense::click());
            let p = ui.painter().clone();
            let card = t.c(C::PopoutCard);

            // Search field: filled, the accent border while focused, the magnifier at its left.
            let search_id = egui::Id::new("emoji-search");
            let focused = ui.memory(|m| m.has_focus(search_id));
            p.rect_filled(search, 8.0, card);
            if focused { p.rect_stroke(search, 8.0, Stroke::new(1.0_f32, t.accent), egui::StrokeKind::Inside); }
            self.icons.paint(ui, "search-regular", Rect::from_center_size(search.left_center() + Vec2::new(18.0, 0.0), Vec2::splat(16.0)), t.text2);
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(search.min + Vec2::new(36.0, 0.0), search.max - Vec2::new(32.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let r = c.add(egui::TextEdit::singleline(&mut st.query).id(search_id).hint_text(RichText::new(tr("Search")).color(t.text2).size(14.0)).text_color(t.text1)
                .frame(false).margin(Vec2::ZERO).font(F::Body.font()).desired_width(search.width() - 72.0));
            if st.focus { r.request_focus(); st.focus = false; }
            if r.changed() { st.sel = None; st.jump = Some(0.0); }
            if !st.query.is_empty() {
                let xr = Rect::from_center_size(pos2(search.right() - 16.0, search.center().y), Vec2::splat(18.0));
                let xresp = ui.interact(xr, egui::Id::new("emoji-clear"), Sense::click());
                self.icons.paint(ui, "cancel-regular", Rect::from_center_size(xr.center(), Vec2::splat(11.0)), if xresp.hovered() { t.text1 } else { t.text2 });
                if xresp.clicked() { st.query.clear(); st.jump = Some(0.0); }
            }
            // The skin-tone button: the hand in the chosen tone.
            let tresp = ui.interact(tone_btn, egui::Id::new("emoji-tone"), Sense::click());
            if tresp.hovered() || st.tone_open { p.rect_filled(tone_btn, 8.0, t.hover); ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
            let hand = toned(HAND, tone).unwrap_or_else(|| HAND.to_string());
            let _ = self.icons.emoji(ui, &hand, Rect::from_center_size(tone_btn.center(), Vec2::splat(24.0)));
            if tresp.on_hover_text(tr("Skin tone")).clicked() { st.tone_open = !st.tone_open; }

            // Category rail: one button per section there is; the one in view is highlighted, a click scrolls to it.
            p.rect_filled(rail, egui::CornerRadius::ZERO, t.win);
            let offset = ctx.data(|d| d.get_temp::<f32>(egui::Id::new("emoji-offset"))).unwrap_or(0.0);
            let active = head_y.iter().rev().find(|(_, y)| *y <= offset + 8.0).map(|(k, _)| *k).unwrap_or(0);
            if q.is_empty() {
                let mut y = rail.top() + 6.0;
                for &(k, hy) in &head_y {
                    let br = Rect::from_min_size(pos2(rail.center().x - 16.0, y), Vec2::splat(32.0));
                    let resp = ui.interact(br, egui::Id::new(("emoji-rail-tab", k)), Sense::click());
                    let on = active == k;
                    if on { p.rect_filled(br, 8.0, t.selected); } else if resp.hovered() { p.rect_filled(br, 8.0, t.hover); }
                    self.icons.paint(ui, TAB_ICONS[k], Rect::from_center_size(br.center(), Vec2::splat(20.0)), if on || resp.hovered() { t.text1 } else { t.text2 });
                    if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                    if resp.on_hover_text(tr(TITLES[k])).clicked() { st.jump = Some(hy); }
                    y += 36.0;
                }
            }

            // Grid: virtualised, the sections' headings clickable (collapse / expand).
            let mut gui = ui.new_child(egui::UiBuilder::new().max_rect(grid));
            let mut sa = crate::ui::widgets::vscroll().id_salt("emoji-rail-scroll").auto_shrink([false; 2]);
            if let Some(y) = st.jump.take() { sa = sa.vertical_scroll_offset(y); }
            else if st.scroll_to_sel {
                if let Some(s) = st.sel {
                    let (mut y, mut count, mut target) = (0.0, 0usize, None);
                    for r in &rows { match r { R::Head(..) => y += HEAD_H, R::Cells(c) => { if s >= count && s < count + c.len() { target = Some(y); } count += c.len(); y += CELL; } } }
                    if let Some(ty) = target {
                        if ty < offset { sa = sa.vertical_scroll_offset(ty - HEAD_H.min(ty)); } else if ty + CELL > offset + grid.height() { sa = sa.vertical_scroll_offset(ty + CELL - grid.height()); }
                    }
                }
                st.scroll_to_sel = false;
            }
            gui.spacing_mut().scroll = crate::ui::autoscroll::themed_scroll(egui::style::ScrollStyle { bar_width: 8.0, bar_inner_margin: 1.0, bar_outer_margin: 0.0, ..egui::style::ScrollStyle::solid() });
            let out = sa.show_viewport(&mut gui, |ui, vp| {
                let (area, _) = ui.allocate_exact_size(Vec2::new(grid.width() - 12.0, total), Sense::hover());
                if flat.is_empty() && !q.is_empty() {
                    let g = ui.painter().layout(tr("We can't find a matching emoji. Try something else, there are plenty to choose from.").to_string(), F::Label.font(), t.text2, area.width() - 40.0);
                    ui.painter().galley(pos2(area.left() + 20.0, area.top() + 40.0), g, t.text2);
                    return;
                }
                let (mut y, mut count) = (0.0, 0usize);
                for r in &rows {
                    let h = row_h(r);
                    let visible = y + h >= vp.top() - 1.0 && y <= vp.bottom() + 1.0;
                    match r {
                        R::Head(k, title) => if visible {
                            let hr = Rect::from_min_size(area.min + Vec2::new(0.0, y), Vec2::new(area.width(), HEAD_H));
                            let resp = ui.interact(hr, egui::Id::new(("emoji-head", *k)), if q.is_empty() { Sense::click() } else { Sense::hover() });
                            let ink = if resp.hovered() && q.is_empty() { t.text1 } else { t.text2 };
                            self.icons.paint(ui, TAB_ICONS[*k], Rect::from_center_size(pos2(hr.left() + 10.0, hr.center().y), Vec2::splat(16.0)), ink);
                            let g = ui.painter().text(pos2(hr.left() + 24.0, hr.center().y), egui::Align2::LEFT_CENTER, title, F::Secondary.semibold(), ink);
                            if q.is_empty() {
                                let open = st.collapsed & (1 << *k) == 0;
                                self.icons.paint(ui, if open { "arrow-down-regular" } else { "arrow-right-regular" }, Rect::from_center_size(pos2(g.right() + 10.0, hr.center().y), Vec2::splat(12.0)), ink);
                                if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                                if resp.clicked() { toggle = Some(*k); }
                            }
                        },
                        R::Cells(cells) => {
                            for (i, &ei) in cells.iter().enumerate() {
                                if !visible { continue }
                                let e = &all[ei];
                                let cell = Rect::from_min_size(area.min + Vec2::new(i as f32 * CELL, y), Vec2::splat(CELL));
                                let resp = ui.interact(cell, egui::Id::new(("emoji-cell", ei, count + i)), Sense::click());
                                if st.sel == Some(count + i) { ui.painter().rect_filled(cell.shrink(1.0), 6.0, t.selected); }
                                else if resp.hovered() { ui.painter().rect_filled(cell.shrink(1.0), 6.0, t.hover); }
                                let shown = toned(&e.ch, tone).unwrap_or_else(|| e.ch.clone());
                                let _ = self.icons.emoji(ui, &shown, Rect::from_center_size(cell.center(), Vec2::splat(GLYPH)));
                                if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); hovered = Some(ei); }
                                if resp.clicked() { pick = Some(shown); }
                            }
                            count += cells.len();
                        }
                    }
                    y += h;
                }
            });
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("emoji-offset"), out.state.offset.y));

            // Footer: the emoji under the pointer (else the selected one, else the first) larger, with its :shortcode:.
            p.hline(foot.x_range(), foot.top(), Stroke::new(1.0_f32, t.sep));
            let shown = hovered.or_else(|| st.sel.and_then(|s| flat.get(s).copied())).or_else(|| flat.first().copied());
            if let Some(ei) = shown {
                let e = &all[ei];
                let ch = toned(&e.ch, tone).unwrap_or_else(|| e.ch.clone());
                let _ = self.icons.emoji(ui, &ch, Rect::from_center_size(pos2(foot.left() + 16.0 + 14.0, foot.center().y), Vec2::splat(28.0)));
                let label = crate::ui::emoji_autocomplete::shortcode(&e.ch).map(|c| format!(":{c}:")).unwrap_or_default(); // e.name is the German CLDR name: not shown
                crate::ui::chrome::fit_text(&p, foot.left() + 56.0, foot.center().y, &label, F::Body.semibold(), t.text1, foot.width() - 72.0);
            }
        });

        // The skin-tone chooser: the hand in the six tones under the button.
        if st.tone_open {
            let col = Rect::from_min_size(pos2(tone_btn.left() - 4.0, tone_btn.bottom() + 4.0), Vec2::new(SEARCH_H + 8.0, 6.0 * SEARCH_H + 8.0));
            egui::Area::new(egui::Id::new("emoji-rail-tones")).fixed_pos(col.min).order(egui::Order::Tooltip).interactable(true).show(&ctx, |ui| {
                let _ = ui.allocate_exact_size(col.size(), Sense::click());
                let p = ui.painter().clone();
                p.rect_filled(col, 8.0, t.c(C::Popout));
                p.rect_stroke(col, 8.0, Stroke::new(1.0_f32, t.sep), egui::StrokeKind::Inside);
                for i in 0..TONES.len() {
                    let r = Rect::from_min_size(pos2(col.left() + 4.0, col.top() + 4.0 + i as f32 * SEARCH_H), Vec2::splat(SEARCH_H));
                    let resp = ui.interact(r, egui::Id::new(("emoji-rail-tone", i)), Sense::click());
                    if resp.hovered() || i == tone { p.rect_filled(r, 8.0, if i == tone { t.selected } else { t.hover }); }
                    let h = toned(HAND, i).unwrap_or_else(|| HAND.to_string());
                    let _ = self.icons.emoji(ui, &h, Rect::from_center_size(r.center(), Vec2::splat(24.0)));
                    if resp.clicked() { self.settings["emoji_tone"] = json!(i); if self.shot.is_none() { system::save_settings(&self.cfg, &self.settings); } st.tone_open = false; }
                }
            });
        }

        if let Some(k) = toggle { st.collapsed ^= 1 << k; }
        if let Some(e) = pick { self.emoji_record(&e); on_pick(&e); }
        ctx.data_mut(|d| d.insert_temp(ui_id, st));
    }
}
