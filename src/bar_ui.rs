//! Waybar-inspired persistent top bar (Appearance::Bar and Appearance::Floating).
//!
//! `Bar` is a full-width flat strip; `Floating` uses the same modules and dropdown layout on a
//! floating semi-transparent capsule with rounded ends, a thin periwinkle outline and a raised
//! center clock tab. Left = start button + workspaces + media/lyrics, center = clock, right =
//! tray + system status modules. Expanded island states open as a dropdown panel below the bar
//! (`island::Island::render_bar`), keeping the bar surface static.

use crate::appearance::{self, NOTCH_BG};
use crate::gfx::*;
use crate::island::{Act, Ctx, Hit, St};
use crate::theme::Theme;
use crate::timeinfo::WEEKDAYS_SHORT;
use crate::timer::fmt as fmt_clock;
use crate::ui::{self, TextStyle};
use tiny_skia::*;

/// Where the tray bubble group ends (left edge of the right-hand status modules) and the
/// horizontal centre of each module, used to anchor dropdown panels under their button.
#[derive(Clone, Copy, Debug, Default)]
pub struct BarLayout {
    pub tray_right: f32,
    pub start_x: f32,
    pub clock_x: f32,
    pub media_x: f32,
    pub lyrics_x: f32,
    pub volume_x: f32,
    pub brightness_x: f32,
    pub battery_x: f32,
    pub notif_x: f32,
    pub settings_x: f32,
    pub timer_x: f32,
    pub updates_x: f32,
}

const PAD_X: f32 = 10.0;
const FLOATING_BG: [u8; 3] = [8, 10, 15];
const FLOATING_BLUE: [u8; 3] = [92, 142, 214];
const FLOATING_WHITE: [u8; 3] = [248, 250, 255];
const FLOATING_SUN: [u8; 3] = [184, 168, 240];
const WS_TEXT: TextStyle = TextStyle {
    size: 12.0,
    weight: Weight::Semi,
    tracking: 0.0,
};
const BADGE_TEXT: TextStyle = TextStyle {
    size: 9.5,
    weight: Weight::Bold,
    tracking: 0.0,
};

pub(crate) fn floating_bg(th: &Theme) -> [u8; 3] {
    if th.pywal_enabled() {
        th.c[0]
    } else {
        FLOATING_BG
    }
}

pub(crate) fn floating_accent(th: &Theme) -> [u8; 3] {
    if th.pywal_enabled() {
        th.c[5]
    } else {
        FLOATING_BLUE
    }
}

pub(crate) fn floating_white(th: &Theme) -> [u8; 3] {
    if th.pywal_enabled() {
        th.c[15]
    } else {
        FLOATING_WHITE
    }
}

fn floating_sun(th: &Theme) -> [u8; 3] {
    if th.pywal_enabled() {
        th.c[3]
    } else {
        FLOATING_SUN
    }
}

fn module_bg(
    pm: &mut Pixmap,
    x: f32,
    w: f32,
    cy: f32,
    active: bool,
    hovered: bool,
    th: &Theme,
    mix: f32,
) {
    if active {
        let accent = mix_col(th.c[5], floating_accent(th), mix);
        fill_rrect(
            pm,
            x,
            cy - 12.0,
            w,
            24.0,
            8.0,
            rgba(accent, 0.20 + 0.04 * mix),
        );
    } else if hovered {
        fill_rrect(pm, x, cy - 12.0, w, 24.0, 8.0, rgba([255, 255, 255], 0.07));
    }
}

