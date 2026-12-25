use super::*;

impl Island {
    /// Full settings window: a sidebar of categories on the left and the selected category's
    /// rows in a scrolling pane on the right. Drawn in the animating content rect like every
    /// other state, so the 400 ms morph and content cross-fade stay untouched.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_settings(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let accent = th.c[5];
        const SIDEBAR_W: f32 = 200.0;

        // Sidebar. Classic keeps the flat full-height column with a hairline divider. Both Notch
        // presets inset a floating rounded rail inside the black panel instead: the rail sits
        // 15 px from the panel edge (10 px inside the padded content rect) parallel to the
        // bottom corner curve, so the sidebar reads as part of the notch design instead of a
        // square strip clipped by the silhouette.
        let notch = cx.cfg.appearance.is_notch();
        let (sb_x, sb_y, sb_w, sb_h, sb_r) = if notch {
            (ix + 10.0, iy + 10.0, 186.0, ih - 20.0, 22.0)
        } else {
            (ix, iy, SIDEBAR_W, ih, 0.0)
        };
        if notch {
            fill_rrect(
                pm,
                sb_x,
                sb_y,
                sb_w,
                sb_h,
                sb_r,
                rgba([255, 255, 255], 0.045 * a),
            );
            stroke_rrect(
                pm,
                sb_x + 0.5,
                sb_y + 0.5,
                sb_w - 1.0,
                sb_h - 1.0,
                sb_r,
                1.0,
                rgba([255, 255, 255], 0.07 * a),
            );
        } else {
            fill_rect(pm, sb_x, sb_y, sb_w, sb_h, rgba([255, 255, 255], 0.035 * a));
            line(
                pm,
                ix + SIDEBAR_W,
                iy + 12.0,
                ix + SIDEBAR_W,
                iy + ih - 12.0,
                1.0,
                rgba([255, 255, 255], 0.06 * a),
            );
        }

        // sidebar header: back button + window title
        let (hdr_cx, hdr_cy, title_x) = if notch {
            (sb_x + 28.0, sb_y + 30.0, sb_x + 52.0)
        } else {
            (ix + 32.0, iy + 32.0, ix + 58.0)
        };
        fill_circle(pm, hdr_cx, hdr_cy, 16.0, rgba([255, 255, 255], 0.1 * a));
        chevron(pm, hdr_cx, hdr_cy, 5.0, true, rgba(th.c[15], a));
        Self::bold(pm, cx, 17.0, title_x, hdr_cy, th.c[15], a, "Settings");
        hits.push(Hit {
            x: hdr_cx - 20.0,
            y: hdr_cy - 20.0,
            w: 40.0,
            h: 40.0,
            act: Act::DashBack,
        });

        // category list, grouped into ISLAND and SYSTEM headings
        let cats = &crate::config::CATEGORIES;
        let sel = cx.dash.set_cat.min(cats.len().saturating_sub(1));
        let mut cy = if notch { sb_y + 54.0 } else { iy + 60.0 };
        let group_x = if notch { sb_x + 14.0 } else { ix + 18.0 };
        let row_x = if notch { sb_x + 8.0 } else { ix + 12.0 };
        let row_w = if notch { sb_w - 16.0 } else { SIDEBAR_W - 24.0 };
        let icon_dx = if notch { 20.0 } else { 22.0 };
        let text_dx = if notch { 40.0 } else { 42.0 };
        let mut group = "";
        for (i, cat) in cats.iter().enumerate() {
            if cat.group != group {
                if !group.is_empty() {
                    cy += 6.0;
                }
                Self::bold(
                    pm,
                    cx,
                    10.0,
                    group_x,
                    cy + 9.5,
                    th.c[8],
                    a * 0.75,
                    cat.group,
                );
                cy += 18.0;
                group = cat.group;
            }
            let x = row_x;
            let w = row_w;
            let row_h = 29.0;
            let on = i == sel;
            let hov = cx.hover == Some(Act::SetCat(i as u8));
            if on {
                fill_rrect(pm, x, cy, w, row_h, 9.0, rgba([255, 255, 255], 0.10 * a));
            } else if hov {
                fill_rrect(pm, x, cy, w, row_h, 9.0, rgba([255, 255, 255], 0.05 * a));
            }
            let col = if on { th.c[15] } else { th.c[8] };
            cat_icon(
                pm,
                cat.icon,
                x + icon_dx,
                cy + row_h / 2.0,
                16.0,
                rgba(if on { accent } else { col }, a),
            );
            Self::bold(
                pm,
                cx,
                13.0,
                x + text_dx,
                cy + row_h / 2.0,
                col,
                a,
                cat.name,
            );
            hits.push(Hit {
                x,
                y: cy,
                w,
                h: row_h,
                act: Act::SetCat(i as u8),
            });
            cy += 30.0;
        }

        // sidebar footer: config file location
        let path = "~/.config/island-shell/config.json";
        let (footer_x, footer_y, footer_w) = if notch {
            (sb_x + 18.0, sb_y + sb_h - 18.0, sb_w - 32.0)
        } else {
            (ix + 16.0, iy + ih - 22.0, SIDEBAR_W - 32.0)
        };
        let shown = elide_start(&cx.fonts.regular, 10.0, path, footer_w);
        draw_text(
            pm,
            &cx.fonts.regular,
            10.0,
            footer_x,
            footer_y,
            th.c[8],
            a * 0.8,
            &shown,
        );

        // content pane geometry
        let px0 = ix + SIDEBAR_W + 28.0;
        let pw = (iw - SIDEBAR_W - 56.0).max(40.0);
        let pane_x = ix + SIDEBAR_W + 1.0;
        let pane_w = iw - SIDEBAR_W - 1.0;
        let t = self.pulse.value().clamp(0.0, 1.0);
        let cur = SettingsView {
            cat: sel,
            page: cx.dash.set_page,
        };
        let prev = self.settings_prev;
        let animating = prev.is_some() && t < 1.0;
        let dir = self.settings_dir;
        // The outgoing page clears out very quickly, then the incoming page glides in: a full
        // crossfade ghosted two different row layouts over each other at the same positions.
        let out_p = if animating { (t * 4.0).min(1.0) } else { 1.0 };
        let in_p = if animating {
            ((t - 0.12) / 0.88).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let old_a = a * (1.0 - out_p);
        let old_dx = -dir * 10.0 * out_p;
        let in_a = a * in_p;
        let in_dx = dir * 14.0 * (1.0 - in_p);

        // Global search: replaces the normal category pane with grouped matching rows.
        let query = cx.dash.set_search.trim();
        if !query.is_empty() {
            self.draw_settings_search_pane(pm, cx, ix, iy, iw, ih, a, query, hits);
            let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
            fill_rect(pm, pane_x, iy, pane_w, 88.0, rgba(cover, a));
            let n = crate::config::search_rows(query).len();
            Self::bold(pm, cx, 20.0, px0, iy + 34.0, th.c[15], a, "Search");
            let desc = format!(
                "{} {} for \"{}\"",
                n,
                if n == 1 { "match" } else { "matches" },
                query
            );
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                px0,
                iy + 58.0,
                th.c[8],
                a,
                &desc,
            );
            line(
                pm,
                px0,
                iy + 76.0,
                px0 + pw,
                iy + 76.0,
                1.0,
                rgba([255, 255, 255], 0.06 * a),
            );
            self.draw_settings_search_box(pm, cx, px0, iy, pw, a, hits);
            return;
        }

