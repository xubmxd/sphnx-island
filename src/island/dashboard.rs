use super::*;

impl Island {
    pub(super) fn draw_dashboard(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let a = a * self.pulse.value();
        match cx.dash.view {
            DView::Main => self.dash_main(pm, cx, ix, iy, iw, a, hits),
            DView::Wifi => self.dash_wifi(pm, cx, ix, iy, iw, a, hits),
            DView::WifiDetail => self.dash_wifi_detail(pm, cx, ix, iy, iw, a, hits),
            DView::WifiPassword => self.dash_wifi_password(pm, cx, ix, iy, iw, a, hits),
            DView::Bt => self.dash_bt(pm, cx, ix, iy, iw, a, hits),
            DView::BtDetail => self.dash_bt_detail(pm, cx, ix, iy, iw, a, hits),
        }
    }

    pub(super) fn dash_header(
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        title: &str,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        fill_circle(
            pm,
            ix + 32.0,
            iy + 32.0,
            16.0,
            rgba([255, 255, 255], 0.1 * a),
        );
        chevron(pm, ix + 32.0, iy + 32.0, 5.0, true, rgba(th.c[15], a));
        Self::bold(
            pm,
            cx,
            16.0,
            ix + 16.0 + 32.0 + 8.0,
            iy + 32.0,
            th.c[15],
            a,
            title,
        );
        hits.push(Hit {
            x: ix + 12.0,
            y: iy + 12.0,
            w: 40.0,
            h: 40.0,
            act: Act::DashBack,
        });
    }

    pub(super) fn dash_main(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let blue = th.c[4];
        let green = th.c[2];

        // time + date + battery + gear
        let tcy = iy + 14.0 + 12.0;
        let time = cx.now.dash_time();
        let tw = Self::bold(pm, cx, 20.0, ix + 14.0, tcy, th.c[15], a, &time);
        let date = format!(
            "{}, {} {}",
            crate::timeinfo::WEEKDAYS_SHORT[(cx.now.wday % 7) as usize],
            crate::timeinfo::MONTHS_SHORT[cx.now.mon as usize],
            cx.now.mday
        );
        draw_text(
            pm,
            &cx.fonts.regular,
            12.0,
            ix + 14.0 + tw + 7.0,
            tcy + 3.0,
            th.c[8],
            a,
            &date,
        );
        let gear_left = ix + iw - 14.0 - 26.0;
        if let Some(b) = cx.batt {
            let txt = format!("{}%", b.pct);
            let w2 = text_width(&cx.fonts.bold, 12.0, &txt);
            let rx = gear_left - 10.0;
            let col = if b.pct <= 20 && !b.charging {
                th.c[1]
            } else {
                th.c[15]
            };
            Self::bold(pm, cx, 12.0, rx - w2, tcy, col, a, &txt);
            draw_battery(pm, rx - w2 - 6.0 - 20.0, tcy, b.pct, b.charging, col, a);
        }
        // settings gear (28 px button)
        let (gcx, gcy) = (ix + iw - 14.0 - 13.0, tcy);
        fill_circle(pm, gcx, gcy, 13.0, rgba([255, 255, 255], 0.08 * a));
        let ic = rgba(th.c[15], a);
        for i in 0..8 {
            let (sn, cs) = (i as f32 * 45.0_f32).to_radians().sin_cos();
            line(
                pm,
                gcx + 6.0 * cs,
                gcy + 6.0 * sn,
                gcx + 8.6 * cs,
                gcy + 8.6 * sn,
                2.4,
                ic,
            );
        }
        fill_circle(pm, gcx, gcy, 6.2, ic);
        let bg = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_circle(pm, gcx, gcy, 2.4, rgba(bg, a));
        hits.push(Hit {
            x: gcx - 16.0,
            y: gcy - 16.0,
            w: 32.0,
            h: 32.0,
            act: Act::DashSettings,
        });

        // cards
        let cy0 = iy + 46.0;
        let cw = (iw - 32.0 - 16.0) / 2.0;
        for (i, (title, on, sub)) in [
            (
                "Wi-Fi",
                d.wifi_enabled,
                if d.wifi_enabled {
                    d.wifi_ssid.clone()
                } else {
                    "Off".to_string()
                },
            ),
            (
                "Bluetooth",
                d.bt_powered,
                if d.bt_powered {
                    d.bt_summary()
                } else {
                    "Off".to_string()
                },
            ),
        ]
        .iter()
        .enumerate()
        {
            let x = ix + 16.0 + i as f32 * (cw + 16.0);
            fill_rrect(pm, x, cy0, cw, 82.0, 16.0, rgba([255, 255, 255], 0.08 * a));
            let ic = if *on {
                rgba(blue, a)
            } else {
                rgba([255, 255, 255], 0.2 * a)
            };
            fill_circle(pm, x + 25.0, cy0 + 24.0, 12.0, ic);
            let white = rgba([255, 255, 255], a);
            if i == 0 {
                wifi_icon(pm, x + 25.0, cy0 + 24.0, 11.0, white);
            } else {
                bt_icon(pm, x + 25.0, cy0 + 24.0, 12.0, white);
            }
            // toggle
            let tx = x + cw - 12.0 - 38.0;
            draw_toggle(pm, tx, cy0 + 14.0, self.toggles[i].value(), green, a);
            hits.push(Hit {
                x: tx - 5.0,
                y: cy0 + 9.0,
                w: 46.0,
                h: 32.0,
                act: if i == 0 {
                    Act::WifiToggle
                } else {
                    Act::BtToggle
                },
            });
            // labels
            Self::bold(pm, cx, 12.0, x + 12.0, cy0 + 50.0, th.c[15], a, title);
            let sub = elide(&cx.fonts.regular, 10.0, sub, cw - 12.0 - 12.0 - 14.0);
            draw_text(
                pm,
                &cx.fonts.regular,
                10.0,
                x + 12.0,
                cy0 + 65.0,
                th.c[8],
                a,
                &sub,
            );
            chevron(pm, x + cw - 16.0, cy0 + 59.0, 3.5, false, rgba(th.c[8], a));
            hits.push(Hit {
                x,
                y: cy0,
                w: cw,
                h: 82.0,
                act: if i == 0 { Act::DashWifi } else { Act::DashBt },
            });
        }

        // handle
        fill_rrect(
            pm,
            ix + iw / 2.0 - 14.0,
            iy + 138.0,
            28.0,
            4.0,
            2.0,
            rgba([255, 255, 255], 0.2 * a),
        );

        // sliders
        let sy1 = iy + 154.0;
        let sy2 = iy + 222.0;
        slider(
            pm,
            cx,
            ix + 16.0,
            sy1,
            iw - 32.0,
            self.sl_bright.value(),
            0,
            a,
            hits,
        );
        slider(
            pm,
            cx,
            ix + 16.0,
            sy2,
            iw - 32.0,
            self.sl_vol.value(),
            1,
            a,
            hits,
        );
        // background click closes
        hits.push(Hit {
            x: ix,
            y: iy,
            w: iw,
            h: 300.0,
            act: Act::DashClose,
        });
    }

