//! Agent bubble + chat window drawing.
//!
//! The bubble sits on the island's right edge (the system tray owns the left) and is drawn
//! after the island mask, so it is never clipped. The chat window is a normal island state and
//! is laid out in the animating island rect by `island::Island::draw_state`.

use crate::agent::{Entry, Role, Status};
use crate::editor::Editor;
use crate::gfx::*;
use crate::island::{Act, Ctx, Hit};
use crate::theme::Theme;
use crate::ui::{self, TextStyle};
use tiny_skia::*;

pub const BUBBLE: f32 = 32.0;
/// distance from the island's right edge to the bubble
pub const BUBBLE_GAP: f32 = 10.0;
/// chat window (island targets)
pub const CHAT_W: f32 = 560.0;
pub const CHAT_H: f32 = 430.0;

const PAD: f32 = 16.0;
const HEADER_H: f32 = 46.0;
const INPUT_H: f32 = 54.0;
/// text viewport inside the input box (two lines)
pub const INPUT_TEXT_H: f32 = INPUT_H - 16.0;
const LINE_H: f32 = 17.0;
const CODE_LINE_H: f32 = 16.0;
const ROW_GAP: f32 = 8.0;
const CARD_H: f32 = 108.0;

const TITLE: TextStyle = TextStyle {
    size: 13.0,
    weight: Weight::Semi,
    tracking: 0.6,
};
const BODY: TextStyle = TextStyle {
    size: 13.0,
    weight: Weight::Regular,
    tracking: 0.0,
};
const SMALL: TextStyle = TextStyle {
    size: 11.0,
    weight: Weight::Regular,
    tracking: 0.0,
};
const BTN: TextStyle = TextStyle {
    size: 12.0,
    weight: Weight::Medium,
    tracking: 0.1,
};
const CODE: TextStyle = TextStyle {
    size: 12.0,
    weight: Weight::Regular,
    tracking: 0.0,
};

pub struct AgentUiOut {
    pub max_scroll: f32,
    /// position the caller should keep for the next frame
    pub pos: f32,
    pub input_rect: (f32, f32, f32, f32),
    pub transcript_rect: (f32, f32, f32, f32),
}

pub struct ChatParams<'a> {
    pub scroll: f32,
    /// stick to the newest block (cleared when the user scrolls up)
    pub follow: bool,
    pub caret: bool,
    pub input: &'a Editor,
}

fn status_color(s: Status, th: &Theme) -> [u8; 3] {
    match s {
        Status::Offline => th.c[8],
        Status::Idle => th.c[4],
        Status::Thinking | Status::Running => th.c[6],
        Status::Approval => th.c[1],
        Status::Done => th.c[2],
        Status::Error => th.c[9],
    }
}

