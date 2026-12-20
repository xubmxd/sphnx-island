//! Shared single-line text editing: caret, selection, word jumps, clipboard.
//! Models keep their own `String`; this holds the caret/anchor and mutates the text.

use crate::gfx::text_width;
use ab_glyph::FontVec;
use smithay_client_toolkit::seat::keyboard::Keysym;

pub struct LineEdit {
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub max_chars: usize,
}

impl LineEdit {
    pub fn new(max_chars: usize) -> Self {
        LineEdit {
            cursor: 0,
            anchor: None,
            max_chars,
        }
    }

    pub fn reset(&mut self) {
        self.cursor = 0;
        self.anchor = None;
    }

    /// Put the caret at the end of `text` and clear the selection.
    pub fn to_end(&mut self, text: &str) {
        self.cursor = text.chars().count();
        self.anchor = None;
    }

    pub fn clamp(&mut self, text: &str) {
        let len = text.chars().count();
        self.cursor = self.cursor.min(len);
        self.anchor = self.anchor.map(|a| a.min(len));
    }

    pub fn selection(&self, text: &str) -> Option<(usize, usize)> {
        let len = text.chars().count();
        let a = self.anchor?.min(len);
        let c = self.cursor.min(len);
        if a == c {
            None
        } else {
            Some((a.min(c), a.max(c)))
        }
    }

    fn byte_at(text: &str, idx: usize) -> usize {
        text.char_indices().nth(idx).map(|(b, _)| b).unwrap_or(text.len())
    }

    fn delete_range(&mut self, text: &mut String, a: usize, b: usize) {
        let (a, b) = (a.min(b), a.max(b));
        let ba = Self::byte_at(text, a);
        let bb = Self::byte_at(text, b);
        text.replace_range(ba..bb, "");
        self.cursor = a;
        self.anchor = None;
    }

    fn delete_selection(&mut self, text: &mut String) -> bool {
        if let Some((a, b)) = self.selection(text) {
            self.delete_range(text, a, b);
            true
        } else {
            false
        }
    }

    pub fn insert(&mut self, text: &mut String, add: &str) -> bool {
        let add: String = add.chars().filter(|c| !c.is_control()).collect();
        if add.is_empty() {
            return false;
        }
        self.delete_selection(text);
        let cur = self.cursor.min(text.chars().count());
        let len = text.chars().count();
        let room = self.max_chars.saturating_sub(len);
        if room == 0 {
            self.cursor = cur;
            return false;
        }
        let add: String = add.chars().take(room).collect();
        let n = add.chars().count();
        let b = Self::byte_at(text, cur);
        text.insert_str(b, &add);
        self.cursor = cur + n;
        self.anchor = None;
        true
    }