        // outgoing pane first (leaves quickly), then the incoming active pane
        if animating && old_a > 0.001 {
            if let Some(old) = prev {
                let old_scroll = self.settings_prev_scroll;
                let mut discard = Vec::new();
                self.draw_settings_pane(
                    pm,
                    cx,
                    ix,
                    iy,
                    iw,
                    ih,
                    old_a,
                    old,
                    old_scroll,
                    old_dx,
                    false,
                    &mut discard,
                );
            }
        }
        self.draw_settings_pane(pm, cx, ix, iy, iw, ih, in_a, cur, 0.0, in_dx, true, hits);

        // solid header background hides scrolled rows; headers fade/slide over it
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, pane_x, iy, pane_w, 88.0, rgba(cover, a));
        if animating && old_a > 0.001 {
            if let Some(old) = prev {
                self.draw_settings_header(pm, cx, px0, iy, pw, old_a, old, old_dx);
            }
        }
        self.draw_settings_header(pm, cx, px0, iy, pw, in_a, cur, in_dx);
        if cur.page.is_some() {
            hits.push(Hit {
                x: px0 - 2.0,
                y: iy + 15.0,
                w: 36.0,
                h: 36.0,
                act: Act::SettingsPageBack,
            });
        }
        self.draw_settings_search_box(pm, cx, px0, iy, pw, a, hits);
    }

    /// Draw the rows (or audio device list) of one Settings view. `interactive` updates the
    /// shared scroll state and pushes hits; the outgoing pane during a transition passes false.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_settings_pane(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
        view: SettingsView,
        scroll_in: f32,
        dx: f32,
        interactive: bool,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let accent = th.c[5];
        const SIDEBAR_W: f32 = 200.0;
        let cat_idx = view
            .cat
            .min(crate::config::CATEGORIES.len().saturating_sub(1));
        let px = ix + SIDEBAR_W + 28.0 + dx;
        let pw = (iw - SIDEBAR_W - 56.0).max(40.0);
        let top = iy + 88.0;
        let view_h = (ih - 88.0 - 20.0).max(0.0);

        // in-Settings picker subpages (audio output/input devices, cursor theme)
        if let Some(page) = view.page {
            use crate::dash::SetPage;
            if let SetPage::DefaultApp(app_kind) = page {
                let browsers = &cx.dash.app_choices;
                let n = browsers.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No applications found",
                    );
                } else {
                    let content = n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, (name, id)) in browsers.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = *id == cx.dash.default_apps[app_kind.min(3) as usize];
                            let hov = cx.hover == Some(Act::SetBrowser(i as u16));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let label = elide(&cx.fonts.regular, 13.0, name, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            let sub = elide(&cx.fonts.regular, 11.0, id, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 28.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetBrowser(i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }
            let theme_page = match page {
                SetPage::CursorTheme => Some((
                    0u8,
                    &cx.dash.cursor_themes,
                    &cx.dash.cursor_theme,
                    "No cursor themes found",
                )),
                SetPage::IconTheme => Some((
                    1u8,
                    &cx.dash.icon_themes,
                    &cx.dash.icon_theme,
                    "No icon themes found",
                )),
                SetPage::GtkTheme => Some((
                    2u8,
                    &cx.dash.gtk_themes,
                    &cx.dash.gtk_theme,
                    "No GTK themes found",
                )),
                _ => None,
            };
            if let Some((kind, themes, current, empty_msg)) = theme_page {
                let n = themes.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        empty_msg,
                    );
                } else {
                    let content = n as f32 * 48.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, theme) in themes.iter().enumerate() {
                        let h = 48.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = *theme == *current;
                            let hov = cx.hover == Some(Act::SetThemeChoice(kind, i as u16));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let label = elide(&cx.fonts.regular, 13.0, theme, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 28.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 24.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetThemeChoice(kind, i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }
            if matches!(page, SetPage::AudioOut | SetPage::AudioIn) {
                let (kind, devices, current) = match page {
                    SetPage::AudioOut => (0u8, &cx.dash.audio.sinks, &cx.dash.audio.default_sink),
                    SetPage::AudioIn => {
                        (1u8, &cx.dash.audio.sources, &cx.dash.audio.default_source)
                    }
                    SetPage::CursorTheme
                    | SetPage::IconTheme
                    | SetPage::GtkTheme
                    | SetPage::DefaultApp(_)
                    | SetPage::AudioProfile
                    | SetPage::AppVolume
                    | SetPage::Bluetooth
                    | SetPage::Keybinds => unreachable!(),
                };
                let n = devices.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No audio devices found",
                    );
                } else {
                    let content = n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, dev) in devices.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = !current.is_empty() && dev.name == *current;
                            let hov = cx.hover == Some(Act::SetAudioDevice(kind, i as u16));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = if dev.desc.is_empty() {
                                dev.name.as_str()
                            } else {
                                dev.desc.as_str()
                            };
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let shown = elide(&cx.fonts.regular, 13.0, label, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &shown,
                            );
                            let sub = elide(&cx.fonts.regular, 11.0, &dev.name, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 28.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetAudioDevice(kind, i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::AudioProfile {
                let mut items: Vec<(
                    u8,
                    u16,
                    &crate::audio::AudioCard,
                    &crate::audio::AudioProfile,
                )> = Vec::new();
                for (ci, card) in cx.dash.audio.cards.iter().enumerate() {
                    for (pi, p) in card.profiles.iter().enumerate() {
                        if p.available || p.name == card.active {
                            items.push((ci as u8, pi as u16, card, p));
                        }
                    }
                }
                let n = items.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No audio profiles found",
                    );
                } else {
                    let content = n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, (ci, pi, card, prof)) in items.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let sel = prof.name == card.active;
                            let hov = cx.hover == Some(Act::SetCardProfile(*ci, *pi));
                            let bg = if sel {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = if prof.desc.is_empty() {
                                prof.name.as_str()
                            } else {
                                prof.desc.as_str()
                            };
                            let room = if sel { pw - 32.0 - 36.0 } else { pw - 32.0 };
                            let shown = elide(&cx.fonts.regular, 13.0, label, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &shown,
                            );
                            let card_label = if card.desc.is_empty() {
                                card.name.as_str()
                            } else {
                                card.desc.as_str()
                            };
                            let sub = format!("{card_label} · {}", prof.name);
                            let sub = elide(&cx.fonts.regular, 11.0, &sub, room.max(20.0));
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            if sel {
                                let kx = px + pw - 24.0;
                                let ky = y + 28.0;
                                fill_circle(pm, kx, ky, 9.0, rgba(accent, a));
                                line(pm, kx - 3.5, ky, kx - 1.0, ky + 2.5, 1.8, rgba(th.c[0], a));
                                line(
                                    pm,
                                    kx - 1.0,
                                    ky + 2.5,
                                    kx + 4.0,
                                    ky - 3.0,
                                    1.8,
                                    rgba(th.c[0], a),
                                );
                            }
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::SetCardProfile(*ci, *pi),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::AppVolume {
                let apps = &cx.dash.audio.apps;
                let n = apps.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No apps are playing audio",
                    );
                } else {
                    let content = n as f32 * 64.0 + (n.saturating_sub(1) as f32) * 8.0;
                    let max_scroll = (content - view_h).max(0.0);
                    let shown = if interactive {
                        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                        self.dash_scroll_a.set(self.dash_scroll);
                        self.settings_scroll_shown =
                            self.dash_scroll_a.value().clamp(0.0, max_scroll);
                        self.settings_scroll_shown
                    } else {
                        scroll_in.clamp(0.0, max_scroll)
                    };
                    let mut y = top - shown;
                    for (i, app) in apps.iter().enumerate() {
                        let h = 64.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let hov = cx.hover == Some(Act::AppVolume(app.id));
                            let bg = if hov {
                                rgba([255, 255, 255], 0.08 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = elide(&cx.fonts.regular, 13.0, &app.name, pw - 32.0 - 70.0);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            let val = if app.muted {
                                "Muted".to_string()
                            } else {
                                format!("{}%", (app.volume * 100.0).round() as i32)
                            };
                            let vw = text_width(&cx.fonts.bold, 12.0, &val);
                            Self::bold(
                                pm,
                                cx,
                                12.0,
                                px + pw - 16.0 - vw,
                                y + 21.0,
                                th.c[15],
                                a,
                                &val,
                            );
                            let tx = px + 16.0;
                            let tw = (pw - 32.0).max(10.0);
                            let ty = y + 38.0;
                            fill_rrect(pm, tx, ty, tw, 8.0, 4.0, rgba([255, 255, 255], 0.12 * a));
                            let level = app.volume.clamp(0.0, 1.0);
                            if level > 0.0 {
                                fill_rrect(
                                    pm,
                                    tx,
                                    ty,
                                    (tw * level).max(8.0),
                                    8.0,
                                    4.0,
                                    rgba(if app.muted { th.c[8] } else { th.c[2] }, a),
                                );
                            }
                            let kx = (tx + tw * level).clamp(tx + 4.0, tx + tw - 4.0);
                            fill_circle(pm, kx, ty + 4.0, 6.0, rgba([255, 255, 255], a));
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::AppVolume(app.id),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::Bluetooth {
                let scanning = cx.dash.bt_scanning;
                let devices = &cx.dash.bt_devices;
                let n = devices.len();
                let device_content = if n > 0 {
                    n as f32 * 56.0 + (n.saturating_sub(1) as f32) * 8.0
                } else {
                    24.0
                };
                let content = 44.0 + 8.0 + device_content;
                let max_scroll = (content - view_h).max(0.0);
                let shown = if interactive {
                    self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                    self.dash_scroll_a.set(self.dash_scroll);
                    self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
                    self.settings_scroll_shown
                } else {
                    scroll_in.clamp(0.0, max_scroll)
                };
                let mut y = top - shown;
                let scan_hov = cx.hover == Some(Act::BtScanNow);
                if y + 44.0 > top - 4.0 && y < top + view_h {
                    let hy = y.max(top);
                    let hb = (y + 44.0).min(top + view_h);
                    fill_rrect(
                        pm,
                        px,
                        y,
                        pw,
                        44.0,
                        12.0,
                        rgba([255, 255, 255], if scan_hov { 0.09 } else { 0.06 } * a),
                    );
                    if interactive && cx.dash.set_focus == Some(0) {
                        stroke_rrect(
                            pm,
                            px + 0.5,
                            y + 0.5,
                            pw - 1.0,
                            43.0,
                            12.0,
                            1.5,
                            rgba(accent, a * 0.9),
                        );
                    }
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + 16.0,
                        y + 22.0,
                        th.c[15],
                        a,
                        if scanning {
                            "Scanning…"
                        } else {
                            "Scan for devices"
                        },
                    );
                    if hb > hy {
                        hits.push(Hit {
                            x: px,
                            y: hy,
                            w: pw,
                            h: hb - hy,
                            act: Act::BtScanNow,
                        });
                    }
                }
                y += 44.0 + 8.0;
                if n == 0 {
                    if y + 24.0 > top - 4.0 && y < top + view_h {
                        text_centered(
                            pm,
                            &cx.fonts.regular,
                            12.0,
                            px + pw / 2.0,
                            y + 12.0,
                            th.c[8],
                            a,
                            if scanning {
                                "Searching for Bluetooth devices…"
                            } else {
                                "No Bluetooth devices found"
                            },
                        );
                    }
                } else {
                    for (i, dev) in devices.iter().enumerate() {
                        let h = 56.0;
                        if y + h > top - 4.0 && y < top + view_h {
                            let hy = y.max(top);
                            let hb = (y + h).min(top + view_h);
                            let hov = cx.hover == Some(Act::BtDevice(i as u16));
                            let bg = if dev.connected {
                                rgba(accent, 0.17 * a)
                            } else if hov {
                                rgba([255, 255, 255], 0.09 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, px, y, pw, h, 12.0, bg);
                            if interactive && cx.dash.set_focus == Some(1 + i) {
                                stroke_rrect(
                                    pm,
                                    px + 0.5,
                                    y + 0.5,
                                    pw - 1.0,
                                    h - 1.0,
                                    12.0,
                                    1.5,
                                    rgba(accent, a * 0.9),
                                );
                            }
                            let label = elide(&cx.fonts.regular, 13.0, &dev.name, pw - 32.0 - 80.0);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                13.0,
                                px + 16.0,
                                y + 21.0,
                                th.c[15],
                                a,
                                &label,
                            );
                            let mut sub = if dev.connected {
                                "Connected".to_string()
                            } else if dev.paired {
                                "Paired".to_string()
                            } else {
                                "Available".to_string()
                            };
                            if let Some(b) = dev.battery {
                                sub.push_str(&format!(" · {b}%"));
                            }
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 39.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                            let val = if dev.connected {
                                "Disconnect"
                            } else if dev.paired {
                                "Connect"
                            } else {
                                "Pair"
                            };
                            let vw = text_width(&cx.fonts.regular, 11.0, val);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + pw - 16.0 - vw,
                                y + 21.0,
                                if dev.connected { th.c[2] } else { th.c[8] },
                                a,
                                val,
                            );
                            if hb > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: hb - hy,
                                    act: Act::BtDevice(i as u16),
                                });
                            }
                        }
                        y += h + 8.0;
                    }
                }
                return;
            }

            if page == SetPage::Keybinds {
                let binds = &cx.dash.keybinds;
                let n = binds.len();
                if n == 0 {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        13.0,
                        px + pw / 2.0,
                        top + view_h / 2.0,
                        th.c[8],
                        a,
                        "No keybinds found in keybinds.lua",
                    );
                    return;
                }
                let add_h = match cx.dash.keybind_add {
                    Some(crate::dash::KeybindAdd::Cmd { .. }) => 58.0,
                    _ => 44.0,
                };
                let content = add_h + 8.0 + n as f32 * 58.0 + (n.saturating_sub(1) as f32) * 8.0;
                let max_scroll = (content - view_h).max(0.0);
                let shown = if interactive {
                    self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
                    self.dash_scroll_a.set(self.dash_scroll);
                    self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
                    self.settings_scroll_shown
                } else {
                    scroll_in.clamp(0.0, max_scroll)
                };
                let mut y = top - shown;
                if y + add_h > top - 4.0 && y < top + view_h {
                    let hy = y.max(top);
                    let hb = (y + add_h).min(top + view_h);
                    let hov = cx.hover == Some(Act::BindAdd);
                    let active = cx.dash.keybind_add.is_some();
                    let bg = if active {
                        rgba(accent, 0.16 * a)
                    } else if hov {
                        rgba([255, 255, 255], 0.09 * a)
                    } else {
                        rgba([255, 255, 255], 0.06 * a)
                    };
                    fill_rrect(pm, px, y, pw, add_h, 12.0, bg);
                    if interactive && cx.dash.set_focus == Some(0) {
                        stroke_rrect(
                            pm,
                            px + 0.5,
                            y + 0.5,
                            pw - 1.0,
                            add_h - 1.0,
                            12.0,
                            1.5,
                            rgba(accent, a * 0.9),
                        );
                    }
                    match &cx.dash.keybind_add {
                        None => {
                            Self::bold(
                                pm,
                                cx,
                                13.0,
                                px + 16.0,
                                y + 26.0,
                                accent,
                                a,
                                "+ Add keybind",
                            );
                        }
                        Some(crate::dash::KeybindAdd::Key) => {
                            Self::bold(
                                pm,
                                cx,
                                13.0,
                                px + 16.0,
                                y + 26.0,
                                accent,
                                a,
                                "Press shortcut… (Esc to cancel)",
                            );
                        }
                        Some(crate::dash::KeybindAdd::Cmd { key, buf, edit }) => {
                            let k = elide(&cx.fonts.bold, 12.0, key, pw - 32.0);
                            Self::bold(pm, cx, 12.0, px + 16.0, y + 20.0, th.c[15], a, &k);
                            if buf.is_empty() {
                                draw_text(
                                    pm,
                                    &cx.fonts.regular,
                                    11.5,
                                    px + 16.0,
                                    y + 44.0,
                                    th.c[8],
                                    a * 0.9,
                                    "Command to run… (Enter saves, Esc cancels)",
                                );
                                line(
                                    pm,
                                    px + 15.5,
                                    y + 33.0,
                                    px + 15.5,
                                    y + 47.0,
                                    1.2,
                                    rgba(th.c[15], a * 0.8),
                                );
                            } else {
                                let chars: Vec<char> = buf.chars().collect();
                                let cursor = edit.cursor.min(chars.len());
                                let max_w = pw - 32.0;
                                let (start, end) = crate::input::visible_range(
                                    &chars,
                                    cursor,
                                    &cx.fonts.regular,
                                    11.5,
                                    max_w,
                                );
                                if let Some((sa, sb)) = edit.selection(buf) {
                                    let va = sa.max(start);
                                    let vb = sb.min(end);
                                    if vb > va {
                                        let sx = px
                                            + 16.0
                                            + crate::input::width_range(
                                                &chars,
                                                start,
                                                va,
                                                &cx.fonts.regular,
                                                11.5,
                                            );
                                        let sw = crate::input::width_range(
                                            &chars,
                                            va,
                                            vb,
                                            &cx.fonts.regular,
                                            11.5,
                                        );
                                        fill_rect(
                                            pm,
                                            sx,
                                            y + 32.0,
                                            sw,
                                            15.0,
                                            rgba(th.c[4], 0.32 * a),
                                        );
                                    }
                                }
                                let shown: String = chars[start..end].iter().collect();
                                draw_text(
                                    pm,
                                    &cx.fonts.regular,
                                    11.5,
                                    px + 16.0,
                                    y + 44.0,
                                    th.c[15],
                                    a,
                                    &shown,
                                );
                                let cxp = px
                                    + 16.0
                                    + crate::input::width_range(
                                        &chars,
                                        start,
                                        cursor,
                                        &cx.fonts.regular,
                                        11.5,
                                    );
                                line(
                                    pm,
                                    cxp + 0.5,
                                    y + 33.0,
                                    cxp + 0.5,
                                    y + 47.0,
                                    1.2,
                                    rgba(th.c[15], a * 0.8),
                                );
                            }
                        }
                    }
                    if interactive && !active && hb > hy {
                        hits.push(Hit {
                            x: px,
                            y: hy,
                            w: pw,
                            h: hb - hy,
                            act: Act::BindAdd,
                        });
                    }
                }
                y += add_h + 8.0;
                let capturing = cx.dash.keybind_key;
                let cmd_editing = cx.dash.keybind_cmd.as_ref().map(|(i, _, _)| *i);
                for (i, b) in binds.iter().enumerate() {
                    let h = 58.0;
                    if y + h > top - 4.0 && y < top + view_h {
                        let hy = y.max(top);
                        let hb = (y + h).min(top + view_h);
                        let hov = cx.hover == Some(Act::BindKey(i as u16))
                            || cx.hover == Some(Act::BindCmd(i as u16));
                        let armed = capturing == Some(i);
                        let editing = cmd_editing == Some(i) && b.command.is_some();
                        let bg = if armed || editing {
                            rgba(accent, 0.16 * a)
                        } else if hov {
                            rgba([255, 255, 255], 0.09 * a)
                        } else {
                            rgba([255, 255, 255], 0.05 * a)
                        };
                        fill_rrect(pm, px, y, pw, h, 12.0, bg);
                        if interactive && cx.dash.set_focus == Some(1 + i) {
                            stroke_rrect(
                                pm,
                                px + 0.5,
                                y + 0.5,
                                pw - 1.0,
                                h - 1.0,
                                12.0,
                                1.5,
                                rgba(accent, a * 0.9),
                            );
                        }
                        if armed {
                            Self::bold(
                                pm,
                                cx,
                                12.0,
                                px + 16.0,
                                y + 20.0,
                                accent,
                                a,
                                "Press keys… (Esc to cancel)",
                            );
                        } else {
                            let key = elide(&cx.fonts.bold, 12.0, &b.key, pw - 32.0);
                            Self::bold(pm, cx, 12.0, px + 16.0, y + 20.0, th.c[15], a, &key);
                        }
                        if editing {
                            if let Some((_, buf, edit)) = &cx.dash.keybind_cmd {
                                let chars: Vec<char> = buf.chars().collect();
                                let cursor = edit.cursor.min(chars.len());
                                let max_w = pw - 32.0;
                                let (start, end) = crate::input::visible_range(
                                    &chars,
                                    cursor,
                                    &cx.fonts.regular,
                                    11.5,
                                    max_w,
                                );
                                if let Some((sa, sb)) = edit.selection(buf) {
                                    let va = sa.max(start);
                                    let vb = sb.min(end);
                                    if vb > va {
                                        let sx = px
                                            + 16.0
                                            + crate::input::width_range(
                                                &chars,
                                                start,
                                                va,
                                                &cx.fonts.regular,
                                                11.5,
                                            );
                                        let sw = crate::input::width_range(
                                            &chars,
                                            va,
                                            vb,
                                            &cx.fonts.regular,
                                            11.5,
                                        );
                                        fill_rect(
                                            pm,
                                            sx,
                                            y + 32.0,
                                            sw,
                                            15.0,
                                            rgba(th.c[4], 0.32 * a),
                                        );
                                    }
                                }
                                let shown: String = chars[start..end].iter().collect();
                                draw_text(
                                    pm,
                                    &cx.fonts.regular,
                                    11.5,
                                    px + 16.0,
                                    y + 44.0,
                                    th.c[15],
                                    a,
                                    &shown,
                                );
                                let cxp = px
                                    + 16.0
                                    + crate::input::width_range(
                                        &chars,
                                        start,
                                        cursor,
                                        &cx.fonts.regular,
                                        11.5,
                                    );
                                line(
                                    pm,
                                    cxp + 0.5,
                                    y + 33.0,
                                    cxp + 0.5,
                                    y + 47.0,
                                    1.2,
                                    rgba(th.c[15], a * 0.8),
                                );
                            }
                        } else {
                            let sub = elide(&cx.fonts.regular, 11.0, &b.action, pw - 32.0);
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                px + 16.0,
                                y + 42.0,
                                th.c[8],
                                a * 0.95,
                                &sub,
                            );
                        }
                        if interactive && hb > hy {
                            let mid = y + h / 2.0;
                            let top_end = mid.min(hb);
                            if top_end > hy {
                                hits.push(Hit {
                                    x: px,
                                    y: hy,
                                    w: pw,
                                    h: top_end - hy,
                                    act: Act::BindKey(i as u16),
                                });
                            }
                            if b.command.is_some() {
                                let bot_start = mid.max(hy);
                                if hb > bot_start {
                                    hits.push(Hit {
                                        x: px,
                                        y: bot_start,
                                        w: pw,
                                        h: hb - bot_start,
                                        act: Act::BindCmd(i as u16),
                                    });
                                }
                            }
                        }
                    }
                    y += h + 8.0;
                }
                return;
            }
        }

        // rows (drawn before the header cover so scrolled rows slide under it)
        let rows = crate::config::CATEGORIES[cat_idx].rows;
        let mut all_rows: Vec<&crate::config::Row> = rows.iter().collect();
        let reset_row = crate::config::Row {
            kind: crate::config::RowKind::Action,
            label: "Reset this category",
            id: crate::config::A_RESET_CATEGORY,
            hint: "Restore the default values for this page",
        };
        if crate::config::category_resettable(cat_idx) {
            all_rows.push(&reset_row);
        }
        let content: f32 = all_rows
            .iter()
            .map(|r| crate::config::row_height(r))
            .sum::<f32>()
            + 8.0 * (all_rows.len().saturating_sub(1)) as f32;
        let max_scroll = (content - view_h).max(0.0);
        let shown = if interactive {
            self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
            self.dash_scroll_a.set(self.dash_scroll);
            self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
            self.settings_scroll_shown
        } else {
            scroll_in.clamp(0.0, max_scroll)
        };
        let mut y = top - shown;

        let mut focus_i = 0usize;
        for row in all_rows {
            let h = crate::config::row_height(row);
            let focusable = !matches!(
                row.kind,
                crate::config::RowKind::Section | crate::config::RowKind::Info
            );
            let focused = interactive && focusable && cx.dash.set_focus == Some(focus_i);
            if focusable {
                focus_i += 1;
            }
            let visible = y + h > top - 4.0 && y < top + view_h;
            if visible {
                let hy = y.max(top);
                let hb = (y + h).min(top + view_h);
                self.draw_settings_row(pm, cx, px, pw, y, h, hy, hb, a, row, hits);
                if focused {
                    stroke_rrect(
                        pm,
                        px + 0.5,
                        y + 0.5,
                        pw - 1.0,
                        h - 1.0,
                        12.0,
                        1.5,
                        rgba(accent, a * 0.9),
                    );
                }
            }
            y += h + 8.0;
        }
    }

    /// Search input drawn at the right of the Settings content header.
    pub(super) fn draw_settings_search_box(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        px0: f32,
        iy: f32,
        pw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let w = 190.0;
        let h = 30.0;
        let x = px0 + pw - w;
        let y = iy + 17.0;
        let editing = cx.dash.set_search_edit;
        let hov = cx.hover == Some(Act::SettingsSearch);
        let bg = if editing {
            0.10
        } else if hov {
            0.08
        } else {
            0.06
        };
        fill_rrect(pm, x, y, w, h, 10.0, rgba([255, 255, 255], bg * a));
        let (bc, ba) = if editing {
            (th.c[4], a * 0.85)
        } else {
            ([255, 255, 255], a * 0.12)
        };
        stroke_rrect(
            pm,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            10.0,
            1.0,
            rgba(bc, ba),
        );
        let ic = rgba(th.c[8], a);
        arc_stroke(pm, x + 16.0, y + 14.0, 4.0, 0.0, 360.0, 1.5, ic);
        line(pm, x + 19.0, y + 17.0, x + 22.0, y + 20.0, 1.5, ic);
        let tx = x + 32.0;
        let max_w = w - 44.0;
        if cx.dash.set_search.is_empty() {
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                tx,
                y + 15.5,
                th.c[8],
                a * 0.8,
                "Search settings",
            );
            if editing {
                line(pm, tx, y + 8.0, tx, y + 22.0, 1.2, rgba(th.c[15], a * 0.8));
            }
        } else {
            let chars: Vec<char> = cx.dash.set_search.chars().collect();
            let len = chars.len();
            let cursor = cx.dash.set_search_cursor.min(len);
            let sel = cx
                .dash
                .set_search_anchor
                .map(|a| a.min(len))
                .filter(|a| *a != cursor)
                .map(|a| (a.min(cursor), a.max(cursor)));
            let width_range = |a: usize, b: usize| -> f32 {
                if a >= b {
                    0.0
                } else {
                    let sub: String = chars[a..b].iter().collect();
                    text_width(&cx.fonts.regular, 12.0, &sub)
                }
            };
            let mut start = 0usize;
            while start < cursor && width_range(start, cursor) > max_w - 2.0 {
                start += 1;
            }
            let mut end = cursor.max(start);
            while end < len && width_range(start, end + 1) <= max_w {
                end += 1;
            }
            if end <= start && start < len {
                end = start + 1;
            }
            if let Some((sa, sb)) = sel {
                let va = sa.max(start);
                let vb = sb.min(end);
                if vb > va {
                    let sx = tx + width_range(start, va);
                    let sw = width_range(va, vb);
                    fill_rect(pm, sx, y + 5.5, sw, 19.0, rgba(th.c[4], 0.32 * a));
                }
            }
            let shown: String = chars[start..end].iter().collect();
            draw_text(
                pm,
                &cx.fonts.regular,
                12.0,
                tx,
                y + 15.5,
                th.c[15],
                a,
                &shown,
            );
            if editing {
                let cx_pos = tx + width_range(start, cursor);
                line(
                    pm,
                    cx_pos,
                    y + 8.0,
                    cx_pos,
                    y + 22.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            }
        }
        hits.push(Hit {
            x,
            y,
            w,
            h,
            act: Act::SettingsSearch,
        });
    }

    /// Draw the grouped global-search result list.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_settings_search_pane(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        ih: f32,
        a: f32,
        query: &str,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let accent = th.c[5];
        const SIDEBAR_W: f32 = 200.0;
        let px = ix + SIDEBAR_W + 28.0;
        let pw = (iw - SIDEBAR_W - 56.0).max(40.0);
        let top = iy + 88.0;
        let view_h = (ih - 88.0 - 20.0).max(0.0);
        let matches = crate::config::search_rows(query);
        if matches.is_empty() {
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                px + pw / 2.0,
                top + view_h / 2.0,
                th.c[8],
                a,
                "No settings found",
            );
            self.settings_scroll_shown = 0.0;
            return;
        }
        let mut content = 0.0;
        let mut prev = false;
        let mut last_ci = usize::MAX;
        for (ci, row) in &matches {
            if *ci != last_ci {
                if prev {
                    content += 8.0;
                }
                content += 22.0;
                prev = true;
                last_ci = *ci;
            }
            if prev {
                content += 8.0;
            }
            content += crate::config::row_height(row);
            prev = true;
        }
        let max_scroll = (content - view_h).max(0.0);
        self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
        self.dash_scroll_a.set(self.dash_scroll);
        self.settings_scroll_shown = self.dash_scroll_a.value().clamp(0.0, max_scroll);
        let mut y = top - self.settings_scroll_shown;
        let mut prev = false;
        let mut last_ci = usize::MAX;
        let mut focus_i = 0usize;
        for (ci, row) in &matches {
            if *ci != last_ci {
                if prev {
                    y += 8.0;
                }
                let h = 22.0;
                if y + h > top - 4.0 && y < top + view_h {
                    let group = crate::config::CATEGORIES[*ci].name.to_uppercase();
                    Self::bold(pm, cx, 10.0, px + 2.0, y + 8.0, th.c[8], a, &group);
                }
                y += h;
                prev = true;
                last_ci = *ci;
            }
            if prev {
                y += 8.0;
            }
            let h = crate::config::row_height(row);
            let focusable = !matches!(
                row.kind,
                crate::config::RowKind::Section | crate::config::RowKind::Info
            );
            let focused = focusable && cx.dash.set_focus == Some(focus_i);
            if focusable {
                focus_i += 1;
            }
            if y + h > top - 4.0 && y < top + view_h {
                let hy = y.max(top);
                let hb = (y + h).min(top + view_h);
                self.draw_settings_row(pm, cx, px, pw, y, h, hy, hb, a, row, hits);
                if focused {
                    stroke_rrect(
                        pm,
                        px + 0.5,
                        y + 0.5,
                        pw - 1.0,
                        h - 1.0,
                        12.0,
                        1.5,
                        rgba(accent, a * 0.9),
                    );
                }
            }
            y += h;
            prev = true;
        }
    }

    /// Draw one settings row card at `(px, y)` with width `pw`/height `h`. Used by both the
    /// category pane and the global search results list.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_settings_row(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        px: f32,
        pw: f32,
        y: f32,
        h: f32,
        hy: f32,
        hb: f32,
        a: f32,
        row: &crate::config::Row,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let green = th.c[2];
        let hint = row.hint;
        match row.kind {
            crate::config::RowKind::Section => {
                Self::bold(pm, cx, 10.0, px + 2.0, y + 8.0, th.c[8], a, row.label);
            }
            crate::config::RowKind::Toggle => {
                let hov = cx.hover == Some(Act::SetToggle(row.id));
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], bg * a));
                let ty = if hint.is_empty() {
                    y + h / 2.0
                } else {
                    y + 20.0
                };
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                if !hint.is_empty() {
                    let max_w = (pw - 16.0 - 16.0 - 58.0).max(20.0);
                    let shown = elide(&cx.fonts.regular, 11.0, hint, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        11.0,
                        px + 16.0,
                        y + 38.0,
                        th.c[8],
                        a * 0.95,
                        &shown,
                    );
                }
                let knob = match row.id {
                    crate::config::T_WIFI => self.toggles[0].value(),
                    crate::config::T_BT => self.toggles[1].value(),
                    crate::config::T_AIRPLANE => self.toggles[3].value(),
                    crate::config::T_GTK => self.toggles[4].value(),
                    crate::config::T_MIC_MUTE => self.toggles[5].value(),
                    crate::config::T_ANIM => self.toggles[6].value(),
                    crate::config::T_BLUR => self.toggles[7].value(),
                    crate::config::T_NATURAL_SCROLL => self.toggles[8].value(),
                    crate::config::T_TAP_CLICK => self.toggles[9].value(),
                    crate::config::T_NTP => self.toggles[10].value(),
                    crate::config::T_MUTE => self.knob_mute.value(),
                    id => self
                        .knob_set
                        .get(id as usize)
                        .map(|t| t.value())
                        .unwrap_or(0.0),
                };
                draw_toggle(
                    pm,
                    px + pw - 16.0 - 38.0,
                    y + (h - 22.0) / 2.0,
                    knob,
                    green,
                    a,
                );
                if hb > hy {
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetToggle(row.id),
                    });
                }
            }
            crate::config::RowKind::Choice => {
                let hov = matches!(
                    cx.hover,
                    Some(Act::SetChoice(id) | Act::SetChoicePrev(id)) if id == row.id
                );
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], bg * a));
                let ty = if hint.is_empty() {
                    y + h / 2.0
                } else {
                    y + 20.0
                };
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                if !hint.is_empty() {
                    let max_w = (pw - 16.0 - 16.0 - 150.0).max(20.0);
                    let shown = elide(&cx.fonts.regular, 11.0, hint, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        11.0,
                        px + 16.0,
                        y + 38.0,
                        th.c[8],
                        a * 0.95,
                        &shown,
                    );
                }
                let val = crate::config::choice_get(cx.cfg, row.id);
                let vw = text_width(&cx.fonts.bold, 12.0, &val);
                let bw = vw + 46.0;
                let bx = px + pw - 16.0 - bw;
                let by = y + (h - 24.0) / 2.0;
                fill_rrect(pm, bx, by, bw, 24.0, 12.0, rgba([255, 255, 255], 0.08 * a));
                stroke_rrect(
                    pm,
                    bx + 0.5,
                    by + 0.5,
                    bw - 1.0,
                    23.0,
                    12.0,
                    1.0,
                    rgba([255, 255, 255], 0.12 * a),
                );
                chevron(pm, bx + 9.0, by + 12.0, 3.0, true, rgba(th.c[8], a));
                Self::bold(pm, cx, 12.0, bx + 23.0, by + 12.0, th.c[15], a, &val);
                chevron(pm, bx + bw - 9.0, by + 12.0, 3.0, false, rgba(th.c[8], a));
                if hb > hy {
                    hits.push(Hit {
                        x: bx,
                        y: hy,
                        w: 22.0,
                        h: hb - hy,
                        act: Act::SetChoicePrev(row.id),
                    });
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetChoice(row.id),
                    });
                }
            }
            crate::config::RowKind::Text => {
                let hov = cx.hover == Some(Act::SetText(row.id));
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, 58.0, 12.0, rgba([255, 255, 255], bg * a));
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    11.0,
                    px + 16.0,
                    y + 12.0,
                    th.c[8],
                    a,
                    row.label,
                );
                let bx = px + 16.0;
                let bw = pw - 32.0;
                let by = y + 22.0;
                fill_rrect(pm, bx, by, bw, 28.0, 8.0, rgba([255, 255, 255], 0.08 * a));
                let editing = cx.dash.set_edit == Some(row.id);
                let border = if editing { th.c[4] } else { [255, 255, 255] };
                let ba = if editing { a } else { 0.12 * a };
                stroke_rrect(
                    pm,
                    bx + 0.5,
                    by + 0.5,
                    bw - 1.0,
                    27.0,
                    8.0,
                    1.0,
                    rgba(border, ba),
                );
                let tx = bx + 10.0;
                let max_w = bw - 20.0;
                if editing {
                    let chars: Vec<char> = cx.dash.set_buf.chars().collect();
                    let cursor = cx.dash.set_buf_edit.cursor.min(chars.len());
                    let (start, end) =
                        crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 12.0, max_w);
                    if let Some((sa, sb)) = cx.dash.set_buf_edit.selection(&cx.dash.set_buf) {
                        let va = sa.max(start);
                        let vb = sb.min(end);
                        if vb > va {
                            let sx = tx
                                + crate::input::width_range(
                                    &chars,
                                    start,
                                    va,
                                    &cx.fonts.regular,
                                    12.0,
                                );
                            let sw =
                                crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 12.0);
                            fill_rect(pm, sx, by + 7.0, sw, 14.0, rgba(th.c[4], 0.32 * a));
                        }
                    }
                    let shown: String = chars[start..end].iter().collect();
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        tx,
                        by + 14.0,
                        th.c[15],
                        a,
                        &shown,
                    );
                    let cxp = tx
                        + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 12.0);
                    line(
                        pm,
                        cxp + 0.5,
                        by + 7.0,
                        cxp + 0.5,
                        by + 21.0,
                        1.2,
                        rgba(th.c[15], a * 0.8),
                    );
                } else if row.id == crate::config::X_THEME_INSTALL {
                    let (text, col) = if cx.dash.theme_install_busy {
                        ("Installing…".to_string(), th.c[4])
                    } else if !cx.dash.theme_install_status.is_empty() {
                        let col = if cx.dash.theme_install_status.starts_with("Failed") {
                            th.c[1]
                        } else if cx.dash.theme_install_status.starts_with("Installed") {
                            th.c[2]
                        } else {
                            th.c[8]
                        };
                        (cx.dash.theme_install_status.clone(), col)
                    } else {
                        (
                            "Path or URL to a theme archive (.zip / .tar.gz)".to_string(),
                            th.c[8],
                        )
                    };
                    let shown = elide(&cx.fonts.regular, 12.0, &text, max_w);
                    draw_text(pm, &cx.fonts.regular, 12.0, tx, by + 14.0, col, a, &shown);
                } else {
                    let val = crate::config::text_get(cx.cfg, row.id);
                    let shown = elide_start(&cx.fonts.regular, 12.0, &val, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        tx,
                        by + 14.0,
                        th.c[15],
                        a,
                        &shown,
                    );
                }
                if hb > hy {
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetText(row.id),
                    });
                }
            }
            crate::config::RowKind::Slider => {
                let (kind, dmin, dmax, unit) = match row.id {
                    crate::config::S_BRIGHT => (0u8, 0.0, 100.0, "%"),
                    crate::config::S_VOLUME => (1u8, 0.0, 100.0, "%"),
                    crate::config::S_GAPS => (2u8, 0.0, crate::hypr::GAPS_MAX, " px"),
                    crate::config::S_ROUNDING => (3u8, 0.0, crate::hypr::ROUNDING_MAX, " px"),
                    crate::config::S_MIC_VOLUME => (4u8, 0.0, 100.0, "%"),
                    crate::config::S_CURSOR => {
                        (5u8, crate::sys::CURSOR_MIN, crate::sys::CURSOR_MAX, " px")
                    }
                    crate::config::S_ACTIVE_OPACITY => (6u8, 50.0, 100.0, "%"),
                    crate::config::S_INACTIVE_OPACITY => (7u8, 20.0, 100.0, "%"),
                    crate::config::S_BORDER => (8u8, 0.0, crate::hypr::BORDER_MAX, " px"),
                    crate::config::S_POINTER_SENS => (
                        9u8,
                        crate::hypr::SENSITIVITY_MIN,
                        crate::hypr::SENSITIVITY_MAX,
                        "",
                    ),
                    crate::config::S_REPEAT_RATE => (
                        10u8,
                        crate::hypr::REPEAT_RATE_MIN,
                        crate::hypr::REPEAT_RATE_MAX,
                        " Hz",
                    ),
                    crate::config::S_REPEAT_DELAY => (
                        11u8,
                        crate::hypr::REPEAT_DELAY_MIN,
                        crate::hypr::REPEAT_DELAY_MAX,
                        " ms",
                    ),
                    _ => (1u8, 0.0, 100.0, "%"),
                };
                let hov = cx.hover == Some(Act::Slider(kind));
                let bg = if hov { 0.09 } else { 0.05 };
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], bg * a));
                let level = match kind {
                    0 => self.sl_bright.value(),
                    1 => self.sl_vol.value(),
                    2 => self.sl_gaps.value(),
                    3 => self.sl_rounding.value(),
                    4 => self.sl_mic.value(),
                    5 => self.sl_cursor.value(),
                    6 => self.sl_active_opacity.value(),
                    7 => self.sl_inactive_opacity.value(),
                    8 => self.sl_border.value(),
                    9 => self.sl_sensitivity.value(),
                    10 => self.sl_repeat_rate.value(),
                    _ => self.sl_repeat_delay.value(),
                };
                let level = level.clamp(0.0, 1.0);
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    y + 20.0,
                    th.c[15],
                    a,
                    row.label,
                );
                let muted_here = (kind == 1 && cx.muted) || (kind == 4 && cx.dash.audio.mic_muted);
                let val = if muted_here {
                    "Muted".to_string()
                } else if kind == 9 {
                    format!("{:+.2}", dmin + level * (dmax - dmin))
                } else {
                    format!("{}{}", (dmin + level * (dmax - dmin)).round() as i32, unit)
                };
                let vw = text_width(&cx.fonts.bold, 12.0, &val);
                Self::bold(
                    pm,
                    cx,
                    12.0,
                    px + pw - 16.0 - vw,
                    y + 20.0,
                    th.c[15],
                    a,
                    &val,
                );
                let tx = px + 16.0;
                let tw = (pw - 32.0).max(10.0);
                let ty = y + 36.0;
                let bar_h = 8.0;
                fill_rrect(
                    pm,
                    tx,
                    ty,
                    tw,
                    bar_h,
                    bar_h / 2.0,
                    rgba([255, 255, 255], 0.12 * a),
                );
                if level > 0.0 {
                    let fill = (tw * level).max(bar_h);
                    let fill_col = if muted_here { th.c[8] } else { th.c[2] };
                    fill_rrect(pm, tx, ty, fill, bar_h, bar_h / 2.0, rgba(fill_col, a));
                }
                let kx = (tx + tw * level).clamp(tx + 4.0, tx + tw - 4.0);
                fill_circle(pm, kx, ty + bar_h / 2.0, 6.0, rgba([255, 255, 255], a));
                if hb > hy {
                    hits.push(Hit {
                        x: tx - 4.0,
                        y: hy,
                        w: tw + 8.0,
                        h: hb - hy,
                        act: Act::Slider(kind),
                    });
                }
            }
            crate::config::RowKind::Action => {
                let hov = cx.hover == Some(Act::SetAction(row.id));
                let armed = cx.dash.set_armed == Some(row.id);
                let bg = if armed {
                    rgba(th.c[1], 0.14 * a)
                } else {
                    rgba([255, 255, 255], if hov { 0.09 } else { 0.05 } * a)
                };
                fill_rrect(pm, px, y, pw, h, 12.0, bg);
                let ty = if hint.is_empty() {
                    y + h / 2.0
                } else {
                    y + 20.0
                };
                // The right-side value + chevron are single-line controls: centre them
                // against the full row even when the left side has title + hint.
                let ry = y + h / 2.0;
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                let mut val = match row.id {
                    crate::config::A_WIFI => {
                        if cx.dash.wifi_enabled {
                            cx.dash.wifi_ssid.clone()
                        } else {
                            "Off".to_string()
                        }
                    }
                    crate::config::A_BT => {
                        if cx.dash.bt_powered {
                            cx.dash.bt_summary()
                        } else {
                            "Off".to_string()
                        }
                    }
                    crate::config::A_WIFI_DISC => {
                        if cx.dash.wifi_enabled
                            && !cx.dash.wifi_ssid.is_empty()
                            && cx.dash.wifi_ssid != "Disconnected"
                        {
                            cx.dash.wifi_ssid.clone()
                        } else {
                            "Not connected".to_string()
                        }
                    }
                    crate::config::A_AUDIO_OUT => cx.dash.audio.default_sink_desc(),
                    crate::config::A_AUDIO_IN => cx.dash.audio.default_source_desc(),
                    crate::config::A_CURSOR_THEME => cx.dash.cursor_theme.clone(),
                    crate::config::A_ICON_THEME => cx.dash.icon_theme.clone(),
                    crate::config::A_GTK_THEME => cx.dash.gtk_theme.clone(),
                    crate::config::A_DEFAULT_BROWSER => default_app_label(cx, 0),
                    crate::config::A_FILE_MANAGER => default_app_label(cx, 1),
                    crate::config::A_TERMINAL => default_app_label(cx, 2),
                    crate::config::A_IMAGE_VIEWER => default_app_label(cx, 3),
                    crate::config::A_AUDIO_PROFILE => cx.dash.audio.active_profile_desc(),
                    crate::config::A_CHECK_UPDATES => {
                        if cx.dash.update_checking {
                            "Checking…".to_string()
                        } else {
                            String::new()
                        }
                    }
                    crate::config::A_UPDATE_SYSTEM => {
                        if cx.dash.update_running {
                            "Running…".to_string()
                        } else if cx.dash.update_auth {
                            "Password needed".to_string()
                        } else if cx.dash.update_status.starts_with("Update failed") {
                            "Failed".to_string()
                        } else {
                            String::new()
                        }
                    }
                    crate::config::A_APP_VOLUME => {
                        let n = cx.dash.audio.apps.len();
                        if n == 0 {
                            "None".to_string()
                        } else if n == 1 {
                            "1 app".to_string()
                        } else {
                            format!("{n} apps")
                        }
                    }
                    crate::config::A_CLEAR_NOTIF => {
                        if cx.notifs.is_empty() {
                            String::new()
                        } else {
                            format!("{} stored", cx.notifs.len())
                        }
                    }
                    _ => String::new(),
                };
                if armed {
                    val = "Click again to confirm".to_string();
                }
                let chev_x = px + pw - 16.0;
                let mut right_edge = chev_x - 8.0;
                if !val.is_empty() {
                    let shown = elide(&cx.fonts.regular, 12.0, &val, 190.0);
                    let vw = text_width(&cx.fonts.regular, 12.0, &shown);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        chev_x - 12.0 - vw,
                        ry,
                        if armed { th.c[1] } else { th.c[8] },
                        a,
                        &shown,
                    );
                    right_edge = (chev_x - 12.0 - vw - 12.0).max(px + 16.0);
                }
                chevron(pm, chev_x, ry, 3.5, false, rgba(th.c[8], a));
                if !hint.is_empty() {
                    let max_w = (right_edge - (px + 16.0)).max(20.0);
                    let shown = elide(&cx.fonts.regular, 11.0, hint, max_w);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        11.0,
                        px + 16.0,
                        y + 38.0,
                        th.c[8],
                        a * 0.95,
                        &shown,
                    );
                }
                if hb > hy {
                    hits.push(Hit {
                        x: px,
                        y: hy,
                        w: pw,
                        h: hb - hy,
                        act: Act::SetAction(row.id),
                    });
                }
            }
            crate::config::RowKind::Info => {
                fill_rrect(pm, px, y, pw, h, 12.0, rgba([255, 255, 255], 0.05 * a));
                let ty = y + h / 2.0;
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    px + 16.0,
                    ty,
                    th.c[15],
                    a,
                    row.label,
                );
                let (val, vcol) = match row.id {
                    crate::config::I_BATTERY => match cx.batt {
                        Some(b) => {
                            let v = if let Some(m) = b.mins_left {
                                format!("{}% / {}h {:02}m left", b.pct, m / 60, m % 60)
                            } else if b.charging {
                                format!("{}% / Charging", b.pct)
                            } else {
                                format!("{}%", b.pct)
                            };
                            (v, th.c[8])
                        }
                        None => ("No battery".to_string(), th.c[8]),
                    },
                    crate::config::I_BATTERY_HEALTH => match cx.batt {
                        Some(b) if b.design_wh > 0.0 => (
                            format!(
                                "{}% · {:.1} / {:.1} Wh",
                                b.health_pct, b.full_wh, b.design_wh
                            ),
                            th.c[8],
                        ),
                        _ => ("No battery".to_string(), th.c[8]),
                    },
                    crate::config::I_BATTERY_CYCLES => match cx.batt.and_then(|b| b.cycles) {
                        Some(c) => (c.to_string(), th.c[8]),
                        None => ("N/A".to_string(), th.c[8]),
                    },
                    crate::config::I_NETWORK => (cx.dash.net_summary.clone(), th.c[8]),
                    crate::config::I_HOST => (cx.dash.sys_info.host.clone(), th.c[8]),
                    crate::config::I_KERNEL => (cx.dash.sys_info.kernel.clone(), th.c[8]),
                    crate::config::I_HYPR => (cx.dash.sys_info.hyprland.clone(), th.c[8]),
                    crate::config::I_IP => (cx.dash.sys_info.ips.clone(), th.c[8]),
                    crate::config::I_UPTIME => (cx.dash.sys_info.uptime.clone(), th.c[8]),
                    crate::config::I_TIMEZONE => (cx.dash.timezone.clone(), th.c[8]),
                    crate::config::I_UPDATES => {
                        let d = cx.dash;
                        if d.update_auth {
                            ("Password needed".to_string(), th.c[4])
                        } else if d.update_running {
                            let v = if d.update_progress.is_empty() {
                                "Updating…".to_string()
                            } else {
                                d.update_progress.clone()
                            };
                            (v, th.c[4])
                        } else if d.update_checking {
                            ("Checking…".to_string(), th.c[8])
                        } else if !d.update_status.is_empty() {
                            let col = if d.update_status.starts_with("Update failed")
                                || d.update_status.starts_with("Check failed")
                            {
                                th.c[1]
                            } else {
                                th.c[8]
                            };
                            (d.update_status.clone(), col)
                        } else if d.update_count > 0 {
                            (format!("{} available", d.update_count), th.c[4])
                        } else {
                            ("Up to date".to_string(), th.c[2])
                        }
                    }
                    id if id >= crate::config::I_DEP_BASE => {
                        let idx = (id - crate::config::I_DEP_BASE) as usize;
                        match cx.dash.sys_info.deps.get(idx) {
                            Some((_, true)) => ("available".to_string(), th.c[2]),
                            Some((_, false)) => ("missing".to_string(), th.c[1]),
                            None => (String::new(), th.c[8]),
                        }
                    }
                    _ => (String::new(), th.c[8]),
                };
                if !val.is_empty() {
                    let label_w = text_width(&cx.fonts.regular, 13.0, row.label);
                    let max_w = (pw - 16.0 - 16.0 - label_w - 20.0).max(40.0);
                    let shown = elide(&cx.fonts.regular, 12.0, &val, max_w);
                    let vw = text_width(&cx.fonts.regular, 12.0, &shown);
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        px + pw - 16.0 - vw,
                        ty,
                        vcol,
                        a,
                        &shown,
                    );
                }
            }
        }
    }

    /// Draw the solid header cover plus the view title/subtitle for one pane.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_settings_header(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        px0: f32,
        iy: f32,
        pw: f32,
        a: f32,
        view: SettingsView,
        dx: f32,
    ) {
        let th = cx.theme;
        let px = px0 + dx;
        let (title, desc) = settings_view_text(view);
        let has_back = view.page.is_some();
        let text_x = if has_back { px + 34.0 } else { px };
        if has_back {
            let bx = px + 15.0;
            let by = iy + 32.0;
            let hov = cx.hover == Some(Act::SettingsPageBack);
            fill_circle(
                pm,
                bx,
                by,
                15.0,
                rgba([255, 255, 255], if hov { 0.16 } else { 0.09 } * a),
            );
            chevron(pm, bx, by, 4.5, true, rgba(th.c[15], a));
        }
        Self::bold(pm, cx, 20.0, text_x, iy + 34.0, th.c[15], a, title);
        draw_text(
            pm,
            &cx.fonts.regular,
            12.0,
            text_x,
            iy + 58.0,
            th.c[8],
            a,
            desc,
        );
        line(
            pm,
            text_x,
            iy + 76.0,
            px + pw,
            iy + 76.0,
            1.0,
            rgba([255, 255, 255], 0.06 * a),
        );
    }
}
