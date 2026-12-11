//! Calendar notes model: store + editor + selection + left-card (Today / Upcoming) data.

use crate::editor::Editor;
use crate::notes::*;
use crate::timeinfo::Now;

pub struct CalModel {
    pub notes: NotesStore,
    pub editor: Editor,
    /// selected day of the shown month (note card is open while Some)
    pub sel_day: Option<u32>,
    pub open: bool,
    // left card
    pub has_left: bool,
    pub left_today: bool,
    pub left_keys: Vec<String>,
    // timers (generations)
    pub caret_on: bool,
    pub blink_gen: u64,
    pub save_gen: u64,
    pub unload_gen: u64,
}

impl CalModel {
    pub fn new() -> Self {
        CalModel {
            notes: NotesStore::new(),
            editor: Editor::new(),
            sel_day: None,
            open: false,
            has_left: false,
            left_today: false,
            left_keys: Vec::new(),
            caret_on: true,
            blink_gen: 0,
            save_gen: 0,
            unload_gen: 0,
        }
    }

    pub fn today_key(now: &Now) -> String {
        date_key(now.year, now.mon, now.mday)
    }

    pub fn open_calendar(&mut self, now: &Now) {
        self.unload_gen += 1;
        if !self.open {
            self.notes.load();
            self.open = true;
        }
        self.sel_day = None;
        self.refresh_left(now);
    }

    /// Flush + drop the selection right away; `unload()` frees memory after the fade-out.
    pub fn leave_calendar(&mut self) {
        self.notes.flush();
        self.sel_day = None;
        self.caret_on = false;
        self.blink_gen += 1;
    }

    pub fn unload(&mut self) {
        self.notes.flush();
        self.notes.unload();
        self.editor.clear_all();
        self.sel_day = None;
        self.open = false;
        self.has_left = false;
        self.left_today = false;
        self.left_keys = Vec::new();
    }

    /// Today has open todos -> "Today" (only today's note); else "Upcoming" (next 14 notes).
    pub fn refresh_left(&mut self, now: &Now) {
        let today = Self::today_key(now);
        let today_todos = self.notes.open_todo_count(&today) > 0;
        let upcoming = self.notes.upcoming(&today, 14);
        self.left_today = today_todos;
        self.has_left = today_todos || !upcoming.is_empty();
        self.left_keys = if today_todos { vec![today] } else { upcoming };
    }

    /// Flat list (key, todo line) in the order the left card draws its checkbox rows.
    pub fn left_todos(&self) -> Vec<(String, usize)> {
        let mut out = Vec::new();
        for k in &self.left_keys {
            for t in parse_todos(&self.notes.note_for(k)) {
                out.push((k.clone(), t.line));
            }
        }
        out
    }

    pub fn open_note(&mut self, key: &str, day: u32) {
        self.editor.set_text(&self.notes.note_for(key));
        self.sel_day = Some(day);
        self.caret_on = true;
    }

    /// Push the editor text into the store (autosave is scheduled by the caller).
    pub fn commit(&mut self, key: &str, now: &Now) {
        let t = self.editor.text();
        self.notes.set_note(key, &t);
        self.refresh_left(now);
    }
}
