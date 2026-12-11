//! Countdown timer model. Uses an absolute end time, so no drift.

use std::time::{Duration, Instant};

pub struct TimerModel {
    pub total: i64,
    pub remaining: i64,
    pub running: bool,
    pub finished: bool,
    pub started: bool,
    pub ends_at: Option<Instant>,
    // setup screen fields
    pub h: String,
    pub m: String,
    /// 0 = none, 1 = hours, 2 = minutes
    pub focus: u8,
}

pub fn fmt(secs: i64) -> String {
    let s = secs.max(0);
    format!("{:02}:{:02}", s / 60, s % 60)
}

impl TimerModel {
    pub fn new() -> Self {
        TimerModel {
            total: 300,
            remaining: 300,
            running: false,
            finished: false,
            started: false,
            ends_at: None,
            h: "0".into(),
            m: "5".into(),
            focus: 0,
        }
    }

    pub fn has_session(&self) -> bool {
        self.started || self.finished
    }

    /// Seconds left right now (ceil while running).
    pub fn remaining_now(&self) -> i64 {
        match (self.running, self.ends_at) {
            (true, Some(e)) => {
                let left = e.saturating_duration_since(Instant::now());
                let ms = left.as_millis() as i64;
                (ms + 999) / 1000
            }
            _ => self.remaining,
        }
    }

    /// Milliseconds until the displayed second changes.
    pub fn ms_to_next_second(&self) -> u64 {
        match self.ends_at {
            Some(e) => {
                let left = e.saturating_duration_since(Instant::now());
                let sub = left.subsec_millis() as u64;
                (if sub == 0 { 1000 } else { sub }) + 5
            }
            None => 1000,
        }
    }

    /// Update `remaining`; returns true when the timer just finished.
    pub fn refresh(&mut self) -> bool {
        if self.running {
            let r = self.remaining_now();
            self.remaining = r;
            if r <= 0 {
                self.remaining = 0;
                self.running = false;
                self.finished = true;
                self.ends_at = None;
                return true;
            }
        }
        false
    }

    pub fn start(&mut self) {
        self.remaining = self.total;
        self.running = true;
        self.started = true;
        self.finished = false;
        self.ends_at = Some(Instant::now() + Duration::from_secs(self.total.max(1) as u64));
    }

    pub fn pause(&mut self) {
        self.remaining = self.remaining_now();
        self.running = false;
        self.ends_at = None;
    }

    pub fn resume(&mut self) {
        if !self.finished && self.remaining > 0 {
            self.running = true;
            self.ends_at = Some(Instant::now() + Duration::from_secs(self.remaining as u64));
        }
    }

    pub fn add_minute(&mut self) {
        self.total += 60;
        if !self.finished {
            self.remaining = self.remaining_now() + 60;
            if self.running {
                self.ends_at = Some(Instant::now() + Duration::from_secs(self.remaining as u64));
            }
        }
    }

    pub fn cancel(&mut self) {
        self.running = false;
        self.finished = false;
        self.started = false;
        self.ends_at = None;
        self.remaining = self.total;
    }

    pub fn set_preset(&mut self, minutes: i64) {
        self.total = minutes * 60;
        self.remaining = self.total;
        self.sync_fields();
    }

    pub fn apply_custom(&mut self) {
        let h: i64 = self.h.parse().unwrap_or(0).min(23);
        let m: i64 = self.m.parse().unwrap_or(0).min(59);
        let t = h * 3600 + m * 60;
        if t <= 0 {
            return;
        }
        self.total = t;
        self.remaining = t;
    }

    /// Start button pressed while a field is still being edited: take its value first.
    pub fn apply_custom_if_focused(&mut self) {
        if self.focus != 0 {
            self.apply_custom();
            self.focus = 0;
        }
    }

    pub fn sync_fields(&mut self) {
        self.h = (self.total / 3600).to_string();
        self.m = ((self.total % 3600) / 60).to_string();
    }
}