    pub(super) fn dash_wifi(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let blue = th.c[4];
        let top = iy + 64.0;
        let view_h = 336.0 - 64.0 - 16.0;
        let n = d.wifi_list.len();

        if !d.wifi_enabled || n == 0 {
            let mx = ix + iw / 2.0;
            let my = iy + 64.0 + view_h / 2.0;
            wifi_icon(
                pm,
                mx,
                my - 18.0,
                30.0,
                rgba(th.c[8], a * if d.wifi_enabled { 0.35 } else { 1.0 }),
            );
            let msg = if !d.wifi_enabled {
                "Wi-Fi is Off"
            } else {
                "No Networks Found"
            };
            text_centered(pm, &cx.fonts.regular, 13.0, mx, my + 22.0, th.c[8], a, msg);
        } else {
            let content = n as f32 * 44.0 + (n as f32 - 1.0) * 8.0;
            let max_scroll = (content - view_h).max(0.0);
            self.dash_scroll = self.dash_scroll.clamp(0.0, max_scroll);
            self.dash_scroll_a.set(self.dash_scroll);
            let mut y = top - self.dash_scroll_a.value().clamp(0.0, max_scroll);
            for (i, net) in d.wifi_list.iter().enumerate() {
                if y + 44.0 > top - 4.0 && y < top + view_h {
                    let bg = if net.inuse {
                        rgba(th.c[4], 0.2 * a)
                    } else {
                        rgba([255, 255, 255], 0.05 * a)
                    };
                    fill_rrect(pm, ix + 16.0, y, iw - 32.0, 44.0, 12.0, bg);
                    let col = if net.inuse { blue } else { th.c[15] };
                    let sig_a = if net.signal >= 80 {
                        1.0
                    } else if net.signal >= 55 {
                        0.75
                    } else if net.signal >= 30 {
                        0.5
                    } else {
                        0.3
                    };
                    wifi_icon(
                        pm,
                        ix + 16.0 + 12.0 + 8.0,
                        y + 22.0,
                        15.0,
                        rgba(col, a * sig_a),
                    );
                    let name = elide(
                        &cx.fonts.bold,
                        13.0,
                        &net.ssid,
                        iw - 32.0 - 12.0 - 26.0 - 10.0 - 50.0,
                    );
                    Self::bold(
                        pm,
                        cx,
                        13.0,
                        ix + 16.0 + 12.0 + 26.0 + 4.0,
                        y + 22.0,
                        col,
                        a,
                        &name,
                    );
                    let rx = ix + iw - 16.0 - 12.0;
                    if net.inuse {
                        line(
                            pm,
                            rx - 12.0,
                            y + 22.0,
                            rx - 8.0,
                            y + 26.0,
                            2.0,
                            rgba(blue, a),
                        );
                        line(pm, rx - 8.0, y + 26.0, rx, y + 17.0, 2.0, rgba(blue, a));
                    } else {
                        chevron(pm, rx - 4.0, y + 22.0, 4.0, false, rgba(th.c[8], a));
                        if net.secured {
                            lock_icon(pm, rx - 22.0, y + 22.0, rgba(th.c[8], a));
                        }
                    }
                    if y > top - 20.0 {
                        hits.push(Hit {
                            x: ix + 16.0,
                            y,
                            w: iw - 32.0,
                            h: 44.0,
                            act: Act::WifiRow(i as u16),
                        });
                    }
                }
                y += 52.0;
            }
        }
        // header covers scrolled rows
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, iw, 64.0, rgba(cover, a));
        Self::dash_header(pm, cx, ix, iy, "Wi-Fi Networks", a, hits);
        if d.wifi_scanning {
            arc_stroke(
                pm,
                ix + iw - 16.0 - 7.0,
                iy + 32.0,
                6.0,
                cx.vis_phase * 160.0,
                cx.vis_phase * 160.0 + 270.0,
                2.0,
                rgba(th.c[8], a),
            );
        }
    }

    pub(super) fn dash_wifi_detail(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        Self::dash_header(pm, cx, ix, iy, "Network Info", a, hits);
        let mx = ix + iw / 2.0;
        wifi_icon(pm, mx, iy + 90.0, 26.0, rgba(th.c[4], a));
        text_centered(
            pm,
            &cx.fonts.bold,
            16.0,
            mx,
            iy + 128.0,
            th.c[15],
            a,
            &elide(&cx.fonts.bold, 16.0, &d.target_ssid, iw - 48.0),
        );
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            mx,
            iy + 148.0,
            th.c[8],
            a,
            "Connected",
        );
        // network details card: IP / gateway / DNS
        let bw = iw - 32.0;
        let cx0 = ix + 16.0;
        let cy0 = iy + 160.0;
        fill_rrect(
            pm,
            cx0,
            cy0,
            bw,
            64.0,
            12.0,
            rgba([255, 255, 255], 0.05 * a),
        );
        let rows = [
            ("IP address", d.wifi_ip.as_str()),
            ("Gateway", d.wifi_gateway.as_str()),
            ("DNS", d.wifi_dns.as_str()),
        ];
        for (i, (label, val)) in rows.iter().enumerate() {
            let ry = cy0 + 18.0 + i as f32 * 18.0;
            draw_text(
                pm,
                &cx.fonts.regular,
                11.0,
                cx0 + 12.0,
                ry,
                th.c[8],
                a,
                label,
            );
            let lw = text_width(&cx.fonts.regular, 11.0, label);
            let max_w = (bw - 24.0 - lw - 12.0).max(30.0);
            let shown = elide(&cx.fonts.regular, 11.0, val, max_w);
            let vw = text_width(&cx.fonts.regular, 11.0, &shown);
            draw_text(
                pm,
                &cx.fonts.regular,
                11.0,
                cx0 + bw - 12.0 - vw,
                ry,
                th.c[15],
                a,
                &shown,
            );
        }
        let y1 = iy + 236.0;
        fill_rrect(pm, cx0, y1, bw, 36.0, 10.0, rgba([255, 255, 255], 0.08 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            13.0,
            mx,
            y1 + 18.0,
            th.c[15],
            a,
            "Disconnect",
        );
        hits.push(Hit {
            x: cx0,
            y: y1,
            w: bw,
            h: 36.0,
            act: Act::WifiDisconnect,
        });
        let y2 = iy + 280.0;
        fill_rrect(pm, cx0, y2, bw, 36.0, 10.0, rgba(th.c[1], 0.15 * a));
        text_centered(
            pm,
            &cx.fonts.regular,
            13.0,
            mx,
            y2 + 18.0,
            th.c[1],
            a,
            "Forget This Network",
        );
        hits.push(Hit {
            x: cx0,
            y: y2,
            w: bw,
            h: 36.0,
            act: Act::WifiForget,
        });
    }

    pub(super) fn dash_wifi_password(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let mx = ix + iw / 2.0;
        match d.flow {
            Flow::Password => {
                Self::dash_header(pm, cx, ix, iy, "Enter Password", a, hits);
                let net = format!("Network: {}", d.target_ssid);
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    ix + 20.0,
                    iy + 78.0,
                    th.c[8],
                    a,
                    &elide(&cx.fonts.regular, 13.0, &net, iw - 40.0),
                );
                let fy = iy + 96.0;
                fill_rrect(
                    pm,
                    ix + 20.0,
                    fy,
                    iw - 40.0,
                    44.0,
                    12.0,
                    rgba([255, 255, 255], 0.08 * a),
                );
                stroke_rrect(
                    pm,
                    ix + 20.5,
                    fy + 0.5,
                    iw - 41.0,
                    43.0,
                    12.0,
                    1.0,
                    rgba([255, 255, 255], 0.2 * a),
                );
                if d.password.is_empty() {
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        14.0,
                        ix + 32.0,
                        fy + 22.0,
                        th.c[8],
                        a,
                        "Enter network password...",
                    );
                    line(
                        pm,
                        ix + 32.0,
                        fy + 13.0,
                        ix + 32.0,
                        fy + 31.0,
                        1.2,
                        rgba(th.c[15], a * 0.8),
                    );
                } else {
                    let chars: Vec<char> = std::iter::repeat('•')
                        .take(d.password.chars().count())
                        .collect();
                    let cursor = d.password_edit.cursor.min(chars.len());
                    let max_w = iw - 40.0 - 24.0;
                    let (start, end) =
                        crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 14.0, max_w);
                    if let Some((sa, sb)) = d.password_edit.selection(&d.password) {
                        let va = sa.max(start);
                        let vb = sb.min(end);
                        if vb > va {
                            let sx = ix
                                + 32.0
                                + crate::input::width_range(
                                    &chars,
                                    start,
                                    va,
                                    &cx.fonts.regular,
                                    14.0,
                                );
                            let sw =
                                crate::input::width_range(&chars, va, vb, &cx.fonts.regular, 14.0);
                            fill_rect(pm, sx, fy + 13.0, sw, 18.0, rgba(th.c[4], 0.32 * a));
                        }
                    }
                    let shown: String = chars[start..end].iter().collect();
                    draw_text(
                        pm,
                        &cx.fonts.regular,
                        14.0,
                        ix + 32.0,
                        fy + 22.0,
                        th.c[15],
                        a,
                        &shown,
                    );
                    let cxp = ix
                        + 32.0
                        + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 14.0);
                    line(
                        pm,
                        cxp + 0.5,
                        fy + 13.0,
                        cxp + 0.5,
                        fy + 31.0,
                        1.2,
                        rgba(th.c[15], a * 0.8),
                    );
                }
                let by = iy + 336.0 - 20.0 - 44.0;
                fill_rrect(pm, ix + 20.0, by, iw - 40.0, 44.0, 12.0, rgba(th.c[4], a));
                let lw = text_width(&cx.fonts.bold, 14.0, "Connect");
                Self::bold(
                    pm,
                    cx,
                    14.0,
                    mx - lw / 2.0,
                    by + 22.0,
                    [255, 255, 255],
                    a,
                    "Connect",
                );
                hits.push(Hit {
                    x: ix + 20.0,
                    y: by,
                    w: iw - 40.0,
                    h: 44.0,
                    act: Act::WifiConnectBtn,
                });
            }
            _ => {
                let cy = iy + 336.0 / 2.0 - 12.0;
                match d.flow {
                    Flow::Connecting => {
                        arc_stroke(
                            pm,
                            mx,
                            cy,
                            13.0,
                            cx.vis_phase * 200.0,
                            cx.vis_phase * 200.0 + 270.0,
                            3.0,
                            rgba(th.c[4], a),
                        );
                    }
                    Flow::Success => {
                        line(pm, mx - 9.0, cy, mx - 3.0, cy + 7.0, 3.0, rgba(th.c[2], a));
                        line(
                            pm,
                            mx - 3.0,
                            cy + 7.0,
                            mx + 10.0,
                            cy - 8.0,
                            3.0,
                            rgba(th.c[2], a),
                        );
                    }
                    _ => {
                        line(pm, mx, cy - 10.0, mx, cy + 2.0, 3.0, rgba(th.c[1], a));
                        fill_circle(pm, mx, cy + 9.0, 2.0, rgba(th.c[1], a));
                    }
                }
                let msg = match d.flow {
                    Flow::Connecting => "Connecting...",
                    Flow::Success => "Connected",
                    _ => "Connection Failed",
                };
                text_centered(pm, &cx.fonts.bold, 14.0, mx, cy + 36.0, th.c[15], a, msg);
                if d.flow == Flow::Error {
                    text_centered(
                        pm,
                        &cx.fonts.regular,
                        12.0,
                        mx,
                        cy + 58.0,
                        th.c[8],
                        a,
                        "Tap back to try again",
                    );
                    fill_circle(
                        pm,
                        ix + 32.0,
                        iy + 32.0,
                        16.0,
                        rgba([255, 255, 255], 0.1 * a),
                    );
                    chevron(pm, ix + 32.0, iy + 32.0, 5.0, true, rgba(th.c[15], a));
                    hits.push(Hit {
                        x: ix + 12.0,
                        y: iy + 12.0,
                        w: 40.0,
                        h: 40.0,
                        act: Act::DashBack,
                    });
                }
            }
        }
    }

    pub(super) fn dash_bt(
        &mut self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let top = iy + 64.0;
        let view_h = 336.0 - 64.0 - 16.0;

        if !d.bt_available || !d.bt_powered || d.bt_devices.is_empty() {
            let mx = ix + iw / 2.0;
            let my = iy + 64.0 + view_h / 2.0;
            bt_icon(
                pm,
                mx,
                my - 18.0,
                30.0,
                rgba(
                    th.c[8],
                    a * if d.bt_available && d.bt_powered {
                        0.35
                    } else {
                        1.0
                    },
                ),
            );
            let msg = if !d.bt_available {
                "Bluetooth Unavailable"
            } else if !d.bt_powered {
                "Bluetooth is Off"
            } else if d.bt_scanning {
                "Searching..."
            } else {
                "No Devices Found"
            };
            text_centered(pm, &cx.fonts.regular, 13.0, mx, my + 22.0, th.c[8], a, msg);
        } else {
            // layout: section labels + 48px rows
            let mut items: Vec<(Option<usize>, &str)> = Vec::new();
            let mut last_rank = 9;
            for (i, dev) in d.bt_devices.iter().enumerate() {
                let rank = if dev.connected {
                    0
                } else if dev.paired {
                    1
                } else {
                    2
                };
                if rank != last_rank {
                    last_rank = rank;
                    items.push((None, ["CONNECTED", "MY DEVICES", "OTHER DEVICES"][rank]));
                }
                items.push((Some(i), ""));
            }
            let content: f32 = items
                .iter()
                .map(|(i, _)| if i.is_some() { 48.0 } else { 14.0 })
                .sum::<f32>()
                + 8.0 * (items.len() as f32 - 1.0);
            self.dash_scroll = self.dash_scroll.clamp(0.0, (content - view_h).max(0.0));
            self.dash_scroll_a.set(self.dash_scroll);
            let mut y = top
                - self
                    .dash_scroll_a
                    .value()
                    .clamp(0.0, (content - view_h).max(0.0));
            for (idx, label) in &items {
                match idx {
                    None => {
                        if y + 14.0 > top - 4.0 && y < top + view_h {
                            Self::bold(pm, cx, 10.0, ix + 20.0, y + 7.0, th.c[8], a, label);
                        }
                        y += 14.0 + 8.0;
                    }
                    Some(i) => {
                        if y + 48.0 > top - 4.0 && y < top + view_h {
                            let dev = &d.bt_devices[*i];
                            let bg = if dev.connected {
                                rgba(th.c[4], 0.2 * a)
                            } else {
                                rgba([255, 255, 255], 0.05 * a)
                            };
                            fill_rrect(pm, ix + 16.0, y, iw - 32.0, 48.0, 12.0, bg);
                            let col = if dev.connected { th.c[4] } else { th.c[15] };
                            bt_icon(pm, ix + 16.0 + 20.0, y + 24.0, 15.0, rgba(col, a));
                            let nm = elide(
                                &cx.fonts.bold,
                                13.0,
                                &dev.name,
                                iw - 32.0 - 36.0 - 12.0 - 40.0,
                            );
                            Self::bold(pm, cx, 13.0, ix + 16.0 + 36.0, y + 17.0, col, a, &nm);
                            let status = if dev.connected {
                                "Connected"
                            } else if dev.paired {
                                "Paired"
                            } else {
                                "Not Paired"
                            };
                            draw_text(
                                pm,
                                &cx.fonts.regular,
                                11.0,
                                ix + 16.0 + 36.0,
                                y + 33.0,
                                th.c[8],
                                a,
                                status,
                            );
                            let bx = ix + iw - 16.0 - 12.0 - 14.0;
                            fill_circle(pm, bx, y + 24.0, 14.0, rgba([255, 255, 255], 0.08 * a));
                            chevron(pm, bx + 1.0, y + 24.0, 4.0, false, rgba(th.c[15], a));
                            if y > top - 24.0 {
                                hits.push(Hit {
                                    x: bx - 14.0,
                                    y: y + 10.0,
                                    w: 28.0,
                                    h: 28.0,
                                    act: Act::BtInfo(*i as u16),
                                });
                                hits.push(Hit {
                                    x: ix + 16.0,
                                    y,
                                    w: iw - 32.0,
                                    h: 48.0,
                                    act: Act::BtRow(*i as u16),
                                });
                            }
                        }
                        y += 48.0 + 8.0;
                    }
                }
            }
        }
        let cover = crate::appearance::surface_bg(cx.cfg.appearance, th.c[0]);
        fill_rect(pm, ix, iy, iw, 64.0, rgba(cover, a));
        Self::dash_header(pm, cx, ix, iy, "Bluetooth", a, hits);
        if d.bt_scanning {
            arc_stroke(
                pm,
                ix + iw - 16.0 - 7.0,
                iy + 32.0,
                6.0,
                cx.vis_phase * 160.0,
                cx.vis_phase * 160.0 + 270.0,
                2.0,
                rgba(th.c[8], a),
            );
        }
    }

    pub(super) fn dash_bt_detail(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        Self::dash_header(pm, cx, ix, iy, "Device Info", a, hits);
        let Some(dev) = cx.dash.bt_selected() else {
            return;
        };
        let mx = ix + iw / 2.0;
        bt_icon(pm, mx - 0.0, iy + 78.0, 20.0, rgba(th.c[4], a));
        text_centered(
            pm,
            &cx.fonts.bold,
            15.0,
            mx,
            iy + 104.0,
            th.c[15],
            a,
            &elide(&cx.fonts.bold, 15.0, &dev.name, iw - 48.0),
        );
        let status = if dev.connected {
            "Connected"
        } else if dev.paired {
            "Paired"
        } else {
            "Not Paired"
        };
        text_centered(
            pm,
            &cx.fonts.regular,
            12.0,
            mx,
            iy + 124.0,
            th.c[8],
            a,
            status,
        );

        let mut y = iy + 142.0;
        if let Some(b) = dev.battery {
            fill_rrect(
                pm,
                ix + 16.0,
                y,
                iw - 32.0,
                44.0,
                14.0,
                rgba([255, 255, 255], 0.06 * a),
            );
            Self::bold(pm, cx, 13.0, ix + 32.0, y + 22.0, th.c[15], a, "Battery");
            let t = format!("{b}%");
            let tw = text_width(&cx.fonts.bold, 13.0, &t);
            Self::bold(pm, cx, 13.0, ix + iw - 32.0 - tw, y + 22.0, th.c[4], a, &t);
            y += 50.0;
        }
        if dev.paired {
            fill_rrect(
                pm,
                ix + 16.0,
                y,
                iw - 32.0,
                44.0,
                14.0,
                rgba([255, 255, 255], 0.06 * a),
            );
            Self::bold(pm, cx, 13.0, ix + 32.0, y + 22.0, th.c[15], a, "Trusted");
            let tx = ix + iw - 32.0 - 38.0;
            draw_toggle(pm, tx, y + 11.0, self.toggles[2].value(), th.c[2], a);
            hits.push(Hit {
                x: tx - 6.0,
                y: y + 2.0,
                w: 50.0,
                h: 40.0,
                act: Act::BtTrust,
            });
        }
        let bw = iw - 32.0;
        let yb = iy + 336.0 - 16.0 - 44.0;
        let (conn_y, forget) = if dev.paired {
            (yb - 8.0 - 44.0, true)
        } else {
            (yb, false)
        };
        fill_rrect(
            pm,
            ix + 16.0,
            conn_y,
            bw,
            44.0,
            12.0,
            rgba([255, 255, 255], 0.08 * a),
        );
        let lbl = if dev.connected {
            "Disconnect"
        } else if dev.paired {
            "Connect"
        } else {
            "Pair"
        };
        text_centered(
            pm,
            &cx.fonts.regular,
            14.0,
            mx,
            conn_y + 22.0,
            th.c[15],
            a,
            lbl,
        );
        hits.push(Hit {
            x: ix + 16.0,
            y: conn_y,
            w: bw,
            h: 44.0,
            act: Act::BtConnToggle,
        });
        if forget {
            fill_rrect(pm, ix + 16.0, yb, bw, 44.0, 12.0, rgba(th.c[1], 0.15 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                14.0,
                mx,
                yb + 22.0,
                th.c[1],
                a,
                "Forget This Device",
            );
            hits.push(Hit {
                x: ix + 16.0,
                y: yb,
                w: bw,
                h: 44.0,
                act: Act::BtForget,
            });
        }
    }

    pub(super) fn draw_updates(
        &self,
        pm: &mut Pixmap,
        cx: &Ctx,
        ix: f32,
        iy: f32,
        iw: f32,
        a: f32,
        hits: &mut Vec<Hit>,
    ) {
        let th = cx.theme;
        let d = cx.dash;
        let mx = ix + iw / 2.0;
        Self::bold(
            pm,
            cx,
            15.0,
            mx - 48.0,
            iy + 28.0,
            th.c[15],
            a,
            "System updates",
        );
        if d.update_auth {
            let err = !d.update_auth_error.is_empty();
            let status = if err {
                d.update_auth_error.clone()
            } else {
                "Enter your password to update".to_string()
            };
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                mx,
                iy + 52.0,
                if err { th.c[1] } else { th.c[15] },
                a,
                &status,
            );
            let fx = ix + 16.0;
            let fy = iy + 64.0;
            let fw = iw - 32.0;
            fill_rrect(pm, fx, fy, fw, 34.0, 10.0, rgba([255, 255, 255], 0.07 * a));
            stroke_rrect(
                pm,
                fx + 0.5,
                fy + 0.5,
                fw - 1.0,
                33.0,
                10.0,
                1.0,
                rgba(th.c[4], a * 0.8),
            );
            let n = d.update_password.chars().count();
            if n == 0 {
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    12.0,
                    fx + 12.0,
                    fy + 21.0,
                    th.c[8],
                    a * 0.8,
                    "Password",
                );
                line(
                    pm,
                    fx + 12.0,
                    fy + 8.0,
                    fx + 12.0,
                    fy + 26.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            } else {
                let chars: Vec<char> = std::iter::repeat('•').take(n).collect();
                let cursor = d.update_password_edit.cursor.min(n);
                let max_w = fw - 24.0;
                let (start, end) =
                    crate::input::visible_range(&chars, cursor, &cx.fonts.regular, 13.0, max_w);
                let shown: String = chars[start..end].iter().collect();
                draw_text(
                    pm,
                    &cx.fonts.regular,
                    13.0,
                    fx + 12.0,
                    fy + 21.0,
                    th.c[15],
                    a,
                    &shown,
                );
                let cxp = fx
                    + 12.0
                    + crate::input::width_range(&chars, start, cursor, &cx.fonts.regular, 13.0);
                line(
                    pm,
                    cxp + 0.5,
                    fy + 8.0,
                    cxp + 0.5,
                    fy + 26.0,
                    1.2,
                    rgba(th.c[15], a * 0.8),
                );
            }
            text_centered(
                pm,
                &cx.fonts.regular,
                10.5,
                mx,
                iy + 112.0,
                th.c[8],
                a * 0.9,
                "Sent to sudo over stdin; never stored",
            );
            let bw = (iw - 32.0 - 12.0) / 2.0;
            let by = iy + 124.0;
            let bh = 36.0;
            let x1 = ix + 16.0;
            fill_rrect(pm, x1, by, bw, bh, 11.0, rgba(th.c[2], a));
            let lbl = "Start update";
            let lw = text_width(&cx.fonts.bold, 12.0, lbl);
            Self::bold(
                pm,
                cx,
                12.0,
                x1 + bw / 2.0 - lw / 2.0,
                by + 18.0,
                [0, 0, 0],
                a,
                lbl,
            );
            hits.push(Hit {
                x: x1,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateRun,
            });
            let x2 = x1 + bw + 12.0;
            fill_rrect(pm, x2, by, bw, bh, 11.0, rgba([255, 255, 255], 0.08 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                12.0,
                x2 + bw / 2.0,
                by + 18.0,
                th.c[15],
                a,
                "Cancel",
            );
            hits.push(Hit {
                x: x2,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateClose,
            });
            return;
        }
        let status = if d.update_running {
            "Updating system…".to_string()
        } else if d.update_checking {
            "Checking for updates…".to_string()
        } else if !d.update_status.is_empty() {
            d.update_status.clone()
        } else if d.update_count > 0 {
            format!(
                "{} package{} available",
                d.update_count,
                if d.update_count == 1 { "" } else { "s" }
            )
        } else {
            "System is up to date".to_string()
        };
        let status_bad = d.update_status.starts_with("Update failed")
            || d.update_status.starts_with("Check failed");
        let shown_status = elide(&cx.fonts.regular, 13.0, &status, iw - 32.0);
        text_centered(
            pm,
            &cx.fonts.regular,
            13.0,
            mx,
            iy + 52.0,
            if status_bad { th.c[1] } else { th.c[15] },
            a,
            &shown_status,
        );
        let detail = if d.update_running {
            if d.update_progress.is_empty() {
                "Starting pacman -Syu…".to_string()
            } else {
                d.update_progress.clone()
            }
        } else if d.update_count > 0 && !d.update_packages.is_empty() {
            let preview: Vec<&str> = d
                .update_packages
                .iter()
                .take(3)
                .map(|s| s.as_str())
                .collect();
            let mut s = preview.join(", ");
            if d.update_count > preview.len() {
                s.push_str(&format!(" +{} more", d.update_count - preview.len()));
            }
            s
        } else {
            String::new()
        };
        if !detail.is_empty() {
            let shown = elide(&cx.fonts.regular, 11.0, &detail, iw - 32.0);
            text_centered(
                pm,
                &cx.fonts.regular,
                11.0,
                mx,
                iy + 76.0,
                th.c[8],
                a,
                &shown,
            );
        }
        let by = iy + 112.0;
        let bh = 38.0;
        let can_run = d.update_count > 0 && !d.update_running && !d.update_checking;
        if can_run {
            let bw = (iw - 32.0 - 12.0) / 2.0;
            let x1 = ix + 16.0;
            fill_rrect(pm, x1, by, bw, bh, 12.0, rgba(th.c[4], a));
            let lbl = "Update now";
            let lw = text_width(&cx.fonts.bold, 13.0, lbl);
            Self::bold(
                pm,
                cx,
                13.0,
                x1 + bw / 2.0 - lw / 2.0,
                by + 19.0,
                [0, 0, 0],
                a,
                lbl,
            );
            hits.push(Hit {
                x: x1,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateRun,
            });
            let x2 = x1 + bw + 12.0;
            fill_rrect(pm, x2, by, bw, bh, 12.0, rgba([255, 255, 255], 0.08 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                x2 + bw / 2.0,
                by + 19.0,
                th.c[15],
                a,
                "Later",
            );
            hits.push(Hit {
                x: x2,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateClose,
            });
        } else {
            let x1 = ix + 16.0;
            let bw = iw - 32.0;
            fill_rrect(pm, x1, by, bw, bh, 12.0, rgba([255, 255, 255], 0.08 * a));
            text_centered(
                pm,
                &cx.fonts.regular,
                13.0,
                mx,
                by + 19.0,
                th.c[15],
                a,
                "Close",
            );
            hits.push(Hit {
                x: x1,
                y: by,
                w: bw,
                h: bh,
                act: Act::UpdateClose,
            });
        }
    }
}