    /// Handle a line-editing key. Returns `Some(changed)` when the key was consumed,
    /// `None` for keys the caller should interpret (Enter/Escape/Up/Down/Tab...).
    pub fn handle(
        &mut self,
        text: &mut String,
        sym: Keysym,
        utf8: Option<&str>,
        ctrl: bool,
        shift: bool,
    ) -> Option<bool> {
        let len = text.chars().count();
        self.clamp(text);
        let cur = self.cursor;
        let mut changed = false;
        match sym {
            Keysym::Left => {
                let next = if ctrl {
                    prev_word(text, cur)
                } else if let Some((a, _)) = self.selection(text).filter(|_| !shift) {
                    a
                } else {
                    cur.saturating_sub(1)
                };
                if shift {
                    self.anchor.get_or_insert(cur);
                } else {
                    self.anchor = None;
                }
                self.cursor = next;
            }
            Keysym::Right => {
                let next = if ctrl {
                    next_word(text, cur)
                } else if let Some((_, b)) = self.selection(text).filter(|_| !shift) {
                    b
                } else {
                    (cur + 1).min(len)
                };
                if shift {
                    self.anchor.get_or_insert(cur);
                } else {
                    self.anchor = None;
                }
                self.cursor = next;
            }
            Keysym::Home => {
                if shift {
                    self.anchor.get_or_insert(cur);
                } else {
                    self.anchor = None;
                }
                self.cursor = 0;
            }
            Keysym::End => {
                if shift {
                    self.anchor.get_or_insert(cur);
                } else {
                    self.anchor = None;
                }
                self.cursor = len;
            }
            Keysym::BackSpace => {
                if !self.delete_selection(text) {
                    let a = if ctrl { prev_word(text, cur) } else { cur.saturating_sub(1) };
                    if a < cur {
                        self.delete_range(text, a, cur);
                        changed = true;
                    }
                } else {
                    changed = true;
                }
            }
            Keysym::Delete => {
                if !self.delete_selection(text) {
                    let b = if ctrl { next_word(text, cur) } else { (cur + 1).min(len) };
                    if b > cur {
                        self.delete_range(text, cur, b);
                        changed = true;
                    }
                } else {
                    changed = true;
                }
            }
            Keysym::a | Keysym::A if ctrl => {
                self.anchor = Some(0);
                self.cursor = len;
            }
            Keysym::c | Keysym::C if ctrl => {
                if let Some((a, b)) = self.selection(text) {
                    let s: String = text.chars().skip(a).take(b - a).collect();
                    crate::sys::clipboard_set(&s);
                }
            }
            Keysym::x | Keysym::X if ctrl => {
                if let Some((a, b)) = self.selection(text) {
                    let s: String = text.chars().skip(a).take(b - a).collect();
                    crate::sys::clipboard_set(&s);
                    self.delete_range(text, a, b);
                    changed = true;
                }
            }
            Keysym::v | Keysym::V if ctrl => {
                if let Some(t) = crate::sys::clipboard_get() {
                    changed = self.insert(text, &t);
                }
            }
            Keysym::u | Keysym::U if ctrl => {
                if cur > 0 {
                    self.delete_range(text, 0, cur);
                    changed = true;
                }
            }
            Keysym::k | Keysym::K if ctrl => {
                if cur < len {
                    self.delete_range(text, cur, len);
                    changed = true;
                }
            }
            Keysym::w | Keysym::W if ctrl => {
                if !self.delete_selection(text) {
                    let a = prev_word(text, cur);
                    if a < cur {
                        self.delete_range(text, a, cur);
                        changed = true;
                    }
                } else {
                    changed = true;
                }
            }
            _ => {
                if ctrl {
                    return Some(false);
                }
                let t = utf8?;
                changed = self.insert(text, t);
            }
        }
        Some(changed)
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn prev_word(s: &str, cur: usize) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let mut i = cur.min(chars.len());
    while i > 0 && !is_word(chars[i - 1]) {
        i -= 1;
    }
    while i > 0 && is_word(chars[i - 1]) {
        i -= 1;
    }
    i
}

pub fn next_word(s: &str, cur: usize) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let mut i = cur.min(chars.len());
    while i < chars.len() && is_word(chars[i]) {
        i += 1;
    }
    while i < chars.len() && !is_word(chars[i]) {
        i += 1;
    }
    i
}

/// Visible character range `[start, end)` keeping `cursor` in view within `max_w`.
pub fn visible_range(
    chars: &[char],
    cursor: usize,
    font: &FontVec,
    px: f32,
    max_w: f32,
) -> (usize, usize) {
    let len = chars.len();
    let cursor = cursor.min(len);
    let width = |a: usize, b: usize| -> f32 {
        if a >= b {
            0.0
        } else {
            let s: String = chars[a..b].iter().collect();
            text_width(font, px, &s)
        }
    };
    let mut start = 0usize;
    while start < cursor && width(start, cursor) > (max_w - 2.0).max(1.0) {
        start += 1;
    }
    let mut end = cursor.max(start);
    while end < len && width(start, end + 1) <= max_w {
        end += 1;
    }
    if end <= start && start < len {
        end = start + 1;
    }
    (start, end)
}

/// Width of `chars[a..b]` at `px`.
pub fn width_range(chars: &[char], a: usize, b: usize, font: &FontVec, px: f32) -> f32 {
    if a >= b {
        return 0.0;
    }
    let s: String = chars[a..b].iter().collect();
    text_width(font, px, &s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_delete_and_select_all() {
        let mut e = LineEdit::new(64);
        let mut t = String::new();
        e.insert(&mut t, "hello brave world");
        e.handle(&mut t, Keysym::BackSpace, None, true, false);
        assert_eq!(t, "hello brave ");
        e.handle(&mut t, Keysym::a, None, true, false);
        assert_eq!(e.selection(&t), Some((0, t.chars().count())));
        e.handle(&mut t, Keysym::BackSpace, None, false, false);
        assert_eq!(t, "");
        e.insert(&mut t, "abc def");
        e.handle(&mut t, Keysym::Left, None, true, false);
        assert_eq!(e.cursor, 4);
        e.handle(&mut t, Keysym::Right, None, true, false);
        assert_eq!(e.cursor, 7);
    }
}
