//! Island appearance presets.
//!
//! Appearance owns presentation: container geometry, the top-attached panel shape, background
//! styling and the inset available to state content. Content rendering, interaction and animation
//! stay in `island.rs`. Adding a preset means adding a variant here (and its arm in `metrics` /
//! `style` / `draw_surface` / `clip_path`).

use crate::gfx::{rgba, rrect_path, tf};
use serde::{Deserialize, Serialize};
use tiny_skia::{Color, FillRule, Paint, Path, PathBuilder, Pixmap, Stroke};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// The original island appearance (compact floating pill, theme panel colour).
    Classic,
    /// macOS notch-inspired presentation: a black panel attached to the top screen edge, shared by
    /// every state. It is a small notch when resting and grows downward for expanded content.
    /// Written as `"notch"`; the draft name `"capsule"` in an existing config still loads.
    #[serde(alias = "capsule")]
    Notch,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance::Classic
    }
}

impl Appearance {
    pub const ALL: [Appearance; 2] = [Appearance::Classic, Appearance::Notch];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::Classic => "Classic",
            Appearance::Notch => "Notch",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }

    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    /// Attached to the very top edge (the layer margin is zero and the top edge is not rounded).
    pub fn top_attached(self) -> bool {
        matches!(self, Appearance::Notch)
    }
}

/// The resting notch. Layout stays in logical surface pixels and is projected onto the screen with
/// `NOTCH_SCALE` about the top centre; everything the island draws (panel, content, text, icons,
/// tray) goes through that one projection, so content stays crisp and nothing needs a second scale.
///
/// The resting box is Classic's clock pill, 1:1: `140 x 40`, radius 20 (a semicircular bottom). The
/// same height is the hard constraint, because that height is the layer's exclusive zone: anything
/// taller covers window content. `NOTCH_SCALE` is the projection factor and is `1.0` for exactly
/// that reason. A notch drawn smaller (a laptop-style notch, say) would be a notch most people
/// never notice, and shrinking the projection also shrinks every glyph with it.
pub const NOTCH_SCALE: f32 = 1.0;
pub const NOTCH_W: f32 = 140.0;
pub const NOTCH_H: f32 = 40.0;
/// Cap radius: half the resting height, so the bottom is a perfect semicircle.
#[cfg(test)]
pub const NOTCH_RADIUS: f32 = NOTCH_H / 2.0;

/// Screen height the notch occupies when resting: Classic's pill height. It is exactly the layer's
/// exclusive zone, so a resting island never overlays application windows; expanded panels may
/// hang below it while they are open, exactly like Classic's tall states do.
pub const NOTCH_ZONE: f32 = NOTCH_H * NOTCH_SCALE;

/// Padding of expanded content: one constant on every side, so Classic's content size is kept
/// exactly and nothing ends up off centre.
pub const PAD: f32 = 24.0;
/// Opaque near-black panel colour.
pub const NOTCH_BG: [u8; 3] = [6, 6, 8];
/// Slightly raised neutral card colour used for content cards inside the notch.
pub const NOTCH_CARD_BG: [u8; 3] = [18, 18, 22];

/// Resting status indicator in the notch's top-right corner. It is half a star: a 20 px ring, its
/// top at 6 px, clear of the time on the left.
pub const STATUS_INSET: f32 = 6.0;
pub const STATUS: f32 = 20.0;
/// Expanded panels embed the full 32 px status bubble in their right edge.
pub const STAR: f32 = 32.0;
pub const STAR_RIGHT: f32 = 16.0;

/// Logical -> screen projection about the top centre of the surface. Classic is the identity.
pub fn scale(preset: Appearance) -> f32 {
    match preset {
        Appearance::Classic => 1.0,
        Appearance::Notch => NOTCH_SCALE,
    }
}

/// Project a logical point, about the top-centre anchor of a `surf_w` wide surface.
pub fn to_screen_pt(preset: Appearance, x: f32, y: f32, surf_w: f32) -> (f32, f32) {
    let s = scale(preset);
    if (s - 1.0).abs() < 1e-6 {
        return (x, y);
    }
    let px = surf_w / 2.0;
    (px + (x - px) * s, y * s)
}

