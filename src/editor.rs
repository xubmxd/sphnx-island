//! Multi-line note editor: word wrap, caret, selection, mouse, undo/redo, clipboard.
//! The model is pure (fonts are only needed for wrapping / caret math).

use crate::gfx::*;
use ab_glyph::FontVec;
use std::time::Instant;
use tiny_skia::Pixmap;

pub const FONT_PX: f32 = 13.0;
pub const LINE_H: f32 = 16.0;

#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    /// ends at a newline or at the end of the text (not a soft wrap)
    pub hard: bool,
}

type Snap = (Vec<char>, usize, usize);

pub struct Editor {
    chars: Vec<char>,
    pub caret: usize,
    anchor: usize,
    goal_x: Option<f32>,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    last_kind: u8,
    last_t: Instant,
    /// scroll target in px (the island animates toward it)
    pub scroll: f32,
    /// internal clipboard (used when wl-copy / wl-paste are not available)
    pub clip: String,
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl Editor {
    pub fn new() -> Self {
        Editor {
            chars: Vec::new(),
            caret: 0,
            anchor: 0,
            goal_x: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_kind: 0,
            last_t: Instant::now(),
            scroll: 0.0,
            clip: String::new(),
        }
    }

    pub fn set_text(&mut self, s: &str) {
        self.chars = s.chars().collect();
        self.caret = self.chars.len();
        self.anchor = self.caret;
        self.goal_x = None;
        self.undo.clear();
        self.redo.clear();
        self.last_kind = 0;
        self.scroll = 0.0;
    }

    /// Replace the whole text but keep undo history and the caret (todo toggles).
    pub fn replace_text(&mut self, s: &str) {
        self.snap(2);
        self.chars = s.chars().collect();
        self.caret = self.caret.min(self.chars.len());
        self.anchor = self.anchor.min(self.chars.len());
    }

    pub fn clear_all(&mut self) {
        self.chars = Vec::new();
        self.undo = Vec::new();
        self.redo = Vec::new();
        self.caret = 0;
        self.anchor = 0;
        self.scroll = 0.0;
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn has_selection(&self) -> bool {
        self.caret != self.anchor
    }

    pub fn sel_range(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = self.sel_range();
        self.chars[a..b].iter().collect()
    }

    // ---------------- layout ----------------

    fn adv(font: &FontVec, c: char) -> f32 {
        text_width(font, FONT_PX, &c.to_string())
    }

    pub fn layout(&self, font: &FontVec, width: f32) -> Vec<Line> {
        let n = self.chars.len();
        let mut lines = Vec::new();
        let mut i = 0usize;
        loop {
            let p_start = i;
            let mut p_end = p_start;
            while p_end < n && self.chars[p_end] != '\n' {
                p_end += 1;
            }
            let mut ls = p_start;
            let mut w = 0.0f32;
            let mut last_space: Option<usize> = None;
            let mut j = p_start;
            while j < p_end {
                let c = self.chars[j];
                let cw = Self::adv(font, c);
                if w + cw > width && j > ls {
                    let brk = match last_space {
                        Some(b) if b > ls => b,
                        _ => j,
                    };
                    lines.push(Line {
                        start: ls,
                        end: brk,
                        hard: false,
                    });
                    ls = brk;
                    w = self.chars[ls..j].iter().map(|c| Self::adv(font, *c)).sum();
                    last_space = None;
                    continue;
                }
                w += cw;
                if c == ' ' {
                    last_space = Some(j + 1);
                }
                j += 1;
            }
            lines.push(Line {
                start: ls,
                end: p_end,
                hard: true,
            });
            if p_end >= n {
                break;
            }
            i = p_end + 1;
        }
        lines
    }

    pub fn content_height(lines: &[Line]) -> f32 {
        lines.len() as f32 * LINE_H + 4.0
    }

    fn line_of(&self, lines: &[Line], idx: usize) -> usize {
        for (k, l) in lines.iter().enumerate() {
            if idx >= l.start && (idx < l.end || (idx == l.end && l.hard)) {
                return k;
            }
        }
        lines.len().saturating_sub(1)
    }

    fn prefix_w(&self, font: &FontVec, from: usize, to: usize) -> f32 {
        let s: String = self.chars[from..to].iter().collect();
        text_width(font, FONT_PX, &s)
    }

    /// (x, line index) of the caret
    pub fn caret_pos(&self, font: &FontVec, lines: &[Line]) -> (f32, usize) {
        let k = self.line_of(lines, self.caret);
        let l = lines[k];
        (
            self.prefix_w(font, l.start, self.caret.clamp(l.start, l.end)),
            k,
        )
    }

    /// Char index for a point in content coordinates (y already includes scroll).
    pub fn index_at(&self, font: &FontVec, lines: &[Line], x: f32, y: f32) -> usize {
        let k = ((y / LINE_H).floor().max(0.0) as usize).min(lines.len().saturating_sub(1));
        let l = lines[k];
        let max_j = if l.hard {
            l.end
        } else {
            l.end.saturating_sub(1).max(l.start)
        };
        let mut best = l.start;
        let mut best_d = f32::MAX;
        for j in l.start..=max_j {
            let d = (self.prefix_w(font, l.start, j) - x).abs();
            if d < best_d {
                best_d = d;
                best = j;
            }
        }
        best
    }

    pub fn ensure_visible(&mut self, font: &FontVec, width: f32, view_h: f32) {
        let lines = self.layout(font, width);
        let (_, k) = self.caret_pos(font, &lines);
        let top = k as f32 * LINE_H;
        let bottom = top + LINE_H;
        if bottom > self.scroll + view_h {
            self.scroll = bottom - view_h;
        }
        if top < self.scroll {
            self.scroll = top;
        }
        let max = (Self::content_height(&lines) - view_h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    pub fn scroll_by(&mut self, font: &FontVec, width: f32, view_h: f32, delta: f32) {
        let lines = self.layout(font, width);
        let max = (Self::content_height(&lines) - view_h).max(0.0);
        self.scroll = (self.scroll + delta).clamp(0.0, max);
    }

    // ---------------- undo ----------------

    fn snap(&mut self, kind: u8) {
        // consecutive typing within 1 s collapses into one undo step
        if kind == 1 && self.last_kind == 1 && self.last_t.elapsed().as_millis() < 1000 {
            self.last_t = Instant::now();
            return;
        }
        self.undo
            .push((self.chars.clone(), self.caret, self.anchor));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.last_kind = kind;
        self.last_t = Instant::now();
    }

    pub fn do_undo(&mut self) -> bool {
        let Some((c, a, b)) = self.undo.pop() else {
            return false;
        };
        self.redo
            .push((self.chars.clone(), self.caret, self.anchor));
        self.chars = c;
        self.caret = a;
        self.anchor = b;
        self.last_kind = 0;
        self.goal_x = None;
        true
    }

    pub fn do_redo(&mut self) -> bool {
        let Some((c, a, b)) = self.redo.pop() else {
            return false;
        };
        self.undo
            .push((self.chars.clone(), self.caret, self.anchor));
        self.chars = c;
        self.caret = a;
        self.anchor = b;
        self.last_kind = 0;
        self.goal_x = None;
        true
    }

    // ---------------- editing (return true when the text changed) ----------------

    fn delete_selection(&mut self) {
        let (a, b) = self.sel_range();
        self.chars.drain(a..b);
        self.caret = a;
        self.anchor = a;
    }

    pub fn insert(&mut self, s: &str) -> bool {
        if s.is_empty() {
            return false;
        }
        self.snap(1);
        if self.has_selection() {
            self.delete_selection();
        }
        let new: Vec<char> = s.chars().collect();
        let n = new.len();
        for (i, c) in new.into_iter().enumerate() {
            self.chars.insert(self.caret + i, c);
        }
        self.caret += n;
        self.anchor = self.caret;
        self.goal_x = None;
        true
    }

    pub fn paste(&mut self, s: &str) -> bool {
        self.last_kind = 0;
        let s = s.replace('\r', "");
        self.insert(&s)
    }

    pub fn backspace(&mut self, word: bool) -> bool {
        if self.has_selection() {
            self.snap(2);
            self.delete_selection();
            return true;
        }
        if self.caret == 0 {
            return false;
        }
        self.snap(2);
        let target = if word {
            self.word_left(self.caret)
        } else {
            self.caret - 1
        };
        self.chars.drain(target..self.caret);
        self.caret = target;
        self.anchor = target;
        self.goal_x = None;
        true
    }

    pub fn delete_fwd(&mut self, word: bool) -> bool {
        if self.has_selection() {
            self.snap(2);
            self.delete_selection();
            return true;
        }
        if self.caret >= self.chars.len() {
            return false;
        }
        self.snap(2);
        let target = if word {
            self.word_right(self.caret)
        } else {
            self.caret + 1
        };
        self.chars.drain(self.caret..target);
        self.anchor = self.caret;
        self.goal_x = None;
        true
    }

    pub fn cut(&mut self) -> Option<String> {
        if !self.has_selection() {
            return None;
        }
        let t = self.selected_text();
        self.snap(2);
        self.delete_selection();
        Some(t)
    }

    // ---------------- movement ----------------

    fn word_left(&self, from: usize) -> usize {
        let mut i = from;
        while i > 0 && !is_word(self.chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && is_word(self.chars[i - 1]) {
            i -= 1;
        }
        i
    }

    fn word_right(&self, from: usize) -> usize {
        let n = self.chars.len();
        let mut i = from;
        while i < n && !is_word(self.chars[i]) {
            i += 1;
        }
        while i < n && is_word(self.chars[i]) {
            i += 1;
        }
        i
    }

    pub fn move_to(&mut self, idx: usize, extend: bool) {
        self.caret = idx.min(self.chars.len());
        if !extend {
            self.anchor = self.caret;
        }
    }

    pub fn left(&mut self, word: bool, extend: bool) {
        self.goal_x = None;
        if !extend && self.has_selection() {
            let (a, _) = self.sel_range();
            self.move_to(a, false);
            return;
        }
        let t = if word {
            self.word_left(self.caret)
        } else {
            self.caret.saturating_sub(1)
        };
        self.move_to(t, extend);
    }

    pub fn right(&mut self, word: bool, extend: bool) {
        self.goal_x = None;
        if !extend && self.has_selection() {
            let (_, b) = self.sel_range();
            self.move_to(b, false);
            return;
        }
        let t = if word {
            self.word_right(self.caret)
        } else {
            (self.caret + 1).min(self.chars.len())
        };
        self.move_to(t, extend);
    }

    pub fn home(&mut self, font: &FontVec, width: f32, doc: bool, extend: bool) {
        self.goal_x = None;
        if doc {
            return self.move_to(0, extend);
        }
        let lines = self.layout(font, width);
        let k = self.line_of(&lines, self.caret);
        self.move_to(lines[k].start, extend);
    }

    pub fn end(&mut self, font: &FontVec, width: f32, doc: bool, extend: bool) {
        self.goal_x = None;
        if doc {
            let n = self.chars.len();
            return self.move_to(n, extend);
        }
        let lines = self.layout(font, width);
        let k = self.line_of(&lines, self.caret);
        let l = lines[k];
        let t = if l.hard {
            l.end
        } else {
            l.end.saturating_sub(1).max(l.start)
        };
        self.move_to(t, extend);
    }

    /// Move `dir` visual lines (negative = up), keeping the goal column.
    pub fn vertical(&mut self, font: &FontVec, width: f32, dir: i32, extend: bool) {
        let lines = self.layout(font, width);
        let (x, k) = self.caret_pos(font, &lines);
        let gx = *self.goal_x.get_or_insert(x);
        let target = k as i32 + dir;
        if target < 0 {
            self.move_to(0, extend);
            return;
        }
        if target as usize >= lines.len() {
            let n = self.chars.len();
            self.move_to(n, extend);
            return;
        }
        let idx = self.index_at(font, &lines, gx, target as f32 * LINE_H + LINE_H / 2.0);
        self.move_to(idx, extend);
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.chars.len();
        self.goal_x = None;
    }

    pub fn select_word_at(&mut self, idx: usize) {
        let n = self.chars.len();
        let i = idx.min(n);
        let (mut a, mut b) = (i, i);
        if i < n && is_word(self.chars[i]) || (i > 0 && is_word(self.chars[i - 1])) {
            while a > 0 && is_word(self.chars[a - 1]) {
                a -= 1;
            }
            while b < n && is_word(self.chars[b]) {
                b += 1;
            }
        } else if i < n {
            b = i + 1;
        }
        self.anchor = a;
        self.caret = b;
    }

    pub fn select_paragraph_at(&mut self, idx: usize) {
        let n = self.chars.len();
        let i = idx.min(n);
        let mut a = i;
        while a > 0 && self.chars[a - 1] != '\n' {
            a -= 1;
        }
        let mut b = i;
        while b < n && self.chars[b] != '\n' {
            b += 1;
        }
        self.anchor = a;
        self.caret = b;
    }

    pub fn set_anchor_caret(&mut self, anchor: usize, caret: usize) {
        self.anchor = anchor.min(self.chars.len());
        self.caret = caret.min(self.chars.len());
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    // ---------------- drawing ----------------

    /// Draw the visible lines inside (x, y, w, h). The caller covers any overflow above and
    /// below (header / todo block), so this only skips lines that are completely outside.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        pm: &mut Pixmap,
        font: &FontVec,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        scroll: f32,
        text_col: [u8; 3],
        subtle: [u8; 3],
        a: f32,
        caret_on: bool,
        placeholder: &str,
    ) {
        if self.chars.is_empty() {
            draw_text(
                pm,
                font,
                FONT_PX,
                x,
                y + LINE_H / 2.0,
                subtle,
                a,
                placeholder,
            );
        }
        let lines = self.layout(font, w);
        let (sa, sb) = self.sel_range();
        for (k, l) in lines.iter().enumerate() {
            let ly = y + k as f32 * LINE_H - scroll;
            // fully inside the viewport only (no clipping in the immediate-mode renderer)
            if ly < y - 0.5 || ly + LINE_H > y + h + 0.5 {
                continue;
            }
            let cy = ly + LINE_H / 2.0;
            let seg = |from: usize, to: usize| -> String { self.chars[from..to].iter().collect() };
            if self.has_selection()
                && sb > l.start
                && sa < l.end.max(l.start + 1)
                && !(sa >= l.end && l.end > l.start)
            {
                let a0 = sa.clamp(l.start, l.end);
                let b0 = sb.clamp(l.start, l.end);
                let before = seg(l.start, a0);
                let mid = seg(a0, b0);
                let after = seg(b0, l.end);
                let wb = text_width(font, FONT_PX, &before);
                let wm = text_width(font, FONT_PX, &mid);
                let nl = l.hard && sb > l.end && sa <= l.end;
                let ext = if nl { 4.0 } else { 0.0 };
                if wm + ext > 0.0 {
                    fill_rrect(
                        pm,
                        x + wb,
                        ly,
                        wm + ext,
                        LINE_H,
                        2.0,
                        rgba([0xd7, 0xe3, 0xf1], a),
                    );
                }
                draw_text(pm, font, FONT_PX, x, cy, text_col, a, &before);
                draw_text(pm, font, FONT_PX, x + wb, cy, [0x1b, 0x1c, 0x20], a, &mid);
                draw_text(pm, font, FONT_PX, x + wb + wm, cy, text_col, a, &after);
            } else {
                draw_text(pm, font, FONT_PX, x, cy, text_col, a, &seg(l.start, l.end));
            }
        }
        if caret_on && !self.has_selection() {
            let (cx, k) = self.caret_pos(font, &lines);
            let ly = y + k as f32 * LINE_H - scroll;
            if ly >= y - 1.0 && ly + LINE_H <= y + h + 1.0 {
                line(
                    pm,
                    x + cx,
                    ly + 1.0,
                    x + cx,
                    ly + LINE_H - 1.0,
                    1.2,
                    rgba(text_col, a),
                );
            }
        }
    }
}
