//! Waybar-inspired persistent top bar (Appearance::Bar).
//!
//! One full-width strip anchored to the top edge: workspaces + media on the left, the clock in
//! the centre, tray + system status modules on the right. Expanded island states open as a
//! centred dropdown panel below the bar (`island::Island::render_bar`), keeping the 400 ms
//! OutQuint panel/content motion contract; the bar itself is static.

use crate::appearance::NOTCH_BG;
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
    pub agent_x: f32,
    pub updates_x: f32,
}

const PAD_X: f32 = 10.0;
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

fn module_bg(pm: &mut Pixmap, x: f32, w: f32, cy: f32, active: bool, hovered: bool, th: &Theme) {
    if active {
        fill_rrect(pm, x, cy - 12.0, w, 24.0, 8.0, rgba(th.c[5], 0.20));
    } else if hovered {
        fill_rrect(pm, x, cy - 12.0, w, 24.0, 8.0, rgba([255, 255, 255], 0.07));
    }
}

fn mix_col(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

fn fg(active: bool, th: &Theme) -> [u8; 3] {
    if active {
        th.c[5]
    } else {
        th.c[15]
    }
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

pub(crate) fn battery_icon(pm: &mut Pixmap, cx: f32, cy: f32, pct: u32, charging: bool, th: &Theme) {
    let col = if charging { th.c[2] } else { th.c[15] };
    let (x, y, w, h) = (cx - 9.0, cy - 5.0, 16.0, 10.0);
    stroke_rrect(
        pm,
        x,
        y,
        w,
        h,
        2.5,
        1.3,
        rgba(col, 0.65),
    );
    fill_rrect(pm, x + w + 1.0, cy - 2.0, 2.0, 4.0, 1.0, rgba(col, 0.65));
    let fill = ((w - 4.0) * (pct.min(100) as f32 / 100.0)).max(0.0);
    if fill > 0.0 {
        fill_rrect(pm, x + 2.0, y + 2.0, fill, h - 4.0, 1.0, rgba(col, 0.95));
    }
    if charging {
        // small bolt in the middle
        line(pm, cx + 1.0, cy - 3.0, cx - 1.5, cy + 0.3, 1.4, rgba(th.c[0], 1.0));
        line(pm, cx - 1.5, cy + 0.3, cx + 1.5, cy - 0.3, 1.4, rgba(th.c[0], 1.0));
        line(pm, cx + 1.5, cy - 0.3, cx - 0.5, cy + 3.0, 1.4, rgba(th.c[0], 1.0));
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

fn agent_icon(pm: &mut Pixmap, cx: &Ctx, mx: f32, cy: f32, th: &Theme) {
    let col = crate::agent_ui::status_color(cx.agent.status, th);
    crate::island::arc_stroke(pm, mx, cy, 8.0, 0.0, 360.0, 1.8, rgba(col, 0.35));
    if cx.agent.status.busy() {
        let start = (cx.vis_phase * 220.0) % 360.0;
        crate::island::arc_stroke(pm, mx, cy, 8.0, start, start + 250.0, 2.0, rgba(col, 1.0));
    } else {
        crate::island::arc_stroke(pm, mx, cy, 8.0, 0.0, 360.0, 2.0, rgba(col, 0.9));
    }
    fill_circle(pm, mx, cy, 3.0, rgba(col, 1.0));
    if cx.agent.approval.is_some() || (cx.agent.unread && !cx.agent.status.busy()) {
        let dot = if cx.agent.approval.is_some() {
            th.c[1]
        } else {
            th.c[6]
        };
        fill_circle(pm, mx + 6.5, cy - 6.5, 3.2, rgba(dot, 1.0));
    }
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
        agent_x: center,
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
    let clock_left = if cx.cfg.bar_clock {
        surf_w / 2.0 - cw / 2.0 - 12.0
    } else {
        (surf_w - 280.0).max(surf_w / 2.0)
    };

    // Persistent strip background (no bottom hairline: attached notch popups blend into the bar).
    fill_rrect(pm, 0.0, 0.0, surf_w, bar_h, 0.0, rgba(NOTCH_BG, 1.0));

    // ---------------- left: start menu + workspaces + media ----------------
    let mut x = PAD_X;
    if cx.cfg.bar_start {
        let bw = 28.0;
        let active = state == St::AppLauncher;
        let hovered = cx.hover == Some(Act::BarStart);
        module_bg(pm, x, bw, cy, active, hovered, th);
        start_icon(
            pm,
            x + bw / 2.0,
            cy,
            rgba(fg(active, th), 1.0),
        );
        layout.start_x = x + bw / 2.0;
        hits.push(Hit {
            x,
            y: 0.0,
            w: bw,
            h: bar_h,
            act: Act::BarStart,
        });
        x += bw + 6.0;
        // separator only when something follows it in the left cluster
        let has_ws = cx.cfg.bar_workspaces && !cx.ws_ids.is_empty();
        let has_media = cx.cfg.bar_media;
        if has_ws || has_media {
            fill_rrect(pm, x, cy - 7.0, 1.0, 14.0, 0.5, rgba([255, 255, 255], 0.10));
            x += 9.0;
        }
    }
    if cx.cfg.bar_workspaces {
        let mut rects: Vec<(i32, f32, f32)> = Vec::with_capacity(cx.ws_ids.len());
        for id in cx.ws_ids.iter().copied() {
            let label = id.to_string();
            let tw = ui::width(cx.fonts, &WS_TEXT, &label);
            let w = (tw + 14.0).max(24.0);
            let active = id == cx.ws_active;
            let hovered = cx.hover == Some(Act::BarWorkspace(id));
            if !active && hovered {
                fill_rrect(pm, x, cy - 11.0, w, 22.0, 7.0, rgba([255, 255, 255], 0.09));
            }
            rects.push((id, x, w));
            x += w + 4.0;
        }
        // Animated active-workspace pill: slides and stretches between pills (260 ms OutQuint),
        // with label colours cross-fading; a brand-new workspace pops in from 0.65 scale.
        let (prev_id, cur_id, t) = ws_anim;
        let t = t.clamp(0.0, 1.0);
        let cur = rects
            .iter()
            .find(|(id, _, _)| *id == cur_id)
            .copied();
        let prev = if prev_id != cur_id {
            rects
                .iter()
                .find(|(id, _, _)| *id == prev_id)
                .copied()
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
            fill_rrect(pm, ix, cy - ih / 2.0, iw, ih, 7.0, rgba(th.c[5], 0.95 * ia));
        }
        for (id, px, w) in &rects {
            let active = *id == cur_id;
            let was = prev_id != cur_id && *id == prev_id;
            let hovered = cx.hover == Some(Act::BarWorkspace(*id));
            let dim = if hovered { th.c[15] } else { th.c[8] };
            let col = if active {
                if prev.is_some() && t < 0.999 {
                    mix_col(dim, th.c[0], t)
                } else {
                    th.c[0]
                }
            } else if was && t < 0.999 {
                mix_col(th.c[0], dim, t)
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
        if !cx.ws_ids.is_empty() {
            x += 3.0;
            fill_rrect(pm, x, cy - 7.0, 1.0, 14.0, 0.5, rgba([255, 255, 255], 0.10));
            x += 9.0;
        }
    }
    let lyrics_vis = cx.cfg.bar_lyrics
        && cx.cfg.islands.lyrics
        && cx.music.is_some()
        && cx.lyrics.available();
    let mut media_drawn = false;
    if cx.cfg.bar_media {
    if let Some(m) = cx.music {
        let title = if m.title.trim().is_empty() {
            "Unknown Track".to_string()
        } else {
            m.title.clone()
        };
        // Leave the centre clock clear on narrow outputs: the title elides down to fit (and
        // keeps some room for the lyrics module when it is shown).
        let overhead = 6.0 + 18.0 + 7.0 + 7.0 + 27.0 + 6.0;
        let mut max_title = (clock_left - x - overhead).clamp(24.0, 150.0);
        if lyrics_vis {
            // Top Bar prioritises the current lyric line over a very long track title.
            max_title = max_title.min(120.0);
        }
        let t = ui::elide_to(cx.fonts, &ui::BAR_MEDIA, &title, max_title);
        let tw = ui::width(cx.fonts, &ui::BAR_MEDIA, &t);
        let w = 6.0 + 18.0 + 7.0 + tw + 7.0 + 27.0 + 6.0;
        let active = matches!(state, St::MusicExpanded | St::OmniExpanded);
        let hovered = cx.hover == Some(Act::BarMedia);
        module_bg(pm, x, w, cy, active, hovered, th);
        crate::island::draw_art(pm, cx.art, x + 6.0, cy - 9.0, 18.0, 5.0, 1.0, th.c[8]);
        let tx = x + 6.0 + 18.0 + 7.0;
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_MEDIA,
            tx,
            cy,
            fg(active, th),
            1.0,
            &t,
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
            th.c[5],
            th.c[8],
            16.0,
        );
        hits.push(Hit {
            x,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::BarMedia,
        });
        layout.media_x = x + w / 2.0;
        layout.lyrics_x = layout.media_x;
        x += w;
        media_drawn = true;
    }
    }
    if lyrics_vis {
        // Lyrics module: the current synced line (or a search placeholder while the backend is
        // looking it up); clicking opens the player, like the Classic lyrics pill.
        let raw = if !cx.lyrics.line.trim().is_empty() {
            cx.lyrics.line.trim().to_string()
        } else if cx.lyrics.loading {
            "Searching lyrics…".to_string()
        } else {
            "Lyrics".to_string()
        };
        let lx = if media_drawn { x + 4.0 } else { x };
        let overhead = 6.0 + 12.0 + 6.0 + 7.0;
        // Use all the room up to the centre clock instead of a small fixed cap.
        let max_line = (clock_left - lx - overhead - 8.0).clamp(30.0, 520.0);
        let text = ui::elide_to(cx.fonts, &ui::BAR_MEDIA, &raw, max_line);
        let (lyr_y, lyr_a, prev_raw) = lyrics_anim;
        let prev_text = if prev_raw.trim().is_empty() {
            String::new()
        } else {
            ui::elide_to(cx.fonts, &ui::BAR_MEDIA, prev_raw.trim(), max_line)
        };
        let tw = ui::width(cx.fonts, &ui::BAR_MEDIA, &text)
            .max(ui::width(cx.fonts, &ui::BAR_MEDIA, &prev_text));
        let w = overhead + tw;
        let active = matches!(state, St::MusicExpanded | St::OmniExpanded);
        let hovered = cx.hover == Some(Act::BarLyrics);
        module_bg(pm, lx, w, cy, active, hovered, th);
        let empty_line = cx.lyrics.line.trim().is_empty();
        let icon_col = if empty_line { th.c[8] } else { th.c[5] };
        lyrics_icon(pm, lx + 6.0 + 6.0, cy, rgba(icon_col, 1.0));
        let text_x = lx + 6.0 + 12.0 + 6.0;
        let cur_col = if empty_line { th.c[8] } else { fg(active, th) };
        // Same line-change motion as the Classic Lyrics pill: the previous line slides up 22 px
        // while fading out, and the new line rises into place from below (260 ms y, 220 ms alpha,
        // both OutCubic via the island's shared `lyr_y` / `lyr_a` tweens).
        let la = lyr_a.clamp(0.0, 1.0);
        let prev_a = (1.0 - la).clamp(0.0, 1.0);
        if !prev_text.is_empty() && prev_a > 0.01 {
            ui::draw(
                pm,
                cx.fonts,
                &ui::BAR_MEDIA,
                text_x,
                cy - 22.0 * lyr_y,
                cur_col,
                prev_a,
                &prev_text,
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
                &text,
            );
        }
        hits.push(Hit {
            x: lx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::BarLyrics,
        });
        layout.lyrics_x = lx + w / 2.0;
    }

    // ---------------- centre: clock ----------------
    if cx.cfg.bar_clock {
        let pw = cw + 22.0;
        let px = surf_w / 2.0 - pw / 2.0;
        let active = state == St::OmniCalendar;
        let hovered = cx.hover == Some(Act::BarCalendar);
        module_bg(pm, px, pw, cy, active, hovered, th);
        ui::centered(
            pm,
            cx.fonts,
            &ui::BAR_CLOCK,
            surf_w / 2.0,
            cy,
            fg(active, th),
            1.0,
            &clock,
        );
        layout.clock_x = center;
        hits.push(Hit {
            x: px,
            y: 0.0,
            w: pw,
            h: bar_h,
            act: Act::BarCalendar,
        });
    }

    // ---------------- right: updates, agent, timer, volume, battery, bell, settings ----------------
    let mut rx = surf_w - PAD_X;

    // settings (sliders) icon
    if cx.cfg.bar_settings {
        let w = 28.0;
        rx -= w;
        let active = state == St::Settings;
        let hovered = cx.hover == Some(Act::BarSettings);
        module_bg(pm, rx, w, cy, active, hovered, th);
        gear_icon(pm, rx + w / 2.0, cy, rgba(fg(active, th), 1.0));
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
        module_bg(pm, rx, w, cy, active, hovered, th);
        bell(
            pm,
            rx + w / 2.0 - if cx.notifs.is_empty() { 0.0 } else { 2.0 },
            cy - 0.5,
            0.9,
            rgba(fg(active, th), 1.0),
        );
        let n = cx.notifs.len();
        if n > 0 {
            let label = if n > 9 { "9+".to_string() } else { n.to_string() };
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
        module_bg(pm, rx, w, cy, active, hovered, th);
        battery_icon(pm, rx + 6.0 + 10.0, cy, b.pct, b.charging, th);
        if labels {
            ui::draw(
                pm,
                cx.fonts,
                &ui::BAR_LABEL,
                rx + 6.0 + 20.0 + 5.0,
                cy,
                fg(active, th),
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
        module_bg(pm, rx, w, cy, active, hovered, th);
        let col = fg(active, th);
        crate::island::draw_speaker(
            pm,
            rx + 6.0 + 10.0,
            cy,
            v,
            cx.muted,
            rgba(col, 1.0),
        );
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
        module_bg(pm, rx, w, cy, active, hovered, th);
        let col = if enabled { fg(active, th) } else { th.c[8] };
        let sun_col = if active {
            th.c[5]
        } else if enabled {
            th.c[3]
        } else {
            th.c[8]
        };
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
        module_bg(pm, rx, w, cy, false, hovered, th);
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

    // agent status
    if cx.cfg.agent_enabled {
        let w = 30.0;
        rx -= w;
        let active = state == St::AgentChat;
        let hovered = cx.hover == Some(Act::AgentBubble);
        module_bg(pm, rx, w, cy, active, hovered, th);
        agent_icon(pm, cx, rx + w / 2.0, cy, th);
        layout.agent_x = rx + w / 2.0;
        hits.push(Hit {
            x: rx,
            y: 0.0,
            w,
            h: bar_h,
            act: Act::AgentBubble,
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
        module_bg(pm, rx, w, cy, active, hovered, th);
        let col = if active { th.c[5] } else { th.c[3] };
        up_arrow(pm, rx + 6.0 + 6.0, cy, rgba(col, 1.0));
        ui::draw(
            pm,
            cx.fonts,
            &ui::BAR_LABEL,
            rx + 6.0 + 12.0 + 4.0,
            cy,
            fg(active, th),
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
    layout
}