/// Project a logical rect to screen (logical surface) coordinates.
pub fn to_screen_rect(
    preset: Appearance,
    r: (f32, f32, f32, f32),
    surf_w: f32,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = r;
    let (sx, sy) = to_screen_pt(preset, x, y, surf_w);
    let s = scale(preset);
    (sx, sy, w * s, h * s)
}

/// Map a pointer position from screen coordinates back into the logical layout space.
pub fn to_logical_point(preset: Appearance, x: f64, y: f64, surf_w: f32) -> (f64, f64) {
    let s = scale(preset) as f64;
    if (s - 1.0).abs() < 1e-9 {
        return (x, y);
    }
    let px = surf_w as f64 / 2.0;
    (px + (x - px) / s, y / s)
}

/// Width available to content for a settled panel width (used where a layout compares the current
/// width against the final one, e.g. the lyrics line elision).
pub fn content_width(preset: Appearance, panel_w: f32) -> f32 {
    match preset {
        Appearance::Classic => panel_w,
        Appearance::Notch => (panel_w - 2.0 * PAD).max(0.0),
    }
}

/// Top-left of the resting status ring in the logical notch rect: inset from its top-right
/// corner and vertically centred, so the ring lines up with the time beside it.
pub fn status_pos(x: f32, y: f32, w: f32, h: f32, size: f32) -> (f32, f32) {
    (x + w - STATUS_INSET - size, y + ((h - size) / 2.0).max(0.0))
}

/// Top-left of the full-size bubble embedded in an expanded panel's right edge (vertically
/// centred).
pub fn star_pos(x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    (x + w - STAR_RIGHT - STAR, y + ((h - STAR) / 2.0).max(0.0))
}

/// A state whose layout carries its own padded surface (a card or picker) instead of being a
/// single row inside the pill. Those panels grow downward at the notch.
pub fn own_surface(st: crate::island::St) -> bool {
    use crate::island::St;
    matches!(
        st,
        St::Dashboard
            | St::OmniCalendar
            | St::Wallpaper
            | St::GifPicker
            | St::AgentChat
            | St::AppLauncher
            | St::Notifications
            | St::TimerSetup
    )
}

/// Style parameters derived from the active preset.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceStyle {
    pub bg: [u8; 3],
    pub bg_alpha: f32,
    pub border_alpha: f32,
    pub border_width: f32,
}

/// Apply the preset's geometric rules to a state's Classic size.
/// Classic keeps the size untouched. Notch:
/// * an entity with its own surface grows downward: `w + 2 * PAD x h + 2 * PAD`, so expanded panels
///   keep Classic's content proportions and always start below the notch;
/// * any other row is at least the resting notch: `max(notch, w) x max(40, h)`, so the resting
///   state is the notch and a row only grows sideways when its content needs the room.
pub fn metrics(preset: Appearance, w: f32, h: f32, r: f32, own_surface: bool) -> (f32, f32, f32) {
    match preset {
        Appearance::Classic => (w, h, r),
        Appearance::Notch if own_surface => {
            let pw = w + 2.0 * PAD;
            let ph = h + 2.0 * PAD;
            (pw, ph, (r + PAD).min(ph / 2.0).min(pw / 2.0))
        }
        Appearance::Notch => {
            let pw = w.max(NOTCH_W);
            let ph = h.max(NOTCH_H);
            (pw, ph, (r + (ph - h) / 2.0).min(ph / 2.0).min(pw / 2.0))
        }
    }
}

/// Content rect inside the animating panel rect. Classic is `anchors.fill`. Notch insets an
/// expanded panel by `PAD` on every side; compact states keep the notch box and centre their rows
/// inside it, so nothing jumps between the two appearances.
pub fn content_rect(
    preset: Appearance,
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
    expanded: bool,
) -> (f32, f32, f32, f32) {
    match preset {
        Appearance::Classic => (ax, ay, aw, ah),
        Appearance::Notch if expanded => (
            ax + PAD,
            ay + PAD,
            (aw - 2.0 * PAD).max(0.0),
            (ah - 2.0 * PAD).max(0.0),
        ),
        Appearance::Notch => (ax, ay, aw, ah),
    }
}

/// Solid background used by content covers/headers inside the container. Notch modules must use
/// the panel colour, not the theme's old panel slot, so scrolled content never leaves a tinted band.
pub fn surface_bg(preset: Appearance, base: [u8; 3]) -> [u8; 3] {
    match preset {
        Appearance::Classic => base,
        Appearance::Notch => NOTCH_BG,
    }
}