pub(crate) fn mix_col(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

fn fg(active: bool, th: &Theme, mix: f32) -> [u8; 3] {
    let plain = if active { th.c[5] } else { th.c[15] };
    let floating = if active {
        floating_white(th)
    } else {
        mix_col(th.c[15], floating_white(th), 0.65)
    };
    mix_col(plain, floating, mix)
}

/// Start menu glyph: four small rounded squares (a compact Windows-like grid).
fn start_icon(pm: &mut Pixmap, cx: f32, cy: f32, c: Color) {
    let s = 6.0;
    let g = 3.0;
    let x0 = cx - (s * 2.0 + g) / 2.0;
    let y0 = cy - (s * 2.0 + g) / 2.0;
    for (dx, dy) in [(0.0, 0.0), (s + g, 0.0), (0.0, s + g), (s + g, s + g)] {
        fill_rrect(pm, x0 + dx, y0 + dy, s, s, 1.7, c);
    }
}

/// Settings gear icon: ring with a hub and eight rounded teeth.
fn gear_icon(pm: &mut Pixmap, cx: f32, cy: f32, c: Color) {
    let r = 7.6;
    crate::island::arc_stroke(pm, cx, cy, r * 0.58, 0.0, 360.0, r * 0.42, c);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::PI / 4.0;
        let (sn, cs) = a.sin_cos();
        line(
            pm,
            cx + cs * r * 0.68,
            cy + sn * r * 0.68,
            cx + cs * r * 1.06,
            cy + sn * r * 1.06,
            r * 0.36,
            c,
        );
    }
}

pub(crate) fn battery_icon(
    pm: &mut Pixmap,
    cx: f32,
    cy: f32,
    pct: u32,
    charging: bool,
    th: &Theme,
) {
    let col = if charging { th.c[2] } else { th.c[15] };
    let (x, y, w, h) = (cx - 9.0, cy - 5.0, 16.0, 10.0);
    stroke_rrect(pm, x, y, w, h, 2.5, 1.3, rgba(col, 0.65));
    fill_rrect(pm, x + w + 1.0, cy - 2.0, 2.0, 4.0, 1.0, rgba(col, 0.65));
    let fill = ((w - 4.0) * (pct.min(100) as f32 / 100.0)).max(0.0);
    if fill > 0.0 {
        fill_rrect(pm, x + 2.0, y + 2.0, fill, h - 4.0, 1.0, rgba(col, 0.95));
    }
    if charging {
        // small bolt in the middle
        line(
            pm,
            cx + 1.0,
            cy - 3.0,
            cx - 1.5,
            cy + 0.3,
            1.4,
            rgba(th.c[0], 1.0),
        );
        line(
            pm,
            cx - 1.5,
            cy + 0.3,
            cx + 1.5,
            cy - 0.3,
            1.4,
            rgba(th.c[0], 1.0),
        );
        line(
            pm,
            cx + 1.5,
            cy - 0.3,
            cx - 0.5,
            cy + 3.0,
            1.4,
            rgba(th.c[0], 1.0),
        );
    }
}

fn clock_small(pm: &mut Pixmap, cx: f32, cy: f32, c: Color) {
    crate::island::arc_stroke(pm, cx, cy, 6.0, 0.0, 360.0, 1.5, c);
    line(pm, cx, cy, cx, cy - 3.4, 1.4, c);
    line(pm, cx, cy, cx + 2.6, cy + 0.6, 1.4, c);
}

fn up_arrow(pm: &mut Pixmap, cx: f32, cy: f32, c: Color) {
    line(pm, cx, cy + 4.0, cx, cy - 4.0, 1.6, c);
    line(pm, cx - 3.4, cy - 0.8, cx, cy - 4.4, 1.6, c);
    line(pm, cx + 3.4, cy - 0.8, cx, cy - 4.4, 1.6, c);
}

/// Small lyrics glyph: three short text lines.
fn lyrics_icon(pm: &mut Pixmap, cx: f32, cy: f32, c: Color) {
    line(pm, cx - 5.0, cy - 3.5, cx + 5.0, cy - 3.5, 1.7, c);
    line(pm, cx - 5.0, cy, cx + 2.0, cy, 1.7, c);
    line(pm, cx - 5.0, cy + 3.5, cx - 1.0, cy + 3.5, 1.7, c);
}

