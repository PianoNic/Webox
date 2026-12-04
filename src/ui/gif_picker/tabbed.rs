//! The standard GIF picker in the layout's tabbed popout (conversation variant `pickers: tabs`, WebCord) while the GIF Extras
//! plugin is off: the tabs GIFs and Emojis; the GIFs tab is this picker's own content (search, trending and search results,
//! paging, keyboard) in two columns, the Emojis tab the emoji picker (`emoji_picker_embedded`). No start page, stickers or
//! favourites: those belong to the plugin. Colours are the theme's roles and `popout.*`.
use super::*;
use crate::ui::theme::values::C;

impl App {
    /// Draws the popout above `anchor` (the state is taken out of the thread-local and put back here).
    pub(super) fn gif_tabbed(&mut self, ui: &mut egui::Ui, t: &Th, anchor: Rect, space: &str, mut st: State, now: f64) {
        let ctx = ui.ctx().clone();
        let rect = tabs_rect(ctx.screen_rect(), anchor);
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let tabs = [(crate::trq!("GIFs").into_owned(), !st.emoji_tab), (crate::trq!("Emojis").into_owned(), st.emoji_tab)];
        let search = Rect::from_min_size(rect.min + Vec2::new(12.0, TABS_HEAD), Vec2::new(rect.width() - 24.0, TABS_SEARCH_H));
        let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 34.0), rect.max);
        let grid = Rect::from_min_max(pos2(rect.left() + 12.0, search.bottom() + 10.0), pos2(rect.right() - 2.0, foot.top()));
        let (cols, gap) = (2usize, 8.0);
        let colw = ((grid.width() - 12.0 - 8.0 - gap) / 2.0).floor();
        let (tiles, total_h) = masonry_gap(&st.gifs, colw, cols, gap);
        let n = st.gifs.len();
        let mut pick: Option<usize> = None;
        if !st.emoji_tab && n > 0 {
            for key in [Key::ArrowDown, Key::ArrowUp] {
                if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key)) { st.sel = grid_step(&tiles, st.sel, key); st.scroll_to_sel = true; }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) { pick = Some(st.sel.unwrap_or(0).min(n - 1)); }
        }
        let (mut new_tab, mut open_terms, mut load_more, mut clear_query) = (None, false, false, false);
        let tx = st.tx.clone();
        let emoji_tab = st.emoji_tab;

        egui::Area::new(egui::Id::new("gif-tabbed")).fixed_pos(rect.min).order(egui::Order::Foreground).interactable(true).show(&ctx, |ui| {
            ui.set_clip_rect(rect.expand(24.0));
            let _ = ui.allocate_exact_size(rect.size(), Sense::click()); // clicks on the popout stay in it
            new_tab = crate::ui::emoji_picker::popout_frame(ui, t, rect, &tabs);
            if emoji_tab { return }
            let p = ui.painter().clone();
            // Search field: filled, the accent border while focused.
            let search_id = egui::Id::new("gif-search");
            let focused = ui.memory(|m| m.has_focus(search_id));
            p.rect_filled(search, 8.0, t.c(C::PopoutCard));
            if focused { p.rect_stroke(search, 8.0, Stroke::new(1.0_f32, t.accent), egui::StrokeKind::Inside); }
            self.icons.paint(ui, "search-regular", Rect::from_center_size(search.left_center() + Vec2::new(18.0, 0.0), Vec2::splat(16.0)), t.text2);
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(search.min + Vec2::new(36.0, 0.0), search.max - Vec2::new(32.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            let r = c.add(egui::TextEdit::singleline(&mut st.query).id(search_id).hint_text(RichText::new(crate::ui::widgets::tr("Search GIFs")).color(t.text2).size(14.0)).text_color(t.text1)
                .frame(false).margin(Vec2::ZERO).font(F::Body.font()).desired_width(search.width() - 72.0));
            if st.focus { r.request_focus(); st.focus = false; }
            if r.changed() { let q = st.query.clone(); st.debounce.set(&q, now); }
            if !st.query.is_empty() {
                let xr = Rect::from_center_size(pos2(search.right() - 16.0, search.center().y), Vec2::splat(18.0));
                let xresp = ui.interact(xr, egui::Id::new("gif-clear"), Sense::click());
                self.icons.paint(ui, "cancel-regular", Rect::from_center_size(xr.center(), Vec2::splat(11.0)), if xresp.hovered() { t.text1 } else { t.text2 });
                if xresp.on_hover_text(crate::ui::widgets::tr("Clear entry")).clicked() { clear_query = true; }
            }

            // Results in two columns, or the loading / error / empty page.
            let centre = grid.center();
            if n == 0 && st.loading {
                ui.put(Rect::from_center_size(centre, Vec2::splat(28.0)), egui::Spinner::new().size(28.0).color(t.text2));
            } else if n == 0 {
                let (head, body) = if st.error.is_some() { (crate::ui::widgets::tr("Unable to search GIFs"), crate::ui::widgets::tr("GIFs aren't working right now. Please try again later.")) }
                    else { (crate::ui::widgets::tr("No results"), crate::ui::widgets::tr("We couldn't find a GIF for that. Try again with more general keywords.")) };
                let g1 = p.layout_no_wrap(head.to_string(), F::Subtitle.semibold(), t.text1);
                p.galley(pos2(centre.x - g1.size().x / 2.0, centre.y - 24.0), g1, t.text1);
                let g2 = p.layout(body.to_string(), F::Secondary.font(), t.text2, grid.width() - 60.0);
                p.galley(pos2(centre.x - g2.size().x / 2.0, centre.y + 2.0), g2, t.text2);
            } else {
                let mut gui = ui.new_child(egui::UiBuilder::new().max_rect(grid));
                gui.set_clip_rect(grid);
                gui.spacing_mut().scroll = crate::ui::autoscroll::themed_scroll(egui::style::ScrollStyle { bar_width: 8.0, bar_inner_margin: 1.0, bar_outer_margin: 0.0, ..egui::style::ScrollStyle::solid() });
                let mut sa = crate::ui::widgets::vscroll().id_salt(("gif-tabbed-scroll", st.query.is_empty())).auto_shrink([false; 2]);
                if st.sel.is_none() && st.scroll_to_sel { sa = sa.vertical_scroll_offset(0.0); st.scroll_to_sel = false; }
                let out = sa.show_viewport(&mut gui, |ui, vp| {
                    let extra = if st.loading { 44.0 } else { 0.0 };
                    let (area, _) = ui.allocate_exact_size(Vec2::new(colw * 2.0 + gap, (total_h - gap).max(0.0) + extra), Sense::hover());
                    for (i, rel) in tiles.iter().enumerate() {
                        let r = rel.translate(area.min.to_vec2());
                        if st.sel == Some(i) && st.scroll_to_sel { ui.scroll_to_rect(r.expand2(Vec2::new(0.0, 6.0)), None); st.scroll_to_sel = false; }
                        if rel.bottom() < vp.top() - 120.0 || rel.top() > vp.bottom() + 120.0 { continue }
                        let g = st.gifs[i].clone();
                        st.thumbs.want(tx.as_ref(), &g.id, &g.thumb_url);
                        if rel.bottom() < vp.top() || rel.top() > vp.bottom() { continue }
                        let resp = ui.interact(r, egui::Id::new(("gif-tile", &g.id)), Sense::click());
                        ui.painter().rect_filled(r, 8.0, t.c(C::PopoutCard));
                        if let Some((tid, _)) = st.thumbs.tex(&ctx, &g.id, now) { egui::Image::from_texture((tid, r.size())).corner_radius(8.0).paint_at(ui, r); }
                        if resp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); }
                        if resp.hovered() || st.sel == Some(i) { ui.painter().rect_stroke(r, 8.0, Stroke::new(2.0_f32, t.accent), egui::StrokeKind::Inside); }
                        if resp.on_hover_text(&g.title).clicked() { pick = Some(i); }
                    }
                    if st.loading { ui.put(Rect::from_center_size(pos2(area.center().x, area.bottom() - 22.0), Vec2::splat(24.0)), egui::Spinner::new().size(24.0).color(t.text2)); }
                });
                if !st.loading && st.next_offset < st.total && st.kind.is_some() && out.state.offset.y + out.inner_rect.height() > out.content_size.y - 160.0 { load_more = true; }
            }

            // Footer: the Giphy mark and the terms link.
            p.hline(foot.x_range(), foot.top(), Stroke::new(1.0_f32, t.sep));
            let dark = !t.light;
            if let Some((id, sz)) = giphy_art(if dark { "giphy_logo_white@2x.png" } else { "giphy_logo@2x.png" }).and_then(|b| self.icons.png(ui, if dark { "giphy-logo-w" } else { "giphy-logo" }, b)) {
                p.image(id, Rect::from_center_size(pos2(foot.left() + 12.0 + sz[0] as f32 / 4.0, foot.center().y), Vec2::new(sz[0] as f32, sz[1] as f32) / 2.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            } else {
                p.text(pos2(foot.left() + 12.0, foot.center().y), egui::Align2::LEFT_CENTER, "POWERED BY GIPHY", FontId::proportional(10.0), t.text2);
            }
            let lg = p.layout_no_wrap(crate::ui::widgets::tr("View terms").to_string(), FontId::proportional(12.0), t.link);
            let lr = Rect::from_min_size(pos2(foot.right() - 12.0 - lg.size().x, foot.center().y - lg.size().y / 2.0), lg.size());
            let lresp = ui.interact(lr.expand(3.0), egui::Id::new("gif-terms"), Sense::click());
            if lresp.hovered() { ctx.set_cursor_icon(egui::CursorIcon::PointingHand); p.hline(lr.x_range(), lr.bottom(), Stroke::new(1.0_f32, t.link)); }
            p.galley(lr.min, lg, t.link);
            if lresp.on_hover_text(crate::ui::widgets::tr("View Giphy terms")).clicked() { open_terms = true; }
        });

        // The Emojis tab: the emoji picker inside the popout; a pick goes to the composer.
        if emoji_tab {
            let mut got: Option<String> = None;
            self.emoji_picker_embedded(ui, Rect::from_min_max(pos2(rect.left(), rect.top() + TABS_HEAD - 6.0), rect.max), &mut |e| got = Some(e.to_string()));
            if let Some(e) = got { st.pending_emoji = Some(e); close = true; ctx.request_repaint(); }
        }
        if let Some(i) = new_tab {
            let e = i == 1;
            if e != st.emoji_tab { st.emoji_tab = e; st.focus = !e; if e { self.emoji_picker_reset(&ctx); } }
        }
        if open_terms { system::open(giphy::TERMS_URL); }
        if clear_query { st.debounce.reset(); self.gif_show(&mut st, ""); st.focus = true; }
        if load_more { if let Some(kind) = st.kind.clone() { let o = st.next_offset; fetch(&mut st, kind, o); st.loading = true; } }
        // A click elsewhere (not on the opening button, nor on the skin-tone chooser hanging out of the Emojis tab) closes it.
        if let Some(pos) = ctx.input(|i| if i.pointer.any_pressed() { i.pointer.interact_pos() } else { None }) {
            let tones = Rect::from_min_size(pos2(rect.right() - 60.0, rect.top()), Vec2::new(60.0, 300.0));
            if !rect.contains(pos) && !anchor.contains(pos) && !(emoji_tab && tones.contains(pos)) { close = true; }
        }
        if let Some(i) = pick { if let Some(g) = st.gifs.get(i).cloned() { st.staged.insert(space.to_string(), g); } close = true; }
        if close { st.open = false; st.debounce.reset(); }
        let picked_gif = close && pick.is_some();
        put(st);
        if picked_gif { ctx.memory_mut(|m| m.request_focus(egui::Id::new("composer-edit"))); }
    }
}
