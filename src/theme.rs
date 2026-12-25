//! Theme colours: pywal's ~/.cache/wal/colors.json (polled by mtime, no inotify), with the
//! static Tide Island fallback palette (`color-scheme.md`) when pywal is disabled or its file
//! is missing. Entries map onto pywal's color0..color15 slots.

use std::time::SystemTime;

pub type Rgb = [u8; 3];

pub struct Theme {
    pub c: [Rgb; 16],
    /// `false` keeps the Tide fallback colours even when a pywal file exists.
    pywal: bool,
    path: String,
    mtime: Option<SystemTime>,
}

/// Static Tide Island fallback palette (dark glass). Only the slots the UI actually reads are
/// meaningful; the rest mirror the nearest semantic token so nothing regresses to a stray colour.
///
/// The panel is a darker variant of Tide's `#202125` charcoal: the shell is drawn opaque here
/// (Tide composites its panel with island opacity + blur), so the raw token looked lighter than
/// the near-black content behind it.
const TIDE: [&str; 16] = [
    "#131417", // panel background (near-black charcoal)
    "#ff3b30", // danger
    "#34c759", // success
    "#ffcc00", // warning
    "#0a84ff", // accent
    "#6ea8ff", // accent soft
    "#73d4ff", // teal / active outline
    "#7f828a", // text tertiary
    "#b6b6bf", // text secondary
    "#ff7c72", // error
    "#34c759", // success (bright variant)
    "#ffcc00", // warning (bright variant)
    "#6ea8ff", // accent soft (bright variant)
    "#73d4ff", // teal (bright variant)
    "#6ea8ff", // accent soft (bright variant)
    "#f5f5f7", // text primary
];

pub fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if s.len() < 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

impl Theme {
    pub fn new() -> Self {
        let home = std::env::var("HOME").unwrap_or_default();
        let mut t = Theme {
            c: [[0; 3]; 16],
            pywal: true,
            path: format!("{home}/.cache/wal/colors.json"),
            mtime: None,
        };
        t.set_defaults();
        t.reload();
        t
    }

    /// Whether the pywal palette is currently enabled.
    pub fn pywal_enabled(&self) -> bool {
        self.pywal
    }

    /// Switch between pywal and the Tide palette. Returns true when the colours changed.
    pub fn set_pywal(&mut self, on: bool) -> bool {
        if self.pywal == on {
            return false;
        }
        self.pywal = on;
        self.reload();
        true
    }

    fn set_defaults(&mut self) {
        for (i, h) in TIDE.iter().enumerate() {
            self.c[i] = parse_hex(h).unwrap();
        }
    }

    fn reload(&mut self) {
        self.mtime = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        self.set_defaults();
        if !self.pywal {
            return;
        }
        let Ok(text) = std::fs::read_to_string(&self.path) else {
            return;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
            return;
        };
        let Some(colors) = v.get("colors") else {
            return;
        };
        for i in 0..16 {
            if let Some(rgb) = colors
                .get(format!("color{i}"))
                .and_then(|x| x.as_str())
                .and_then(parse_hex)
            {
                self.c[i] = rgb;
            }
        }
    }

    /// Returns true when the file changed and colors were reloaded.
    pub fn poll(&mut self) -> bool {
        let m = std::fs::metadata(&self.path)
            .and_then(|m| m.modified())
            .ok();
        if m != self.mtime {
            if self.pywal {
                self.reload();
                true
            } else {
                // pywal is off: remember the new mtime so it cannot trigger redraws
                self.mtime = m;
                false
            }
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pywal_off_uses_tide_palette() {
        let mut t = Theme::new();
        assert!(t.set_pywal(false));
        assert_eq!(t.c[0], [0x13, 0x14, 0x17]);
        assert_eq!(t.c[4], [10, 132, 255]);
        assert_eq!(t.c[8], [0xb6, 0xb6, 0xbf]);
        assert_eq!(t.c[15], [0xf5, 0xf5, 0xf7]);
        assert!(!t.set_pywal(false));
    }
}