pub fn draw_bar(
    pm: &mut Pixmap,
    cx: &Ctx,
    surf_w: f32,
    state: St,
    controls_from_brightness: bool,
    bar_floating: f32,
    chrome: bool,
    lyrics_anim: (f32, f32, &str),
    ws_anim: (i32, i32, f32),
    hits: &mut Vec<Hit>,
) -> BarLayout {
    let th = cx.theme;
    let bar_h = cx.cfg.bar_height.clamp(28.0, 56.0);
    let cy = bar_h / 2.0;
    let center = surf_w / 2.0;
    let labels = cx.cfg.bar_labels;
    let mut layout = BarLayout {
        tray_right: center,
        start_x: center,
        clock_x: center,
        media_x: center,
        lyrics_x: center,
        volume_x: center,
        brightness_x: center,
        battery_x: center,
        notif_x: center,
        settings_x: center,
        timer_x: center,
        updates_x: center,
    };
    let clock = if cx.cfg.clock_date {
        format!(
            "{} {}  {}",
            WEEKDAYS_SHORT[(cx.now.wday as usize) % 7],
            cx.now.date_string(),
            cx.now.time_string()
        )
    } else {
        cx.now.time_string()
    };
    let cw = ui::width(cx.fonts, &ui::BAR_CLOCK, &clock);
    let fmix = bar_floating.clamp(0.0, 1.0);
    let edge_pad = PAD_X + appearance::floating_margin(bar_h) * fmix;

    // Floating Bar: translucent silhouette with the center clock tab (outline drawn last).
    // Flat Top Bar keeps its opaque edge-to-edge strip; between them the silhouette and colors
    // interpolate smoothly.
    let shape = if fmix > 0.0005 {
        appearance::floating_shape_blend(
            surf_w,
            bar_h,
            if cx.cfg.bar_clock { cw } else { 0.0 },
            fmix,
        )
    } else {
        None
    };
    if chrome {
        if let Some(s) = &shape {
            let mut paint = Paint::default();
            let fill = mix_col(NOTCH_BG, floating_bg(th), fmix);
            paint.set_color(rgba(fill, 1.0));
            paint.anti_alias = true;
            pm.fill_path(&s.fill, &paint, FillRule::Winding, tf(), None);
        } else {
            fill_rrect(pm, 0.0, 0.0, surf_w, bar_h, 0.0, rgba(NOTCH_BG, 1.0));
        }
    }

    // ---------------- right: updates, timer, volume, battery, bell, settings ----------------
    let mut rx = surf_w - edge_pad;

    // settings (sliders) icon
    if cx.cfg.bar_settings {
        let w = 28.0;
        rx -= w;
        let active = state == St::Settings;
        let hovered = cx.hover == Some(Act::BarSettings);
        module_bg(pm, rx, w, cy, active, hovered, th, fmix);
        gear_icon(pm, rx + w / 2.0, cy, rgba(fg(active, th, fmix), 1.0));
        layout.settings_x = rx + w / 2.0;
        hits.push(Hit {
            x: rx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::BarSettings,
        });
        rx -= 2.0;
    }

    // notifications bell + badge
    if cx.cfg.bar_notifications {
        let w = 30.0;
        rx -= w;
        let active = state == St::BarNotifs;
        let hovered = cx.hover == Some(Act::BarNotif);
        module_bg(pm, rx, w, cy, active, hovered, th, fmix);
        bell(
            pm,
            rx + w / 2.0 - if cx.notifs.is_empty() { 0.0 } else { 2.0 },
            cy - 0.5,
            0.9,
            rgba(fg(active, th, fmix), 1.0),
        );
        let n = cx.notifs.len();
        if n > 0 {
            let label = if n > 9 {
                "9+".to_string()
            } else {
                n.to_string()
            };
            let tw = ui::width(cx.fonts, &BADGE_TEXT, &label);
            let bw = tw + 8.0;
            let bx = rx + w - bw - 3.0;
            fill_rrect(pm, bx, cy - 11.0, bw, 12.0, 6.0, rgba(th.c[1], 1.0));
            ui::centered(
                pm,
                cx.fonts,
                &BADGE_TEXT,
                bx + bw / 2.0,
                cy - 5.0,
                [255, 255, 255],
                1.0,
                &label,
            );
        }
        layout.notif_x = rx + w / 2.0;
        hits.push(Hit {
            x: rx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::BarNotif,
        });
        rx -= 2.0;
    }

    // battery
    if cx.cfg.bar_battery {
        if let Some(b) = cx.batt {
            let pct = format!("{}%", b.pct);
            let tw = if labels {
                ui::width(cx.fonts, &ui::BAR_LABEL, &pct)
            } else {
                0.0
            };
            let w = 6.0 + 20.0 + if labels { 5.0 + tw } else { 0.0 } + 6.0;
            rx -= w;
            let active = state == St::BarBattery;
            let hovered = cx.hover == Some(Act::BarBattery);
            module_bg(pm, rx, w, cy, active, hovered, th, fmix);
            battery_icon(pm, rx + 6.0 + 10.0, cy, b.pct, b.charging, th);
            if labels {
                ui::draw(
                    pm,
                    cx.fonts,
                    &ui::BAR_LABEL,
                    rx + 6.0 + 20.0 + 5.0,
                    cy,
                    fg(active, th, fmix),
                    1.0,
                    &pct,
                );
            }
            layout.battery_x = rx + w / 2.0;
            hits.push(Hit {
                x: rx,
                y: 0.0,
                w,
                h: bar_h,
                act: Act::BarBattery,
            });
            rx -= 2.0;
        }
    }

    // volume
    if cx.cfg.bar_volume {
        let v = cx.vol.clamp(0.0, 1.0);
        let pct = format!("{}%", (v * 100.0).round() as i32);
        let tw = if labels {
            ui::width(cx.fonts, &ui::BAR_LABEL, &pct)
        } else {
            0.0
        };
        let w = 6.0 + 20.0 + if labels { 5.0 + tw } else { 0.0 } + 6.0;
        rx -= w;
        let active = state == St::BarVolume && !controls_from_brightness;
        let hovered = cx.hover == Some(Act::BarVolume);
        module_bg(pm, rx, w, cy, active, hovered, th, fmix);
        let col = fg(active, th, fmix);
        crate::island::draw_speaker(pm, rx + 6.0 + 10.0, cy, v, cx.muted, rgba(col, 1.0));
        if labels {
            ui::draw(
                pm,
                cx.fonts,
                &ui::BAR_LABEL,
                rx + 6.0 + 20.0 + 5.0,
                cy,
                col,
                1.0,
                &pct,
            );
        }
        layout.volume_x = rx + w / 2.0;
        hits.push(Hit {
            x: rx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::BarVolume,
        });
        rx -= 2.0;
    }

    // brightness
    if cx.cfg.bar_brightness {
        let bright = cx.bright;
        let enabled = bright >= 0.0;
        let bv = if enabled { bright.clamp(0.0, 1.0) } else { 0.0 };
        let pct = if enabled {
            format!("{}%", (bv * 100.0).round() as i32)
        } else {
            "—".to_string()
        };
        let tw = if labels {
            ui::width(cx.fonts, &ui::BAR_LABEL, &pct)
        } else {
            0.0
        };
        let w = 6.0 + 20.0 + if labels { 5.0 + tw } else { 0.0 } + 6.0;
        rx -= w;
        let active = state == St::BarVolume && controls_from_brightness;
        let hovered = cx.hover == Some(Act::BarBrightness);
        module_bg(pm, rx, w, cy, active, hovered, th, fmix);
        let col = if enabled {
            fg(active, th, fmix)
        } else {
            th.c[8]
        };
        let plain_sun = if active {
            th.c[5]
        } else if enabled {
            th.c[3]
        } else {
            th.c[8]
        };
        let float_sun = if !enabled {
            th.c[8]
        } else if active {
            floating_white(th)
        } else {
            floating_sun(th)
        };
        let sun_col = mix_col(plain_sun, float_sun, fmix);
        crate::island::draw_sun(pm, rx + 6.0 + 10.0, cy, bv, rgba(sun_col, 1.0));
        if labels {
            ui::draw(
                pm,
                cx.fonts,
                &ui::BAR_LABEL,
                rx + 6.0 + 20.0 + 5.0,
                cy,
                col,
                1.0,
                &pct,
            );
        }
        layout.brightness_x = rx + w / 2.0;
        hits.push(Hit {
            x: rx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::BarBrightness,
        });
        rx -= 2.0;
    }

    // active timer
    if cx.timer.has_session() && !matches!(state, St::TimerSetup | St::TimerExpanded) {
        let label = fmt_clock(cx.timer_rem);
        let tw = ui::width(cx.fonts, &ui::BAR_LABEL, &label);
        let w = 6.0 + 14.0 + 5.0 + tw + 6.0;
        rx -= w;
        let hovered = cx.hover == Some(Act::TimerExpand);
        module_bg(pm, rx, w, cy, false, hovered, th, fmix);
        let col = if cx.timer.running { th.c[3] } else { th.c[8] };
        clock_small(pm, rx + 6.0 + 7.0, cy, rgba(col, 1.0));
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_LABEL,
            rx + 6.0 + 14.0 + 5.0,
            cy,
            col,
            1.0,
            &label,
        );
        layout.timer_x = rx + w / 2.0;
        hits.push(Hit {
            x: rx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::TimerExpand,
        });
        rx -= 2.0;
    }

    // updates badge
    if cx.cfg.update_bubble && cx.dash.update_count > 0 {
        let label = cx.dash.update_count.to_string();
        let tw = ui::width(cx.fonts, &ui::BAR_LABEL, &label);
        let w = 6.0 + 12.0 + 4.0 + tw + 6.0;
        rx -= w;
        let active = state == St::Updates;
        let hovered = cx.hover == Some(Act::BarUpdates);
        module_bg(pm, rx, w, cy, active, hovered, th, fmix);
        let float_updates = if active {
            floating_white(th)
        } else {
            mix_col(th.c[15], floating_white(th), 0.65)
        };
        let col = mix_col(if active { th.c[5] } else { th.c[3] }, float_updates, fmix);
        up_arrow(pm, rx + 6.0 + 6.0, cy, rgba(col, 1.0));
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_LABEL,
            rx + 6.0 + 12.0 + 4.0,
            cy,
            fg(active, th, fmix),
            1.0,
            &label,
        );
        layout.updates_x = rx + w / 2.0;
        hits.push(Hit {
            x: rx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::BarUpdates,
        });
        rx -= 2.0;
    }

    layout.tray_right = rx - 4.0;

    // ---------------- left: start menu + workspaces ----------------
    // Persistent workspaces toggle: the bar always shows 1..N pills (union with any real
    // workspaces from Hyprland) so the fixed set can be clicked even before Hyprland creates one.
    let mut ws_ids: Vec<i32> = if cx.cfg.bar_workspaces {
        cx.ws_ids.to_vec()
    } else {
        Vec::new()
    };
    if cx.cfg.bar_workspaces && cx.cfg.bar_ws_persistent {
        let n = cx.cfg.bar_ws_count.clamp(1, 10) as i32;
        for id in 1..=n {
            if !ws_ids.contains(&id) {
                ws_ids.push(id);
            }
        }
        ws_ids.sort_unstable();
    }

    let mut x = edge_pad;
    if cx.cfg.bar_start {
        let bw = 28.0;
        let active = state == St::AppLauncher;
        let hovered = cx.hover == Some(Act::BarStart);
        module_bg(pm, x, bw, cy, active, hovered, th, fmix);
        start_icon(pm, x + bw / 2.0, cy, rgba(fg(active, th, fmix), 1.0));
        layout.start_x = x + bw / 2.0;
        hits.push(Hit {
            x,
            y: 0.0,
            w: bw,
            h: bar_h,
            act: Act::BarStart,
        });
        x += bw + 6.0;
        // separator if anything follows on the left (workspaces)
        if cx.cfg.bar_workspaces && !ws_ids.is_empty() {
            fill_rrect(pm, x, cy - 7.0, 1.0, 14.0, 0.5, rgba([255, 255, 255], 0.10));
            x += 9.0;
        }
    }
    if cx.cfg.bar_workspaces {
        let mut rects: Vec<(i32, f32, f32)> = Vec::with_capacity(ws_ids.len());
        for id in ws_ids.iter().copied() {
            let label = id.to_string();
            let tw = ui::width(cx.fonts, &WS_TEXT, &label);
            let w = (tw + 14.0).max(24.0);
            let active = id == cx.ws_active;
            let hovered = cx.hover == Some(Act::BarWorkspace(id));
            if !active && hovered {
                let wash = 0.09 + 0.01 * fmix;
                fill_rrect(pm, x, cy - 11.0, w, 22.0, 7.0, rgba([255, 255, 255], wash));
            }
            rects.push((id, x, w));
            x += w + 4.0;
        }
        // Animated active-workspace pill: slides and stretches between pills (260 ms OutQuint),
        // with label colours cross-fading; a brand-new workspace pops in from 0.65 scale.
        let (prev_id, cur_id, t) = ws_anim;
        let t = t.clamp(0.0, 1.0);
        let cur = rects.iter().find(|(id, _, _)| *id == cur_id).copied();
        let prev = if prev_id != cur_id {
            rects.iter().find(|(id, _, _)| *id == prev_id).copied()
        } else {
            None
        };
        if let Some((_, cxp, cw)) = cur {
            let (ix, iw, ih, ia) = if let Some((_, pxp, pw)) = prev.filter(|_| t < 0.999) {
                let bump = (t * std::f32::consts::PI).sin();
                (
                    pxp + (cxp - pxp) * t,
                    pw + (cw - pw) * t + 2.0 * bump,
                    22.0 + 2.5 * bump,
                    1.0,
                )
            } else if prev.is_none() && t < 0.999 {
                let sc = 0.65 + 0.35 * t;
                (cxp + cw * (1.0 - sc) / 2.0, cw * sc, 22.0, t)
            } else {
                (cxp, cw, 22.0, 1.0)
            };
            let pill_col = mix_col(th.c[5], floating_accent(th), fmix);
            let pill_a = 0.95 + (0.92 - 0.95) * fmix;
            fill_rrect(
                pm,
                ix,
                cy - ih / 2.0,
                iw,
                ih,
                7.0,
                rgba(pill_col, pill_a * ia),
            );
        }
        for (id, px, w) in &rects {
            let active = *id == cur_id;
            let was = prev_id != cur_id && *id == prev_id;
            let hovered = cx.hover == Some(Act::BarWorkspace(*id));
            let plain_dim = if hovered { th.c[15] } else { th.c[8] };
            let float_dim = if hovered {
                floating_white(th)
            } else {
                mix_col(
                    mix_col(th.c[15], floating_white(th), 0.65),
                    floating_white(th),
                    0.35,
                )
            };
            let dim = mix_col(plain_dim, float_dim, fmix);
            let active_col = mix_col(th.c[0], floating_white(th), fmix);
            let col = if active {
                if prev.is_some() && t < 0.999 {
                    mix_col(dim, active_col, t)
                } else {
                    active_col
                }
            } else if was && t < 0.999 {
                mix_col(active_col, dim, t)
            } else {
                dim
            };
            ui::centered(
                pm,
                cx.fonts,
                &WS_TEXT,
                *px + w / 2.0,
                cy,
                col,
                1.0,
                &id.to_string(),
            );
            hits.push(Hit {
                x: *px,
                y: 0.0,
                w: *w,
                h: bar_h,
                act: Act::BarWorkspace(*id),
            });
        }
        if !ws_ids.is_empty() {
            x += 3.0;
            fill_rrect(pm, x, cy - 7.0, 1.0, 14.0, 0.5, rgba([255, 255, 255], 0.10));
            x += 9.0;
        }
    }

    // ---------------- centre: clock ----------------
    let clock_pw = cw + 22.0;
    let clock_x = surf_w / 2.0 - clock_pw / 2.0;
    let (clock_left, clock_right, clock_hit_x, clock_hit_w) = if !cx.cfg.bar_clock {
        (
            (surf_w - 280.0).max(surf_w / 2.0),
            clock_x + clock_pw,
            clock_x,
            clock_pw,
        )
    } else {
        let (_, half) = appearance::floating_center_halves(bar_h, cw);
        let plain_left = clock_x - 12.0;
        let plain_right = clock_x + clock_pw;
        let float_left = (center - half - 12.0).min(plain_left);
        let float_right = (center + half + 12.0).max(plain_right);
        let float_hit_x = center - half;
        let float_hit_w = half * 2.0;
        (
            plain_left + (float_left - plain_left) * fmix,
            plain_right + (float_right - plain_right) * fmix,
            clock_x + (float_hit_x - clock_x) * fmix,
            clock_pw + (float_hit_w - clock_pw) * fmix,
        )
    };
    if cx.cfg.bar_clock {
        let active = state == St::OmniCalendar;
        let hovered = cx.hover == Some(Act::BarCalendar);
        module_bg(pm, clock_x, clock_pw, cy, active, hovered, th, fmix);
        ui::centered(
            pm,
            cx.fonts,
            &ui::BAR_CLOCK,
            surf_w / 2.0,
            cy,
            fg(active, th, fmix),
            1.0,
            &clock,
        );
        layout.clock_x = center;
        hits.push(Hit {
            x: clock_hit_x,
            y: 0.0,
            w: clock_hit_w,
            h: bar_h,
            act: Act::BarCalendar,
        });
    }

    // ---------------- media pill + lyrics ----------------
    // Normal layout: the media pill sits after the workspace pills on the left, the lyric pill
    // follows it; both elide into the room left of the centre clock. With more than five
    // workspace pills the left span gets cramped, so the lyric pill moves to the free span on
    // the right of the clock (between the clock and the right status cluster / tray) while the
    // media pill keeps the left span. The clock itself never moves.
    let tray_n = cx.tray.items.len();
    let tray_w = if tray_n == 0 {
        0.0
    } else {
        tray_n as f32 * 40.0
    };
    let right_bound = layout.tray_right - tray_w - 8.0;
    let split_media_lyrics = cx.cfg.bar_workspaces && ws_ids.len() > 5;

    let (lyr_y, lyr_a, prev_raw) = lyrics_anim;
    let media_on = cx.cfg.bar_media && cx.music.is_some();
    let lyrics_on =
        cx.cfg.bar_lyrics && cx.cfg.islands.lyrics && cx.music.is_some() && cx.lyrics.available();
    let gap = 4.0;
    let media_overhead = 6.0 + 18.0 + 7.0 + 7.0 + 27.0 + 6.0;
    let lyr_overhead = 6.0 + 12.0 + 6.0 + 7.0;

    let mut title_text = String::new();
    let mut media_w = 0.0;
    if media_on {
        let m = cx.music.unwrap();
        let title = if m.title.trim().is_empty() {
            "Unknown Track".to_string()
        } else {
            m.title.clone()
        };
        let mut max_title = (clock_left - x - media_overhead).clamp(24.0, 150.0);
        if lyrics_on && !split_media_lyrics {
            // Top Bar prioritises the current lyric line over a very long track title.
            max_title = max_title.min(110.0);
        }
        title_text = ui::elide_to(cx.fonts, &ui::BAR_MEDIA, &title, max_title);
        let tw = ui::width(cx.fonts, &ui::BAR_MEDIA, &title_text);
        media_w = media_overhead + tw;
    }

    let mut lyric_text = String::new();
    let mut lyric_prev_text = String::new();
    let mut lyrics_w = 0.0;
    let mut lx = x + media_w + gap;
    if lyrics_on {
        let raw = if !cx.lyrics.line.trim().is_empty() {
            cx.lyrics.line.trim().to_string()
        } else if cx.lyrics.loading {
            "Searching lyrics…".to_string()
        } else {
            "Lyrics".to_string()
        };
        let max_line = if split_media_lyrics {
            let span_l = clock_right + 10.0;
            (right_bound - span_l - 4.0 - lyr_overhead).clamp(30.0, 520.0)
        } else {
            let lx0 = x + media_w + gap;
            (clock_left - lx0 - lyr_overhead - 8.0).clamp(30.0, 520.0)
        };
        lyric_text = ui::elide_to(cx.fonts, &ui::BAR_MEDIA, &raw, max_line);
        lyric_prev_text = if prev_raw.trim().is_empty() {
            String::new()
        } else {
            ui::elide_to(cx.fonts, &ui::BAR_MEDIA, prev_raw.trim(), max_line)
        };
        let tw = ui::width(cx.fonts, &ui::BAR_MEDIA, &lyric_text).max(ui::width(
            cx.fonts,
            &ui::BAR_MEDIA,
            &lyric_prev_text,
        ));
        lyrics_w = lyr_overhead + tw;
        if split_media_lyrics {
            let span_l = clock_right + 10.0;
            lx = span_l + ((right_bound - span_l - lyrics_w) / 2.0).max(0.0);
        }
    }

    if media_w > 0.0 {
        let m = cx.music.unwrap();
        let tw = ui::width(cx.fonts, &ui::BAR_MEDIA, &title_text);
        let active = matches!(state, St::MusicExpanded | St::OmniExpanded);
        let hovered = cx.hover == Some(Act::BarMedia);
        module_bg(pm, x, media_w, cy, active, hovered, th, fmix);
        crate::island::draw_art(pm, cx.art, x + 6.0, cy - 9.0, 18.0, 5.0, 1.0, th.c[8]);
        let tx = x + 6.0 + 18.0 + 7.0;
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_MEDIA,
            tx,
            cy,
            fg(active, th, fmix),
            1.0,
            &title_text,
        );
        let bx = tx + tw + 7.0 + 13.5;
        crate::island::draw_visualizer(
            pm,
            bx,
            cy,
            cx.vis_phase,
            if m.playing { 1.0 } else { 0.0 },
            true,
            1.0,
            mix_col(th.c[5], floating_accent(th), fmix),
            mix_col(th.c[8], mix_col(th.c[15], floating_white(th), 0.65), fmix),
            16.0,
        );
        hits.push(Hit {
            x,
            y: 0.0,
            w: media_w,
            h: bar_h,
            act: Act::BarMedia,
        });
        layout.media_x = x + media_w / 2.0;
        layout.lyrics_x = layout.media_x;
    }
    if lyrics_w > 0.0 {
        let active = matches!(state, St::MusicExpanded | St::OmniExpanded);
        let hovered = cx.hover == Some(Act::BarLyrics);
        module_bg(pm, lx, lyrics_w, cy, active, hovered, th, fmix);
        let empty_line = cx.lyrics.line.trim().is_empty();
        let icon_col = if empty_line { th.c[8] } else { th.c[5] };
        lyrics_icon(pm, lx + 6.0 + 6.0, cy, rgba(icon_col, 1.0));
        let text_x = lx + 6.0 + 12.0 + 6.0;
        let cur_col = if empty_line {
            th.c[8]
        } else {
            fg(active, th, fmix)
        };
        // Same line-change motion as the Classic Lyrics pill: the previous line slides up 22 px
        // while fading out, and the new line rises into place from below (260 ms y, 220 ms alpha,
        // both OutCubic via the island's shared `lyr_y` / `lyr_a` tweens).
        let la = lyr_a.clamp(0.0, 1.0);
        let prev_a = (1.0 - la).clamp(0.0, 1.0);
        if !lyric_prev_text.is_empty() && prev_a > 0.01 {
            ui::draw(
                pm,
                cx.fonts,
                &ui::BAR_MEDIA,
                text_x,
                cy - 22.0 * lyr_y,
                cur_col,
                prev_a,
                &lyric_prev_text,
            );
        }
        if la > 0.01 {
            ui::draw(
                pm,
                cx.fonts,
                &ui::BAR_MEDIA,
                text_x,
                cy + 22.0 * (1.0 - lyr_y),
                cur_col,
                la,
                &lyric_text,
            );
        }
        hits.push(Hit {
            x: lx,
            y: 0.0,
            w: lyrics_w,
            h: bar_h,
            act: Act::BarLyrics,
        });
        layout.lyrics_x = lx + lyrics_w / 2.0;
    }

    // Floating Bar outline: soft glow + crisp light-periwinkle rim around the silhouette and its
    // curved center-tab seams, painted last so no module covers it.
    if let Some(s) = shape.as_ref().filter(|_| chrome) {
        let border = mix_col(floating_accent(th), floating_white(th), 0.42);
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(rgba(border, 0.16 * fmix));
        let glow = Stroke {
            width: 3.2,
            ..Stroke::default()
        };
        pm.stroke_path(&s.fill, &paint, &glow, tf(), None);
        paint.set_color(rgba(border, 0.72 * fmix));
        let line = Stroke {
            width: 1.4,
            ..Stroke::default()
        };
        pm.stroke_path(&s.fill, &paint, &line, tf(), None);
        if let Some(seams) = &s.seams {
            paint.set_color(rgba(border, 0.62 * fmix));
            let seam = Stroke {
                width: 1.2,
                ..Stroke::default()
            };
            pm.stroke_path(seams, &paint, &seam, tf(), None);
        }
    }

    layout
}