fn arc(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, a0: f32, sweep: f32, w: f32, color: Color) {
    let steps = 28;
    let mut pb = PathBuilder::new();
    for i in 0..=steps {
        let deg = a0 + sweep * i as f32 / steps as f32;
        let rad = deg.to_radians();
        let (x, y) = (cx + r * rad.cos(), cy + r * rad.sin());
        if i == 0 {
            pb.move_to(x, y);
        } else {
            pb.line_to(x, y);
        }
    }
    let Some(p) = pb.finish() else { return };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    let stroke = Stroke {
        width: w,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    pm.stroke_path(&p, &paint, &stroke, tf(), None);
}

fn sparkle(pm: &mut Pixmap, mx: f32, my: f32, r: f32, color: Color) {
    let k = r * 0.3;
    let mut pb = PathBuilder::new();
    pb.move_to(mx, my - r);
    pb.line_to(mx + k, my - k);
    pb.line_to(mx + r, my);
    pb.line_to(mx + k, my + k);
    pb.line_to(mx, my + r);
    pb.line_to(mx - k, my + k);
    pb.line_to(mx - r, my);
    pb.line_to(mx - k, my - k);
    pb.close();
    let Some(p) = pb.finish() else { return };
    let mut paint = Paint::default();
    paint.set_color(color);
    paint.anti_alias = true;
    pm.fill_path(&p, &paint, FillRule::Winding, tf(), None);
}

/// Bubble at the top-left corner `(x, y)`. `t` is the 300 ms entrance value (0..1).
pub fn draw_bubble(pm: &mut Pixmap, cx: &Ctx, x: f32, y: f32, t: f32, hits: &mut Vec<Hit>) {
    let th = cx.theme;
    let m = cx.agent;
    let a = t.clamp(0.0, 1.0);
    let (mx, my) = (x + BUBBLE / 2.0, y + BUBBLE / 2.0);
    set_local_transform(0.5 + 0.5 * a, mx, my, 0.0);
    fill_circle(pm, mx, my, 16.0, rgba(th.c[0], a));
    draw_ring(pm, cx, mx, my, 15.0, 2.5, a);
    sparkle(pm, mx, my, 7.5, rgba(th.c[15], a));
    if m.approval.is_some() || (m.unread && !m.status.busy()) {
        fill_circle(pm, x + BUBBLE - 4.0, y + 4.0, 4.5, rgba(th.c[0], a));
    }
    draw_badge(pm, cx, x + BUBBLE - 4.0, y + 4.0, a);
    reset_local_transform();
    if t > 0.2 {
        hits.push(Hit {
            x,
            y,
            w: BUBBLE,
            h: BUBBLE,
            act: Act::AgentBubble,
        });
    }
}

/// The status indicator resting in the notch's corner: a `size` wide ring on the panel's own
/// surface (the notch is already black, so there is no extra disc), plus the shared badge. Sized
/// by its box instead of the 32 px bubble, which is too large for the half-height notch.
pub fn draw_status(
    pm: &mut Pixmap,
    cx: &Ctx,
    x: f32,
    y: f32,
    size: f32,
    t: f32,
    hits: &mut Vec<Hit>,
) {
    let th = cx.theme;
    let a = t.clamp(0.0, 1.0);
    let k = size / BUBBLE;
    let (mx, my) = (x + size / 2.0, y + size / 2.0);
    set_local_transform(0.5 + 0.5 * a, mx, my, 0.0);
    draw_ring(pm, cx, mx, my, 15.0 * k, (2.5f32 * k).max(1.0), a);
    sparkle(pm, mx, my, 7.5 * k, rgba(th.c[15], a));
    draw_badge(pm, cx, x + size - 4.0 * k, y + 4.0 * k, a);
    reset_local_transform();
    if t > 0.2 {
        hits.push(Hit {
            x,
            y,
            w: size,
            h: size,
            act: Act::AgentBubble,
        });
    }
}

/// Status ring around `(mx, my)`: neutral track, accent (or rotating arc while busy) progress.
fn draw_ring(pm: &mut Pixmap, cx: &Ctx, mx: f32, my: f32, r: f32, lw: f32, a: f32) {
    let th = cx.theme;
    let m = cx.agent;
    let col = status_color(m.status, th);
    arc(
        pm,
        mx,
        my,
        r,
        0.0,
        360.0,
        lw * 0.4,
        rgba([255, 255, 255], 0.08 * a),
    );
    if m.status.busy() {
        // rotating accent arc while the agent works
        let start = (cx.vis_phase * 220.0) % 360.0;
        arc(pm, mx, my, r, start, 250.0, lw, rgba(col, a));
    } else {
        arc(pm, mx, my, r, 0.0, 360.0, lw, rgba(col, a * 0.85));
    }
}

/// Unread / approval dot.
fn draw_badge(pm: &mut Pixmap, cx: &Ctx, x: f32, y: f32, a: f32) {
    let th = cx.theme;
    let m = cx.agent;
    if m.approval.is_some() || (m.unread && !m.status.busy()) {
        fill_circle(
            pm,
            x,
            y,
            3.5,
            rgba(
                if m.approval.is_some() {
                    th.c[1]
                } else {
                    th.c[6]
                },
                a,
            ),
        );
    }
}

/// Wrap one code block line by line: `\n` and indentation are preserved (diffs, command
/// output), unlike `wrap()` which reflows whitespace.
fn code_lines(
    font: &ab_glyph::FontVec,
    px: f32,
    s: &str,
    max_w: f32,
    max_lines: usize,
) -> Vec<String> {
    let text = s.trim_end_matches('\n').replace('\t', "    ");
    let mut out: Vec<String> = Vec::new();
    for logical in text.split('\n') {
        if out.len() >= max_lines {
            break;
        }
        let mut words: Vec<String> = Vec::new();
        for word in logical.split_whitespace() {
            if text_width(font, px, word) <= max_w {
                words.push(word.to_string());
                continue;
            }
            // hard-split a word wider than the box
            let mut p = String::new();
            for ch in word.chars() {
                let mut t = p.clone();
                t.push(ch);
                if text_width(font, px, &t) > max_w && !p.is_empty() {
                    words.push(std::mem::take(&mut p));
                }
                p.push(ch);
            }
            if !p.is_empty() {
                words.push(p);
            }
        }
        if words.is_empty() {
            out.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for piece in words {
            let cand = if cur.is_empty() {
                piece.clone()
            } else {
                format!("{cur} {piece}")
            };
            if text_width(font, px, &cand) <= max_w {
                cur = cand;
            } else {
                out.push(std::mem::take(&mut cur));
                if out.len() >= max_lines {
                    return out;
                }
                cur = piece;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// One visual row of the transcript. A single long message becomes several blocks so every
/// block is shorter than the transcript viewport (the renderer cannot clip partial rows).
struct Block {
    lines: Vec<String>,
    h: f32,
    /// space after this block; chunks of the same message use a tighter gap
    gap: f32,
}

const PROSE_CHUNK: usize = 9;
const CHUNK_GAP: f32 = 4.0;
const MSG_GAP: f32 = ROW_GAP;

fn blocks_for(fonts: &Fonts, e: &Entry, tw: f32) -> Vec<Block> {
    match e.role {
        Role::User | Role::Agent => {
            let maxw = (tw * 0.72 - 24.0).max(40.0);
            let mut all = wrap(&fonts.regular, BODY.size, &e.text, maxw, 200);
            if all.is_empty() {
                all.push(String::new());
            }
            let chunks: Vec<&[String]> = all.chunks(PROSE_CHUNK).collect();
            let n = chunks.len().max(1);
            let mut out = Vec::with_capacity(n);
            for (i, c) in chunks.iter().enumerate() {
                let lines = if c.is_empty() {
                    vec![String::new()]
                } else {
                    c.to_vec()
                };
                let h = lines.len() as f32 * LINE_H + 14.0;
                out.push(Block {
                    lines,
                    h,
                    gap: if i + 1 == n { MSG_GAP } else { CHUNK_GAP },
                });
            }
            out
        }
        Role::Action => {
            let d = if e.detail.is_empty() {
                e.text.clone()
            } else {
                e.detail.clone()
            };
            let lines = code_lines(&fonts.regular, CODE.size, &d, (tw - 26.0).max(40.0), 8);
            let h = 22.0 + lines.len() as f32 * CODE_LINE_H + 10.0;
            vec![Block {
                lines,
                h,
                gap: MSG_GAP,
            }]
        }
        Role::Output => {
            let lines = code_lines(
                &fonts.regular,
                CODE.size,
                &e.text,
                (tw - 26.0).max(40.0),
                10,
            );
            let h = 12.0 + lines.len() as f32 * CODE_LINE_H + 6.0;
            vec![Block {
                lines,
                h,
                gap: MSG_GAP,
            }]
        }
        Role::Note => {
            let lines = wrap(&fonts.regular, SMALL.size, &e.text, tw.max(40.0), 3);
            let h = lines.len() as f32 * 15.0 + 4.0;
            vec![Block {
                lines,
                h,
                gap: MSG_GAP,
            }]
        }
        Role::Error => {
            let lines = wrap(&fonts.regular, BODY.size, &e.text, (tw - 26.0).max(40.0), 8);
            let h = lines.len() as f32 * LINE_H + 14.0;
            vec![Block {
                lines,
                h,
                gap: MSG_GAP,
            }]
        }
    }
}

fn draw_block(pm: &mut Pixmap, cx: &Ctx, e: &Entry, b: &Block, tx: f32, y: f32, tw: f32, a: f32) {
    let th = cx.theme;
    match e.role {
        Role::User | Role::Agent => {
            let text_w = b
                .lines
                .iter()
                .map(|l| text_width(&cx.fonts.regular, BODY.size, l))
                .fold(0.0f32, f32::max);
            // clamp bounds follow the animating rect: during the 400 ms morph the chat can be
            // narrower than the resting minimum, and `clamp` panics when min > max
            let maxw = (tw * 0.72).max(1.0);
            let bw = (text_w + 24.0).clamp(36.0f32.min(maxw), maxw);
            let bx = if e.role == Role::User {
                tx + tw - bw
            } else {
                tx
            };
            let bg = if e.role == Role::User {
                rgba(th.c[4], 0.24 * a)
            } else {
                rgba([255, 255, 255], 0.06 * a)
            };
            fill_rrect(pm, bx, y, bw, b.h, 12.0, bg);
            let mut ly = y + 7.0;
            for l in &b.lines {
                ui::draw(
                    pm,
                    cx.fonts,
                    &BODY,
                    bx + 12.0,
                    ly + LINE_H / 2.0,
                    th.c[15],
                    a,
                    l,
                );
                ly += LINE_H;
            }
        }
        Role::Action => {
            fill_rrect(pm, tx, y, tw, b.h, 10.0, rgba([255, 255, 255], 0.04 * a));
            fill_rrect(pm, tx, y + 4.0, 3.0, b.h - 8.0, 1.5, rgba(th.c[6], a));
            ui::draw(
                pm,
                cx.fonts,
                &SMALL,
                tx + 14.0,
                y + 11.0,
                th.c[6],
                a,
                &e.text.to_uppercase(),
            );
            let mut ly = y + 22.0;
            for l in &b.lines {
                ui::draw(
                    pm,
                    cx.fonts,
                    &CODE,
                    tx + 14.0,
                    ly + CODE_LINE_H / 2.0,
                    th.c[8],
                    a,
                    l,
                );
                ly += CODE_LINE_H;
            }
        }
        Role::Output => {
            fill_rrect(pm, tx, y, tw, b.h, 10.0, rgba([0, 0, 0], 0.28 * a));
            let mut ly = y + 6.0;
            for l in &b.lines {
                ui::draw(
                    pm,
                    cx.fonts,
                    &CODE,
                    tx + 14.0,
                    ly + CODE_LINE_H / 2.0,
                    th.c[8],
                    a,
                    l,
                );
                ly += CODE_LINE_H;
            }
        }
        Role::Note => {
            let mut ly = y + 2.0;
            for l in &b.lines {
                ui::centered(pm, cx.fonts, &SMALL, tx + tw / 2.0, ly + 7.5, th.c[8], a, l);
                ly += 15.0;
            }
        }
        Role::Error => {
            fill_rrect(pm, tx, y, tw, b.h, 10.0, rgba(th.c[1], 0.14 * a));
            let mut ly = y + 7.0;
            for l in &b.lines {
                ui::draw(
                    pm,
                    cx.fonts,
                    &BODY,
                    tx + 14.0,
                    ly + LINE_H / 2.0,
                    th.c[9],
                    a,
                    l,
                );
                ly += LINE_H;
            }
        }
    }
}

fn small_button(
    pm: &mut Pixmap,
    cx: &Ctx,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    fill: Color,
    col: [u8; 3],
    a: f32,
    act: Act,
    hits: &mut Vec<Hit>,
) {
    let hov = cx.hover == Some(act);
    fill_rrect(pm, x, y, w, h, 8.0, fill);
    if hov {
        fill_rrect(pm, x, y, w, h, 8.0, rgba([255, 255, 255], 0.08 * a));
    }
    ui::centered(pm, cx.fonts, &BTN, x + w / 2.0, y + h / 2.0, col, a, label);
    hits.push(Hit { x, y, w, h, act });
}

pub fn draw_chat(
    pm: &mut Pixmap,
    cx: &Ctx,
    ix: f32,
    iy: f32,
    iw: f32,
    ih: f32,
    a: f32,
    p: &ChatParams,
    hits: &mut Vec<Hit>,
) -> AgentUiOut {
    let th = cx.theme;
    let m = cx.agent;
    let fonts = cx.fonts;

    // ---- header ----
    let cy = iy + HEADER_H / 2.0;
    let title = "AGENT";
    let tw = ui::draw(pm, fonts, &TITLE, ix + PAD, cy, th.c[15], a, title);
    let mut sx = ix + PAD + tw + 12.0;
    let sc = status_color(m.status, th);
    fill_circle(pm, sx + 3.0, cy, 3.0, rgba(sc, a));
    sx += 11.0;
    let label = if m.connected {
        m.status.label()
    } else {
        "Offline"
    };
    ui::draw(pm, fonts, &SMALL, sx, cy, th.c[8], a, label);
    let badge_x = sx + ui::width(fonts, &SMALL, label) + 10.0;
    if m.full || m.auto {
        // Full access is the dangerous mode: red, and it wins over the auto badge.
        let (txt, col) = if m.full {
            ("FULL", th.c[1])
        } else {
            ("AUTO", th.c[3])
        };
        let bw = ui::width(fonts, &SMALL, txt) + 12.0;
        fill_rrect(pm, badge_x, cy - 8.0, bw, 16.0, 8.0, rgba(col, 0.18 * a));
        ui::centered(pm, fonts, &SMALL, badge_x + bw / 2.0, cy, col, a, txt);
    }
    let close = (
        ix + iw - PAD - 28.0,
        iy + (HEADER_H - 28.0) / 2.0,
        28.0,
        28.0,
    );
    let clear = (
        close.0 - 8.0 - 46.0,
        iy + (HEADER_H - 24.0) / 2.0,
        46.0,
        24.0,
    );
    small_button(
        pm,
        cx,
        clear.0,
        clear.1,
        clear.2,
        clear.3,
        "Clear",
        rgba(
            [255, 255, 255],
            if cx.hover == Some(Act::AgentClear) {
                0.12 * a
            } else {
                0.06 * a
            },
        ),
        th.c[8],
        a,
        Act::AgentClear,
        hits,
    );
    let ch = cx.hover == Some(Act::AgentClose);
    fill_rrect(
        pm,
        close.0,
        close.1,
        close.2,
        close.3,
        14.0,
        rgba([255, 255, 255], if ch { 0.12 * a } else { 0.05 * a }),
    );
    let (cxx, cyy) = (close.0 + 14.0, close.1 + 14.0);
    line(
        pm,
        cxx - 4.5,
        cyy - 4.5,
        cxx + 4.5,
        cyy + 4.5,
        1.6,
        rgba(th.c[15], a),
    );
    line(
        pm,
        cxx + 4.5,
        cyy - 4.5,
        cxx - 4.5,
        cyy + 4.5,
        1.6,
        rgba(th.c[15], a),
    );
    hits.push(Hit {
        x: close.0,
        y: close.1,
        w: close.2,
        h: close.3,
        act: Act::AgentClose,
    });

    fill_rect(
        pm,
        ix + PAD,
        iy + HEADER_H,
        iw - 2.0 * PAD,
        1.0,
        rgba([255, 255, 255], 0.08 * a),
    );

    // ---- bottom: input (and approval card above it) ----
    let input_y = iy + ih - PAD - INPUT_H;
    let input = (ix + PAD, input_y, iw - 2.0 * PAD, INPUT_H);
    fill_rrect(
        pm,
        input.0,
        input.1,
        input.2,
        input.3,
        12.0,
        rgba([255, 255, 255], 0.06 * a),
    );
    stroke_rrect(
        pm,
        input.0 + 0.5,
        input.1 + 0.5,
        input.2 - 1.0,
        input.3 - 1.0,
        12.0,
        1.0,
        rgba(th.c[4], 0.28 * a),
    );

    let send_x = input.0 + input.2 - 8.0 - 32.0;
    let send_y = input.1 + 8.0;
    let busy = m.status.busy();
    let editor_w = send_x - 12.0 - (input.0 + 12.0);
    p.input.draw(
        pm,
        &fonts.regular,
        input.0 + 12.0,
        input.1 + 8.0,
        editor_w.max(40.0),
        INPUT_TEXT_H,
        p.input.scroll,
        th.c[15],
        th.c[8],
        a,
        p.caret,
        "Tell the agent what to do…",
    );

    if busy {
        let cancel = (send_x - 8.0 - 28.0, send_y, 28.0, 32.0);
        let hov = cx.hover == Some(Act::AgentCancel);
        fill_rrect(
            pm,
            cancel.0,
            cancel.1,
            cancel.2,
            cancel.3,
            8.0,
            rgba([255, 255, 255], if hov { 0.14 * a } else { 0.07 * a }),
        );
        fill_rrect(
            pm,
            cancel.0 + 9.0,
            cancel.1 + 11.0,
            10.0,
            10.0,
            2.5,
            rgba(th.c[9], a),
        );
        hits.push(Hit {
            x: cancel.0,
            y: cancel.1,
            w: cancel.2,
            h: cancel.3,
            act: Act::AgentCancel,
        });
    }

    let send_hov = cx.hover == Some(Act::AgentSend);
    let has_text = !p.input.is_empty();
    let send_col = if has_text { th.c[4] } else { th.c[8] };
    fill_rrect(
        pm,
        send_x,
        send_y,
        32.0,
        32.0,
        8.0,
        rgba(send_col, if send_hov { 0.32 * a } else { 0.20 * a }),
    );
    // up arrow (send)
    let (ax, ay) = (send_x + 16.0, send_y + 16.0);
    line(
        pm,
        ax,
        ay + 6.0,
        ax,
        ay - 6.0,
        1.8,
        rgba(if has_text { th.c[15] } else { th.c[8] }, a),
    );
    line(
        pm,
        ax - 5.0,
        ay - 1.0,
        ax,
        ay - 6.0,
        1.8,
        rgba(if has_text { th.c[15] } else { th.c[8] }, a),
    );
    line(
        pm,
        ax + 5.0,
        ay - 1.0,
        ax,
        ay - 6.0,
        1.8,
        rgba(if has_text { th.c[15] } else { th.c[8] }, a),
    );
    hits.push(Hit {
        x: send_x,
        y: send_y,
        w: 32.0,
        h: 32.0,
        act: Act::AgentSend,
    });
    hits.push(Hit {
        x: input.0,
        y: input.1,
        w: editor_w + 20.0,
        h: INPUT_H,
        act: Act::AgentInput,
    });

    let mut transcript_bottom = input_y - ROW_GAP;
    if let Some(ap) = &m.approval {
        let card_y = input_y - ROW_GAP - CARD_H;
        fill_rrect(
            pm,
            ix + PAD,
            card_y,
            iw - 2.0 * PAD,
            CARD_H,
            12.0,
            rgba(th.c[1], 0.10 * a),
        );
        stroke_rrect(
            pm,
            ix + PAD + 0.5,
            card_y + 0.5,
            iw - 2.0 * PAD - 1.0,
            CARD_H - 1.0,
            12.0,
            1.0,
            rgba(th.c[1], 0.35 * a),
        );
        let cx0 = ix + PAD + 14.0;
        ui::draw(
            pm,
            fonts,
            &SMALL,
            cx0,
            card_y + 16.0,
            th.c[3],
            a,
            "APPROVAL NEEDED",
        );
        let prompt = if ap.prompt.is_empty() {
            &ap.action
        } else {
            &ap.prompt
        };
        ui::draw(pm, fonts, &BODY, cx0, card_y + 34.0, th.c[15], a, prompt);
        let payload = if ap.payload.is_empty() {
            ""
        } else {
            ap.payload.as_str()
        };
        let lines = wrap(&fonts.regular, CODE.size, payload, iw - 2.0 * PAD - 28.0, 2);
        let mut ly = card_y + 42.0;
        for l in &lines {
            ui::draw(pm, fonts, &CODE, cx0, ly + CODE_LINE_H / 2.0, th.c[8], a, l);
            ly += CODE_LINE_H;
        }
        let by = card_y + CARD_H - 12.0 - 28.0;
        small_button(
            pm,
            cx,
            cx0,
            by,
            84.0,
            28.0,
            "Approve",
            rgba(th.c[2], 0.3 * a),
            [255, 255, 255],
            a,
            Act::AgentApprove,
            hits,
        );
        small_button(
            pm,
            cx,
            cx0 + 92.0,
            by,
            76.0,
            28.0,
            "Reject",
            rgba([255, 255, 255], 0.1 * a),
            th.c[15],
            a,
            Act::AgentReject,
            hits,
        );
        small_button(
            pm,
            cx,
            cx0 + 176.0,
            by,
            76.0,
            28.0,
            "Always",
            rgba([255, 255, 255], 0.1 * a),
            th.c[15],
            a,
            Act::AgentAuto,
            hits,
        );
        transcript_bottom = card_y - ROW_GAP;
    }

    // ---- transcript ----
    let ty = iy + HEADER_H + 8.0;
    let tw_ = iw - 2.0 * PAD;
    let view_h = (transcript_bottom - ty).max(0.0);
    let transcript_rect = (ix + PAD, ty, tw_, view_h);

    let mut blocks: Vec<(usize, Block)> = Vec::new();
    for (i, e) in m.entries.iter().enumerate() {
        for b in blocks_for(fonts, e, tw_) {
            blocks.push((i, b));
        }
    }
    // block start offsets: scrolling is quantized to them so the top row is never cut in half
    let mut starts: Vec<f32> = Vec::with_capacity(blocks.len());
    let mut acc = 0.0;
    for (_, b) in &blocks {
        starts.push(acc);
        acc += b.h + b.gap;
    }
    let content_h = (acc - blocks.last().map(|(_, b)| b.gap).unwrap_or(0.0)).max(0.0);
    let max_scroll = (content_h - view_h).max(0.0);
    let last_start = starts.last().copied().unwrap_or(0.0);
    let (scroll, pos) = if p.follow {
        // show the window that contains the newest block
        let s = starts
            .iter()
            .copied()
            .find(|s| *s >= max_scroll - 0.5)
            .unwrap_or(last_start);
        (s, max_scroll)
    } else {
        let desired = p.scroll.clamp(0.0, last_start.max(max_scroll));
        let s = starts
            .iter()
            .rev()
            .find(|s| **s <= desired + 0.5)
            .copied()
            .unwrap_or(0.0);
        (s, desired)
    };

    let mut y = ty - scroll;
    for (idx, b) in &blocks {
        // no clipping in the renderer: only draw blocks fully inside the viewport
        if y >= ty - 0.5 && y + b.h <= ty + view_h + 0.5 {
            draw_block(pm, cx, &m.entries[*idx], b, ix + PAD, y, tw_, a);
        }
        y += b.h + b.gap;
    }

    if m.entries.is_empty() {
        let msg = if m.connected {
            "Ask the agent to inspect or fix this machine."
        } else {
            "The agent daemon is offline. Check the Agent command in Settings."
        };
        ui::centered(pm, fonts, &SMALL, ix + iw / 2.0, ty + 24.0, th.c[8], a, msg);
    }

    // thin scrollbar when the transcript overflows (no viewport during the opening morph)
    if max_scroll > 0.0 && view_h > 0.0 {
        let bar_x = ix + iw - PAD + 4.0;
        let frac = (scroll / max_scroll).clamp(0.0, 1.0);
        fill_rrect(
            pm,
            bar_x,
            ty,
            3.0,
            view_h,
            1.5,
            rgba([255, 255, 255], 0.05 * a),
        );
        let thumb_h = (view_h / content_h * view_h).clamp(24.0f32.min(view_h), view_h);
        let thumb_y = ty + frac * (view_h - thumb_h);
        fill_rrect(
            pm,
            bar_x,
            thumb_y,
            3.0,
            thumb_h,
            1.5,
            rgba([255, 255, 255], 0.2 * a),
        );
    }

    AgentUiOut {
        max_scroll,
        pos,
        input_rect: (input.0, input.1, editor_w.max(40.0) + 20.0, INPUT_H),
        transcript_rect,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Approval;

    /// The chat is laid out in the animating island rect, so during the 400 ms morph it is very
    /// small. Drawing a transcript + approval card at every size on the way up must not panic.
    #[test]
    fn draws_while_the_island_morphs() {
        // draws text: the content scale and letter spacing are process globals shared with the
        // gfx tests, so this must not run in parallel with them
        let _g = crate::gfx::lock_render();
        let fonts = crate::gfx::Fonts::load().expect("fonts");
        let theme = Theme::new();
        let cfg = crate::config::get();
        let launcher = crate::apps::Launcher::new();
        let wall = crate::wallpaper::Wallpaper::new();
        let gif = crate::gifpicker::GifPicker::new();
        let timer = crate::timer::TimerModel::new();
        let dash = crate::dash::Dash::new();
        let cal = crate::cal::CalModel::new();
        let lyrics = crate::lyrics::Lyrics::new();
        let tray = crate::tray::TrayModel::new();
        let input = crate::editor::Editor::new();
        let now = crate::timeinfo::now();
        let ws_ids: Vec<i32> = Vec::new();
        let vis = crate::vis::Vis::new();

        let mut agent = crate::agent::AgentModel::new();
        agent.connected = true;
        agent.status = Status::Approval;
        agent.entries.push(Entry {
            role: Role::User,
            text: "pwd; ls -la".into(),
            detail: String::new(),
        });
        agent.entries.push(Entry {
            role: Role::Action,
            text: "run_cmd".into(),
            detail: "pwd; ls -la".into(),
        });
        agent.approval = Some(Approval {
            id: 1,
            action: "run_cmd".into(),
            payload: "pwd; ls -la".into(),
            prompt: "Execute command?".into(),
        });

        let mut pm = Pixmap::new(1000, 680).unwrap();
        let cxs = Ctx {
            fonts: &fonts,
            theme: &theme,
            cfg: &cfg,
            ws_ids: &ws_ids,
            ws_active: 0,
            ws_name: "1",
            now,
            batt: None,
            notifs: &[],
            latest: None,
            music: None,
            art: None,
            pos_s: 0.0,
            seek_preview: None,
            vis_phase: 0.0,
            vis: &vis,
            osd_kind: crate::island::OsdKind::Volume,
            osd_value: 0.0,
            muted: false,
            power_idx: 0,
            power_armed: None,
            launcher: &launcher,
            wall: &wall,
            gif: &gif,
            timer: &timer,
            timer_rem: 0,
            dash: &dash,
            bright: 0.5,
            vol: 0.5,
            cal: &cal,
            lyrics: &lyrics,
            tray: &tray,
            tray_hover: None,
            agent: &agent,
            agent_input: &input,
            agent_caret: false,
            hover: None,
        };
        let params = ChatParams {
            scroll: 0.0,
            follow: true,
            caret: false,
            input: &input,
        };
        for iw in [40.0, 55.0, 80.0, 120.0, 180.0, 260.0, 380.0, 560.0] {
            for ih in [40.0, 55.0, 80.0, 120.0, 200.0, 300.0, 430.0] {
                let mut hits = Vec::new();
                let out = draw_chat(&mut pm, &cxs, 220.0, 125.0, iw, ih, 1.0, &params, &mut hits);
                assert!(out.max_scroll >= 0.0);
            }
        }
    }
}