/// Raised card surface for panels stacked inside the container.
pub fn card_bg(preset: Appearance, base: [u8; 3]) -> [u8; 3] {
    match preset {
        Appearance::Classic => base,
        Appearance::Notch => NOTCH_CARD_BG,
    }
}

pub fn style(preset: Appearance, base: [u8; 3]) -> SurfaceStyle {
    match preset {
        Appearance::Classic => SurfaceStyle {
            bg: base,
            bg_alpha: 1.0,
            border_alpha: 0.08,
            border_width: 1.0,
        },
        // Opaque near-black panel, no border or decoration.
        Appearance::Notch => SurfaceStyle {
            bg: NOTCH_BG,
            bg_alpha: 1.0,
            border_alpha: 0.0,
            border_width: 0.0,
        },
    }
}

/// Notch shape: square top edge (it is attached to the screen edge), rounded bottom corners.
pub fn notch_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let r = r.max(0.0).min(w / 2.0).min(h);
    let k = 0.552_284_75 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x, y);
    pb.line_to(x + w, y);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.close();
    pb.finish()
}

/// Clip/mask path for the current preset.
pub fn clip_path(preset: Appearance, x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    match preset {
        Appearance::Classic => rrect_path(x, y, w, h, r),
        Appearance::Notch => notch_path(x, y, w, h, r),
    }
}

/// Draw the island's container background and border for the active preset.
pub fn draw_surface(
    preset: Appearance,
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    base: [u8; 3],
) {
    let st = style(preset, base);
    let fill: Color = rgba(st.bg, st.bg_alpha);
    let path = clip_path(preset, x, y, w, h, r);
    if let Some(p) = &path {
        let mut paint = Paint::default();
        paint.set_color(fill);
        paint.anti_alias = true;
        pm.fill_path(p, &paint, FillRule::Winding, tf(), None);
    }
    if preset == Appearance::Classic && st.border_alpha > 0.0 {
        stroke_rrect(
            pm,
            x + 0.5,
            y + 0.5,
            w - 1.0,
            h - 1.0,
            r,
            st.border_width,
            rgba([255, 255, 255], st.border_alpha),
        );
    }
}

