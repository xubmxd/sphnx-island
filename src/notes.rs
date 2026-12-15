//! Calendar notes: ~/.config/quickshell/calendar-notes.json (same file as the QML shell).
//! { "2026-10-04": "buy milk\n- [ ] call dentist\n- [x] pay rent" }
//! Todos are inline: "- [ ] task" open, "- [x] task" done. Loaded only while the calendar is
//! open and dropped afterwards (memory).

use std::collections::BTreeMap;
use std::time::SystemTime;

pub fn date_key(y: i32, m0: u32, d: u32) -> String {
    format!("{}-{:02}-{:02}", y, m0 + 1, d)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Todo {
    pub line: usize,
    pub checked: bool,
    pub text: String,
}

/// `^\s*-\s*\[(\s|x|X)\]\s?(.*)$`
fn parse_todo_line(l: &str) -> Option<(bool, String)> {
    let t = l
        .trim_start()
        .strip_prefix('-')?
        .trim_start()
        .strip_prefix('[')?;
    let mut it = t.chars();
    let c = it.next()?;
    if !(c.is_whitespace() || c == 'x' || c == 'X') {
        return None;
    }
    let rest = it.as_str().strip_prefix(']')?;
    let rest = rest.strip_prefix(char::is_whitespace).unwrap_or(rest);
    Some((c == 'x' || c == 'X', rest.to_string()))
}

pub fn parse_todos(text: &str) -> Vec<Todo> {
    text.split('\n')
        .enumerate()
        .filter_map(|(i, l)| {
            parse_todo_line(l).map(|(checked, text)| Todo {
                line: i,
                checked,
                text,
            })
        })
        .collect()
}

pub fn open_count(todos: &[Todo]) -> usize {
    todos.iter().filter(|t| !t.checked).count()
}

/// Flip the checkbox on `line`; returns the new text (unchanged if the line is not a todo).
pub fn toggle_todo_text(text: &str, line: usize) -> String {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if let Some(l) = lines.get_mut(line) {
        if parse_todo_line(l).is_some() {
            if let Some(open) = l.find('[') {
                let inner = open + 1;
                if let Some(ch) = l[inner..].chars().next() {
                    let checked = ch == 'x' || ch == 'X';
                    let new = if checked { ' ' } else { 'x' };
                    l.replace_range(inner..inner + ch.len_utf8(), &new.to_string());
                }
            }
        }
    }
    lines.join("\n")
}

/// Single-line preview with todo markers stripped: "hey! · Finish Axiom".
pub fn plain_snippet(text: &str, max: usize) -> String {
    let mut clean: Vec<String> = Vec::new();
    for l in text.split('\n') {
        let t = match parse_todo_line(l) {
            Some((_, rest)) => rest,
            None => l.to_string(),
        };
        let t = t.trim().to_string();
        if !t.is_empty() {
            clean.push(t);
        }
    }
    let raw = clean.join(" · ");
    if raw.chars().count() <= max {
        raw
    } else {
        let mut s: String = raw.chars().take(max.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

pub struct NotesStore {
    path: String,
    map: BTreeMap<String, String>,
    pub dirty: bool,
    mtime: Option<SystemTime>,
}

impl NotesStore {
    pub fn new() -> Self {
        let home = std::env::var("HOME").unwrap_or_default();
        NotesStore {
            path: format!("{home}/.config/quickshell/calendar-notes.json"),
            map: BTreeMap::new(),
            dirty: false,
            mtime: None,
        }
    }

    fn file_mtime(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok()
    }

    pub fn load(&mut self) {
        self.map = BTreeMap::new();
        self.dirty = false;
        self.mtime = self.file_mtime();
        let Ok(raw) = std::fs::read_to_string(&self.path) else {
            return;
        };
        if raw.trim().is_empty() {
            return;
        }
        if let Ok(serde_json::Value::Object(o)) = serde_json::from_str::<serde_json::Value>(&raw) {
            for (k, v) in o {
                if let serde_json::Value::String(s) = v {
                    self.map.insert(k, s);
                }
            }
        }
    }

    /// Drop everything (call after `flush`).
    pub fn unload(&mut self) {
        self.map = BTreeMap::new();
        self.dirty = false;
    }

    /// True when another program changed the file and there are no unsaved edits (reloaded).
    pub fn reload_if_external(&mut self) -> bool {
        if self.dirty {
            return false;
        }
        let m = self.file_mtime();
        if m != self.mtime {
            self.load();
            return true;
        }
        false
    }

    pub fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let Ok(mut s) = serde_json::to_string_pretty(&self.map) else {
            return;
        };
        s.push('\n');
        if let Some(dir) = std::path::Path::new(&self.path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = format!("{}.tmp", self.path);
        if std::fs::write(&tmp, s).is_ok() && std::fs::rename(&tmp, &self.path).is_ok() {
            self.mtime = self.file_mtime();
        }
    }

    pub fn note_for(&self, key: &str) -> String {
        self.map.get(key).cloned().unwrap_or_default()
    }

    pub fn has_note(&self, key: &str) -> bool {
        self.map
            .get(key)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    }

    pub fn set_note(&mut self, key: &str, text: &str) {
        if text.trim().is_empty() {
            if self.map.remove(key).is_none() {
                return;
            }
        } else {
            if self.map.get(key).map(|v| v == text).unwrap_or(false) {
                return;
            }
            self.map.insert(key.to_string(), text.to_string());
        }
        self.dirty = true;
    }

    pub fn open_todo_count(&self, key: &str) -> usize {
        open_count(&parse_todos(&self.note_for(key)))
    }

    /// Sorted keys with notes strictly after `today` (today is not upcoming).
    pub fn upcoming(&self, today: &str, limit: usize) -> Vec<String> {
        self.map
            .iter()
            .filter(|(k, v)| k.as_str() > today && !v.trim().is_empty())
            .map(|(k, _)| k.clone())
            .take(limit)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_todos() {
        let t = parse_todos("hi\n- [ ] a\n  -[x] b\n- [X]c");
        assert_eq!(t.len(), 3);
        assert!(!t[0].checked);
        assert_eq!(t[0].line, 1);
        assert!(t[1].checked);
        assert_eq!(t[1].text, "b");
        assert!(t[2].checked);
        assert_eq!(t[2].text, "c");
        assert_eq!(open_count(&t), 1);
    }

    #[test]
    fn toggles_one_line() {
        let s = "a\n- [ ] x\n- [x] y";
        let n = toggle_todo_text(s, 1);
        assert_eq!(n, "a\n- [x] x\n- [x] y");
        assert_eq!(toggle_todo_text(&n, 2), "a\n- [x] x\n- [ ] y");
        assert_eq!(toggle_todo_text(s, 0), s);
    }

    #[test]
    fn snippet_strips_todo_markers() {
        assert_eq!(
            plain_snippet("hey!\n- [ ] Finish Axiom", 40),
            "hey! · Finish Axiom"
        );
        assert_eq!(plain_snippet("abcdefghij", 5), "abcd…");
    }

    #[test]
    fn date_keys_match_the_qml_format() {
        assert_eq!(date_key(2026, 9, 4), "2026-10-04");
    }
}
