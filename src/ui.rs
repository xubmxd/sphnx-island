//! Tide-island typography: named text styles (size, weight, tracking) used for both
//! measuring and drawing, so layout and rendering always agree.
//! Roles (Text / Hero / Time) all resolve to the same Inter family; they stay separate here so
//! they can diverge later without touching the components.

use crate::gfx::*;
use tiny_skia::Pixmap;

#[derive(Clone, Copy)]
pub struct TextStyle {
    pub size: f32,
    pub weight: Weight,
    /// letter spacing in logical px
    pub tracking: f32,
}

const fn st(size: f32, weight: Weight, tracking: f32) -> TextStyle {
    TextStyle {
        size,
        weight,
        tracking,
    }
}

pub const BODY: f32 = 16.0;

/// Compact / expanded track title, workspace label, lyric line, text-only OSD.
pub const TRACK_TITLE: TextStyle = st(BODY, Weight::Semi, -0.15);
pub const WORKSPACE: TextStyle = st(BODY, Weight::Semi, -0.15);
pub const LYRIC: TextStyle = st(BODY, Weight::Semi, -0.15);
/// Artist / source: body - 2, Medium.
pub const ARTIST: TextStyle = st(BODY - 2.0, Weight::Medium, 0.0);
/// Played / total time: body - 4, Medium.
pub const TIMELINE: TextStyle = st(BODY - 4.0, Weight::Medium, 0.0);
/// Clock and time labels: body + 1, Bold.
pub const CLOCK: TextStyle = st(BODY + 1.0, Weight::Bold, -0.25);
// The Notch has no type of its own: it draws the same styles (the clock uses CLOCK) through the
// appearance projection, so text cannot end up out of proportion with the components beside it.
/// OSD percentage (Hero role).
pub const OSD_VALUE: TextStyle = st(20.0, Weight::Bold, -0.35);
/// Top bar module labels (workspaces, volume, battery, tray text).
pub const BAR_LABEL: TextStyle = st(13.0, Weight::Medium, 0.0);
/// Top bar media title.
pub const BAR_MEDIA: TextStyle = st(13.0, Weight::Semi, -0.1);
/// Top bar clock: slightly smaller than the pill clock so date + time fit comfortably.
pub const BAR_CLOCK: TextStyle = st(15.0, Weight::Bold, -0.2);
/// Compact Top Bar popover styles.
pub const BAR_APP: TextStyle = st(10.0, Weight::Bold, 0.4);
pub const BAR_SUMMARY: TextStyle = st(13.0, Weight::Semi, -0.1);
pub const BAR_BODY: TextStyle = st(11.5, Weight::Regular, 0.0);

pub fn width(f: &Fonts, s: &TextStyle, text: &str) -> f32 {
    set_tracking(s.tracking);
    let w = text_width(f.weight(s.weight).0, s.size, text);
    set_tracking(0.0);
    w
}

pub fn elide_to(f: &Fonts, s: &TextStyle, text: &str, max_w: f32) -> String {
    set_tracking(s.tracking);
    let r = elide(f.weight(s.weight).0, s.size, text, max_w);
    set_tracking(0.0);
    r
}

/// Left edge at `x`, vertically centered on `cy`. Returns the advance width.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    pm: &mut Pixmap,
    f: &Fonts,
    s: &TextStyle,
    x: f32,
    cy: f32,
    col: [u8; 3],
    a: f32,
    text: &str,
) -> f32 {
    set_tracking(s.tracking);
    let (font, fake) = f.weight(s.weight);
    let w = draw_text(pm, font, s.size, x, cy, col, a, text);
    if fake {
        draw_text(pm, font, s.size, x + 0.4, cy, col, a, text);
    }
    set_tracking(0.0);
    w
}

#[allow(clippy::too_many_arguments)]
pub fn centered(
    pm: &mut Pixmap,
    f: &Fonts,
    s: &TextStyle,
    cx: f32,
    cy: f32,
    col: [u8; 3],
    a: f32,
    text: &str,
) {
    let w = width(f, s, text);
    draw(pm, f, s, cx - w / 2.0, cy, col, a, text);
}