fn stroke_rrect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, lw: f32, color: Color) {
    if let Some(p) = rrect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: lw,
            ..Stroke::default()
        };
        pm.stroke_path(&p, &paint, &stroke, tf(), None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::St;

    #[test]
    fn the_notch_rests_at_classics_geometry() {
        // The time fits the 140 px cap (14 px pad + ~46 px text), so the resting notch is exactly
        // Classic's clock pill: same height, same full-radius ends, same width.
        assert_eq!(
            metrics(Appearance::Notch, 140.0, 40.0, 20.0, false),
            (NOTCH_W, NOTCH_H, NOTCH_RADIUS)
        );
        // Even a narrow time (idle's 140 px row) never shrinks the notch below Classic's pill.
        assert_eq!(
            metrics(Appearance::Notch, 104.0, 40.0, 20.0, false),
            (NOTCH_W, NOTCH_H, NOTCH_RADIUS)
        );
        // It is drawn at that same size, not shrunk: 140 x 40 on screen, like Classic's clock pill.
        assert_eq!(scale(Appearance::Notch), 1.0);
        assert_eq!(
            (NOTCH_W * NOTCH_SCALE, NOTCH_H * NOTCH_SCALE),
            (140.0, 40.0)
        );
        assert_eq!(NOTCH_ZONE, 40.0);
        // A wider row grows sideways at the notch's height.
        assert_eq!(
            metrics(Appearance::Notch, 260.0, 40.0, 20.0, false),
            (260.0, 40.0, 20.0)
        );
        // A content-size row (OSD 60 px) keeps its own height.
        let (_, h, r) = metrics(Appearance::Notch, 300.0, 60.0, 30.0, false);
        assert_eq!((h, r), (60.0, 30.0));
        // Classic is untouched.
        assert_eq!(
            metrics(Appearance::Classic, 380.0, 336.0, 24.0, true),
            (380.0, 336.0, 24.0)
        );
        assert_eq!(
            metrics(Appearance::Classic, 220.0, 40.0, 20.0, false),
            (220.0, 40.0, 20.0)
        );
    }

    #[test]
    fn expanded_panels_keep_classics_content_size_below_the_notch() {
        // Dashboard 380 x 336 hosted in one padding all round: its content keeps 380 x 336.
        let (w, h, r) = metrics(Appearance::Notch, 380.0, 336.0, 24.0, true);
        assert_eq!((w, h), (428.0, 384.0));
        assert_eq!(r, 48.0_f32); // 24 + PAD
                                 // Calendar: the three 312 px cards plus one padding on each side.
        let (w, h, r) = metrics(Appearance::Notch, 348.0, 312.0, 24.0, true);
        assert_eq!((w, h, r), (396.0, 360.0, 48.0));
        // Every "own surface" state is hosted, every row is not.
        for st in [
            St::Dashboard,
            St::OmniCalendar,
            St::Wallpaper,
            St::GifPicker,
            St::AgentChat,
            St::AppLauncher,
            St::Notifications,
            St::TimerSetup,
        ] {
            assert!(own_surface(st), "{st:?} carries its own surface");
        }
        for st in [
            St::Idle,
            St::Omni,
            St::OmniExpanded,
            St::MusicExpanded,
            St::Visualizer,
            St::Power,
        ] {
            assert!(!own_surface(st), "{st:?} is a row");
        }
    }

    #[test]
    fn content_sits_in_the_notch_until_the_panel_expands() {
        // Compact: content keeps the notch box (centred rows do the rest).
        assert_eq!(
            content_rect(Appearance::Notch, 465.0, 0.0, 140.0, 40.0, false),
            (465.0, 0.0, 140.0, 40.0)
        );
        // Expanded: one padding all round, so the content is Classic-sized and centred.
        assert_eq!(
            content_rect(Appearance::Notch, 481.0, 0.0, 428.0, 384.0, true),
            (505.0, 24.0, 380.0, 336.0)
        );
        // Classic content still fills the animating island rect.
        assert_eq!(
            content_rect(Appearance::Classic, 10.0, 0.0, 140.0, 40.0, true),
            (10.0, 0.0, 140.0, 40.0)
        );
        // Inside a settled panel, the content is horizontally centred.
        let (x, _, w, _) = content_rect(Appearance::Notch, 481.0, 0.0, 428.0, 384.0, true);
        assert!((x - 481.0 - 24.0).abs() < 1e-4);
        assert!((481.0 + 428.0 - x - w - 24.0).abs() < 1e-4);
        // Inside a settled panel the content is also vertically centred in it.
        let (_, y, _, ch) = content_rect(Appearance::Notch, 481.0, 0.0, 428.0, 384.0, true);
        assert!((y - 24.0).abs() < 1e-4);
        assert!((384.0 - y - ch - 24.0).abs() < 1e-4);
        // Premium dynamic-island size, drawn 1:1: 428 x 384 on screen around Classic's 380 x 336.
        let (w, h, _) = metrics(Appearance::Notch, 380.0, 336.0, 24.0, true);
        assert_eq!((w * NOTCH_SCALE, h * NOTCH_SCALE), (428.0, 384.0));
    }

    #[test]
    fn the_status_indicator_never_collides_with_the_content() {
        // The resting ring sits in the notch's right corner (radius NOTCH_RADIUS, half its height,
        // so the bottom is a perfect semicircle), inside its clip.
        let (bx, by) = status_pos(465.0, 0.0, NOTCH_W, NOTCH_H, STATUS);
        assert_eq!(
            (bx, by),
            (
                465.0 + NOTCH_W - STATUS_INSET - STATUS,
                (NOTCH_H - STATUS) / 2.0
            )
        );
        assert!(bx + STATUS <= 465.0 + NOTCH_W && by + STATUS <= NOTCH_H);
        // Vertically centred on the time, not pinned to the top edge.
        assert!((by + STATUS / 2.0 - NOTCH_H / 2.0).abs() < 1e-4);
        // The expanded star is embedded in the panel's right edge, vertically centred.
        assert_eq!(
            star_pos(481.0, 0.0, 428.0, 384.0),
            (481.0 + 428.0 - STAR_RIGHT - STAR, 176.0)
        );
        // The time is not covered by the ring, but stays inside the notch.
        let time = 46.0; // ~ HH:MM at 17 px Bold
        let cx = 465.0 + NOTCH_W / 2.0;
        assert!(cx + time / 2.0 < bx, "the time ends before the ring starts");
        assert!(
            cx - time / 2.0 >= 465.0 + STATUS_INSET - 1e-4,
            "the time stays off the edge"
        );
    }

    #[test]
    fn the_notch_is_a_black_top_attached_panel_with_rounded_bottom_only() {
        let base = [32, 33, 40];
        let classic = style(Appearance::Classic, base);
        let notch = style(Appearance::Notch, base);
        assert_eq!(classic.bg, base);
        assert_eq!(notch.bg, NOTCH_BG);
        assert_eq!(notch.bg_alpha, 1.0);
        assert_eq!(notch.border_alpha, 0.0);
        assert!(Appearance::Notch.top_attached());
        assert!(!Appearance::Classic.top_attached());
        // Content covers/cards use neutral panel colours in Notch, theme colours in Classic.
        let themed = [11, 27, 14];
        assert_eq!(surface_bg(Appearance::Notch, themed), NOTCH_BG);
        assert_eq!(card_bg(Appearance::Notch, themed), NOTCH_CARD_BG);
        assert_eq!(surface_bg(Appearance::Classic, themed), themed);
        assert_eq!(card_bg(Appearance::Classic, themed), themed);

        let mut pm = Pixmap::new(500, 240).unwrap();
        draw_surface(
            Appearance::Notch,
            &mut pm,
            50.0,
            0.0,
            400.0,
            172.0,
            28.0,
            base,
        );
        let px = |x: u32, y: u32| {
            let i = ((y * pm.width() + x) * 4) as usize;
            let d = pm.data();
            [d[i], d[i + 1], d[i + 2], d[i + 3]]
        };
        // Top corners are square and attached: opaque black right up to the edge.
        assert_eq!(px(51, 0)[3], 255);
        assert_eq!(px(448, 0)[3], 255);
        assert_eq!(&px(51, 0)[..3], &[6, 6, 8]);
        // Bottom corners are rounded away.
        assert_eq!(px(50, 171)[3], 0);
        assert_eq!(px(449, 171)[3], 0);
        // Bottom centre is filled.
        assert_eq!(px(250, 171)[3], 255);
    }

    #[test]
    fn the_notch_draws_at_classic_size_and_maps_input_back() {
        assert_eq!(scale(Appearance::Classic), 1.0);
        assert_eq!(scale(Appearance::Notch), 1.0);
        // 140 x 40 logical is 140 x 40 on screen: the notch is drawn, not shrunk, and it is the
        // height of Classic's clock pill, which is also the layer's exclusive zone.
        let screen = to_screen_rect(Appearance::Notch, (430.0, 0.0, 140.0, 40.0), 1000.0);
        assert_eq!(screen, (430.0, 0.0, 140.0, 40.0));
        assert_eq!(screen.3, NOTCH_ZONE);
        // An expanded dashboard hangs below the resting notch, like Classic's own panels.
        let dash = to_screen_rect(Appearance::Notch, (481.0, 0.0, 428.0, 384.0), 1000.0);
        assert_eq!((dash.2, dash.3), (428.0, 384.0));
        assert!(dash.3 > NOTCH_ZONE);
        // Pointer mapping is the exact inverse (the identity here, but it must stay paired with
        // `to_screen_rect` if the projection ever changes).
        assert_eq!(
            to_logical_point(Appearance::Notch, 500.0, 30.0, 1000.0),
            (500.0, 30.0)
        );
        assert_eq!(
            to_screen_rect(Appearance::Classic, (10.0, 2.0, 30.0, 40.0), 1000.0),
            (10.0, 2.0, 30.0, 40.0)
        );
    }

    #[test]
    fn presets_cycle_and_keep_classic_default() {
        assert_eq!(Appearance::default(), Appearance::Classic);
        assert_eq!(Appearance::Classic.next(), Appearance::Notch);
        assert_eq!(Appearance::Notch.next(), Appearance::Classic);
        let c: Appearance = serde_json::from_str("\"notch\"").unwrap();
        assert_eq!(c, Appearance::Notch);
        assert_eq!(
            serde_json::to_string(&Appearance::Notch).unwrap(),
            "\"notch\""
        );
    }
}
