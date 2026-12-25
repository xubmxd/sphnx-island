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
    /// A top-attached expanded panel whose sides flare outward into the screen's top edge through
    /// concave shoulders, with straight sides below and pronounced rounded bottom corners.
    #[serde(rename = "curved-notch")]
    CurvedNotch,
    /// Waybar-inspired persistent full-width top bar with workspace / media / clock / system
    /// modules; panels open as dropdown cards below the bar instead of morphing a centred pill.
    Bar,
    /// Top Bar layout with a floating translucent capsule silhouette, rounded side caps, a thin
    /// periwinkle outline and a raised center clock tab.
    #[serde(rename = "floating-bar")]
    Floating,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance::Classic
    }
}

impl Appearance {
    pub const ALL: [Appearance; 5] = [
        Appearance::Classic,
        Appearance::Notch,
        Appearance::CurvedNotch,
        Appearance::Bar,
        Appearance::Floating,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::Classic => "Classic",
            Appearance::Notch => "Notch",
            Appearance::CurvedNotch => "Curved Notch",
            Appearance::Bar => "Top Bar",
            Appearance::Floating => "Floating Bar",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|a| *a == self).unwrap_or(0)
    }

    /// Config / IPC name of the preset (matches the serialized config value).
    pub fn slug(self) -> &'static str {
        match self {
            Appearance::Classic => "classic",
            Appearance::Notch => "notch",
            Appearance::CurvedNotch => "curved-notch",
            Appearance::Bar => "bar",
            Appearance::Floating => "floating-bar",
        }
    }

    /// Parse a preset from its slug, label or alias (case/space/underscore insensitive), for the
    /// IPC `setAppearance` command and keybinds. `capsule` is Notch's draft name.
    pub fn from_name(s: &str) -> Option<Self> {
        let norm: String = s
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '_')
            .collect();
        match norm.as_str() {
            "classic" => Some(Appearance::Classic),
            "notch" | "capsule" => Some(Appearance::Notch),
            "curved-notch" | "curvednotch" | "curved" => Some(Appearance::CurvedNotch),
            "bar" | "topbar" | "top-bar" => Some(Appearance::Bar),
            "floating-bar" | "floatingbar" | "floating" | "pill" | "pill-bar" => {
                Some(Appearance::Floating)
            }
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        Self::ALL[(self.index() + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        Self::ALL[(self.index() + Self::ALL.len() - 1) % Self::ALL.len()]
    }

    /// The notch presets and the top bar attach to the very top edge with zero layer margin.
    pub fn top_attached(self) -> bool {
        self.is_notch() || self.is_bar()
    }

    /// Both notch presets share the attached black panel presentation.
    pub fn is_notch(self) -> bool {
        matches!(self, Appearance::Notch | Appearance::CurvedNotch)
    }

    /// The Waybar-inspired persistent top bar layout (both the flat Bar preset and Floating).
    pub fn is_bar(self) -> bool {
        matches!(self, Appearance::Bar | Appearance::Floating)
    }

    /// The floating capsule Top Bar visual style.
    pub fn is_floating(self) -> bool {
        matches!(self, Appearance::Floating)
    }

    /// Space the layer reserves at the top of the screen (logical px): the resting notch / pill
    /// height, or the top bar height. Expanded panels are overlays in every preset.
    pub fn exclusive_zone(self) -> i32 {
        if self.is_bar() {
            BAR_H.ceil() as i32
        } else if self.is_notch() {
            NOTCH_ZONE.ceil() as i32
        } else {
            // Classic floats `top_offset` below the top edge inside its margin-less layer
            // surface, so the reserved zone has to include that offset; otherwise application
            // windows start under the pill's bottom edge and appear to touch/overlap it.
            (NOTCH_ZONE + self.top_offset()).ceil() as i32
        }
    }

    /// Vertical offset of the island inside the layer surface: Classic floats 5 px below the
    /// top edge, the notch and bar attach flush. Drawn as part of the island rect (not a layer
    /// margin) so switching presets never reconfigures or moves the layer surface.
    pub fn top_offset(self) -> f32 {
        if self.top_attached() {
            0.0
        } else {
            5.0
        }
    }
}

/// The resting notch. Layout stays in logical surface pixels and is projected onto the screen with
/// `NOTCH_SCALE` about the top centre; everything the island draws (panel, content, text, icons,
/// tray) goes through that one projection, so content stays crisp and nothing needs a second scale.
///
/// The resting box is Classic's clock pill, 1:1: `140 x 40`. Both notch presets keep those resting
/// dimensions. The shared height is the hard constraint, because that height is the layer's
/// exclusive zone: anything taller covers window content. `NOTCH_SCALE` is `1.0` so the notch stays
/// visible and every glyph stays full size.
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

/// Maximum side inset around expanded content.
pub const PAD_X: f32 = 5.0;
/// Maximum top and bottom inset around expanded content.
pub const PAD_Y: f32 = 5.0;
/// Bottom-corner radius used by expanded Curved Notch panels.
pub const CURVED_NOTCH_EXPANDED_RADIUS: f32 = 48.0;
/// How far the Curved Notch's shoulders reach past the panel's side at the very top edge, and how
/// far down the side the shoulder curve runs. The sides flare outward into the screen edge instead
/// of meeting it square, which is what makes the preset read as a curved notch.
pub const CURVED_NOTCH_FLARE_X: f32 = 26.0;
pub const CURVED_NOTCH_FLARE_Y: f32 = 46.0;
/// Persistent top bar height (logical px), also the layer's exclusive zone in `Appearance::Bar`.
pub const BAR_H: f32 = 36.0;
/// Gap between the top bar's bottom edge and an open dropdown panel: 0 so Top Bar popups are
/// attached to the bar as a notch-style tab (square top corners, rounded bottom corners).
pub const BAR_GAP: f32 = 0.0;
/// Vertical gap between the Floating Bar capsule and a detached dropdown card.
pub const FLOAT_POPUP_GAP: f32 = 6.0;
/// Bottom-corner radius of an attached notch-style dropdown panel in the top bar layout.
pub const BAR_PANEL_RADIUS: f32 = 20.0;
/// Opaque near-black panel colour. Classic and both Notch presets share this exact black so the
/// island does not visibly change shade when switching appearance presets.
pub const NOTCH_BG: [u8; 3] = [6, 6, 8];
/// Slightly raised neutral card colour used for content cards inside the notch.
pub const NOTCH_CARD_BG: [u8; 3] = [18, 18, 22];
/// Floating Bar translucent fill colour and opacity.
#[allow(dead_code)]
pub const FLOATING_BAR_BG: [u8; 3] = [8, 10, 15];
#[allow(dead_code)]
pub const FLOATING_BAR_BG_ALPHA: f32 = 0.86;

/// Horizontal inset of the Floating Bar's rounded ends.
pub fn floating_margin(bar_h: f32) -> f32 {
    (bar_h * 0.62).clamp(18.0, 32.0)
}

/// Top edge inset of the Floating Bar side pills (the center clock tab is flush with the screen
/// top).
pub fn floating_side_top(bar_h: f32) -> f32 {
    (bar_h * 0.045).clamp(1.5, 2.5)
}

/// Bottom edge of the Floating Bar side pills, leaving room inside the surface for the outline.
pub fn floating_side_bottom(bar_h: f32) -> f32 {
    (bar_h - 1.5).max(1.0)
}

/// How much higher the Floating Bar center clock tab's bottom edge sits than the side pills.
pub fn floating_center_depth(bar_h: f32) -> f32 {
    (bar_h * 0.13).clamp(3.0, 7.0)
}

/// Half-widths `(top, bottom)` of the Floating Bar center clock tab. It is wider at the top (its
/// curved seams sweep out over the wings) and narrower at the bottom.
pub fn floating_center_halves(bar_h: f32, clock_w: f32) -> (f32, f32) {
    let pad = (bar_h * 1.7).max(40.0);
    let seam = (bar_h * 1.35).max(30.0);
    let bottom = clock_w * 0.5 + pad;
    (bottom + seam, bottom)
}

/// Geometry of the Floating Bar silhouette: fill path plus the two curved seam lines that separate
/// the center clock tab from the side pills.
pub struct FloatingBarShape {
    pub fill: Path,
    pub seams: Option<Path>,
}

/// A top-attached shell outline in screen/logical coordinates, used by the cross-preset morph
/// transition. Side pills have independent corner radii and an optional raised center tab
/// (`tab_top`/`tab_bottom`, `tab_top_half`/`tab_bottom_half`, `tab_step`, `tab_curve`). With the
/// tab fields flat (`tab_top == top`, `tab_bottom == bottom`, zero halves/steps/curves) it
/// degenerates to a rounded rectangle / notch shape.
#[derive(Clone, Copy, Debug)]
pub struct ShellShape {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub r_tl: f32,
    pub r_tr: f32,
    pub r_bl: f32,
    pub r_br: f32,
    pub center: f32,
    pub tab_top: f32,
    pub tab_bottom: f32,
    pub tab_top_half: f32,
    pub tab_bottom_half: f32,
    pub tab_step: f32,
    pub tab_curve: f32,
}

impl ShellShape {
    /// Flat Top Bar strip: full width, square corners, no center tab.
    #[allow(dead_code)]
    pub fn flat(surf_w: f32, bar_h: f32) -> Self {
        ShellShape {
            left: 0.0,
            right: surf_w,
            top: 0.0,
            bottom: bar_h,
            r_tl: 0.0,
            r_tr: 0.0,
            r_bl: 0.0,
            r_br: 0.0,
            center: surf_w * 0.5,
            tab_top: 0.0,
            tab_bottom: bar_h,
            tab_top_half: 0.0,
            tab_bottom_half: 0.0,
            tab_step: 0.0,
            tab_curve: 0.0,
        }
    }

    /// Shell of a non-bar appearance island rect: Classic rounds all four corners, Notch and
    /// Curved Notch attach square at the top and round the bottom corners.
    #[allow(dead_code)]
    pub fn island(preset: Appearance, rect: (f32, f32, f32, f32), r: f32) -> Self {
        let (x, y, w, h) = rect;
        let rad = r.max(0.0).min(w * 0.5).min(h * 0.5);
        let (r_tl, r_tr) = match preset {
            Appearance::Classic | Appearance::Bar | Appearance::Floating => (rad, rad),
            Appearance::Notch | Appearance::CurvedNotch => (0.0, 0.0),
        };
        ShellShape {
            left: x,
            right: x + w,
            top: y,
            bottom: y + h,
            r_tl,
            r_tr,
            r_bl: rad,
            r_br: rad,
            center: x + w * 0.5,
            tab_top: y,
            tab_bottom: y + h,
            tab_top_half: 0.0,
            tab_bottom_half: 0.0,
            tab_step: 0.0,
            tab_curve: 0.0,
        }
    }

    /// Floating Bar shell interpolated from the flat Bar rect (`mix = 0`) to the settled
    /// floating capsule (`mix = 1`).
    pub fn floating(surf_w: f32, bar_h: f32, clock_w: f32, mix: f32) -> Option<Self> {
        let mix = mix.clamp(0.0, 1.0);
        let margin = floating_margin(bar_h) * mix;
        let left = margin;
        let right = surf_w - margin;
        if right - left < 80.0 || bar_h < 10.0 {
            return None;
        }
        let target_top = floating_side_top(bar_h);
        let target_bottom = floating_side_bottom(bar_h)
            .min(bar_h - 0.5)
            .max(target_top + 2.0);
        let top = target_top * mix;
        let bottom = bar_h + (target_bottom - bar_h) * mix;
        let target_r = (target_bottom - target_top) * 0.5;
        let cap_r = target_r * mix;
        let cb = bottom - floating_center_depth(bar_h) * mix;
        let (mut top_half, mut bottom_half) = floating_center_halves(bar_h, clock_w);
        let target_margin = floating_margin(bar_h);
        let max_half = ((surf_w - 2.0 * target_margin) * 0.5 - target_r - 14.0).max(10.0);
        top_half = top_half.min(max_half);
        bottom_half = bottom_half.min((top_half - 6.0).max(4.0));
        let step = (bar_h * 0.14).clamp(4.0, 7.0).min(top_half * 0.5) * mix;
        let bc = (bar_h * 0.34).clamp(8.0, 14.0) * mix;
        Some(ShellShape {
            left,
            right,
            top,
            bottom,
            r_tl: cap_r,
            r_tr: cap_r,
            r_bl: cap_r,
            r_br: cap_r,
            center: surf_w * 0.5,
            tab_top: 0.0,
            tab_bottom: cb,
            tab_top_half: top_half,
            tab_bottom_half: bottom_half,
            tab_step: step,
            tab_curve: bc,
        })
    }

    /// Whether this shell carries the raised center clock tab (Floating Bar style).
    pub fn has_tab(&self) -> bool {
        (self.top - self.tab_top).abs() > 0.05
            || (self.bottom - self.tab_bottom).abs() > 0.05
            || self.tab_top_half > 0.5
            || self.tab_bottom_half > 0.5
            || self.tab_step > 0.5
            || self.tab_curve > 0.5
    }

    /// Scale the center-tab deviation from a flat rounded rectangle by `k` (0 = no tab, 1 =
    /// full tab). Used by the cross-preset morph so the Floating tab does not linger as a small
    /// bottom notch while the shell is still shrinking/growing.
    pub fn scale_tab(mut self, k: f32) -> Self {
        let k = k.clamp(0.0, 1.0);
        self.tab_top = self.top + (self.tab_top - self.top) * k;
        self.tab_bottom = self.bottom + (self.tab_bottom - self.bottom) * k;
        self.tab_top_half *= k;
        self.tab_bottom_half *= k;
        self.tab_step *= k;
        self.tab_curve *= k;
        self
    }

    pub fn lerp(a: ShellShape, b: ShellShape, t: f32) -> Self {
        let l = |x: f32, y: f32| x + (y - x) * t;
        ShellShape {
            left: l(a.left, b.left),
            right: l(a.right, b.right),
            top: l(a.top, b.top),
            bottom: l(a.bottom, b.bottom),
            r_tl: l(a.r_tl, b.r_tl),
            r_tr: l(a.r_tr, b.r_tr),
            r_bl: l(a.r_bl, b.r_bl),
            r_br: l(a.r_br, b.r_br),
            center: l(a.center, b.center),
            tab_top: l(a.tab_top, b.tab_top),
            tab_bottom: l(a.tab_bottom, b.tab_bottom),
            tab_top_half: l(a.tab_top_half, b.tab_top_half),
            tab_bottom_half: l(a.tab_bottom_half, b.tab_bottom_half),
            tab_step: l(a.tab_step, b.tab_step),
            tab_curve: l(a.tab_curve, b.tab_curve),
        }
    }

    pub fn path(&self) -> Option<Path> {
        let left = self.left;
        let right = self.right;
        let top = self.top;
        let bottom = self.bottom;
        let w = right - left;
        let h = bottom - top;
        if w <= 0.5 || h <= 0.5 {
            return None;
        }
        let cap = h * 0.5;
        let r_tl = self.r_tl.clamp(0.0, (w * 0.5).min(cap));
        let r_tr = self.r_tr.clamp(0.0, (w * 0.5).min(cap));
        let r_bl = self.r_bl.clamp(0.0, (w * 0.5).min(cap));
        let r_br = self.r_br.clamp(0.0, (w * 0.5).min(cap));
        let max_half = (w * 0.5 - r_tl.max(r_tr).max(r_bl).max(r_br) - 2.0).max(0.0);
        let top_half = self.tab_top_half.max(0.0).min(max_half);
        let bottom_half = self.tab_bottom_half.max(0.0).min(max_half);
        let center = self
            .center
            .clamp(left + top_half + 1.0, right - top_half - 1.0);
        let (tl, tr) = (center - top_half, center + top_half);
        let (bl, br) = (center - bottom_half, center + bottom_half);
        let step = self.tab_step.max(0.0).min(top_half.max(1.0));
        let bc = self
            .tab_curve
            .max(0.0)
            .min(bottom_half.max(1.0) + r_bl.max(r_br));
        let tab_top = self.tab_top;
        let tab_bottom = self.tab_bottom;
        let k = 0.552_284_75;

        let mut pb = PathBuilder::new();
        pb.move_to(left + r_tl, top);
        pb.line_to(tl, top);
        pb.cubic_to(
            tl + step * 0.5,
            top,
            tl + step * 0.72,
            tab_top,
            tl + step,
            tab_top,
        );
        pb.line_to(tr - step, tab_top);
        pb.cubic_to(tr - step * 0.72, tab_top, tr - step * 0.5, top, tr, top);
        pb.line_to(right - r_tr, top);
        pb.cubic_to(
            right - r_tr + k * r_tr,
            top,
            right,
            top + r_tr - k * r_tr,
            right,
            top + r_tr,
        );
        pb.line_to(right, bottom - r_br);
        pb.cubic_to(
            right,
            bottom - r_br + k * r_br,
            right - r_br + k * r_br,
            bottom,
            right - r_br,
            bottom,
        );
        pb.line_to(br + bc, bottom);
        pb.cubic_to(
            br + bc * 0.62,
            bottom,
            br + bc * 0.38,
            tab_bottom,
            br,
            tab_bottom,
        );
        pb.line_to(bl, tab_bottom);
        pb.cubic_to(
            bl - bc * 0.38,
            tab_bottom,
            bl - bc * 0.62,
            bottom,
            bl - bc,
            bottom,
        );
        pb.line_to(left + r_bl, bottom);
        pb.cubic_to(
            left + r_bl - k * r_bl,
            bottom,
            left,
            bottom - r_bl + k * r_bl,
            left,
            bottom - r_bl,
        );
        pb.line_to(left, top + r_tl);
        pb.cubic_to(
            left,
            top + r_tl - k * r_tl,
            left + r_tl - k * r_tl,
            top,
            left + r_tl,
            top,
        );
        pb.close();
        pb.finish()
    }
}

/// Floating Bar silhouette: a wide pill with rounded side caps and a raised center clock tab whose
/// bottom edge sits higher than the wings, interpolated from the flat Top Bar rect (`mix = 0`) to
/// the settled capsule (`mix = 1`), plus the two curved seam paths.
pub fn floating_shape_blend(
    surf_w: f32,
    bar_h: f32,
    clock_w: f32,
    mix: f32,
) -> Option<FloatingBarShape> {
    let shell = ShellShape::floating(surf_w, bar_h, clock_w, mix)?;
    let fill = shell.path()?;
    let top_half = shell.tab_top_half;
    let bottom_half = shell.tab_bottom_half;
    let tl = shell.center - top_half;
    let tr = shell.center + top_half;
    let bl = shell.center - bottom_half;
    let br = shell.center + bottom_half;
    let run = (top_half - bottom_half).max(0.0);
    let v = (shell.tab_bottom - shell.top).max(0.0);
    let mut sb = PathBuilder::new();
    sb.move_to(tl, shell.top);
    sb.cubic_to(
        tl + run * 0.55,
        shell.top + v * 0.16,
        bl - run * 0.55,
        shell.tab_bottom - v * 0.16,
        bl,
        shell.tab_bottom,
    );
    sb.move_to(tr, shell.top);
    sb.cubic_to(
        tr - run * 0.55,
        shell.top + v * 0.16,
        br + run * 0.55,
        shell.tab_bottom - v * 0.16,
        br,
        shell.tab_bottom,
    );
    Some(FloatingBarShape {
        fill,
        seams: sb.finish(),
    })
}
/// Inset of a timer bubble placed inside a tall Notch panel.
pub const EDGE_INSET: f32 = 6.0;
/// Diameter of the floating timer / update bubbles.
pub const BUBBLE: f32 = 32.0;

/// Logical -> screen projection about the top centre of the surface. Classic is the identity.
pub fn scale(preset: Appearance) -> f32 {
    match preset {
        Appearance::Classic | Appearance::Bar | Appearance::Floating => 1.0,
        Appearance::Notch | Appearance::CurvedNotch => NOTCH_SCALE,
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
        Appearance::Classic | Appearance::Bar | Appearance::Floating => panel_w,
        Appearance::Notch | Appearance::CurvedNotch => (panel_w - 2.0 * PAD_X).max(0.0),
    }
}

/// Timer position in a tall Notch panel: inset from the right edge and vertically centred.
pub fn timer_pos(x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    (
        x + w - EDGE_INSET - BUBBLE,
        y + ((h - BUBBLE) / 2.0).max(0.0),
    )
}

/// A state whose layout carries its own padded surface (a card or picker) instead of being a
/// single row inside the pill. These states use the shared 5 px inset on every side.
///
/// The expanded player is here for the same reason although it is not a card: its own insets
/// (artwork, timeline, transport) are unchanged by the preset, so at the notch it sits in the
/// padded content box and the island grows by `PAD_X` horizontally and `PAD_Y` vertically. Its
/// layout must not be re-centred for the larger panel: the block keeps Classic's place inside the
/// padded box.
pub fn own_surface(st: crate::island::St) -> bool {
    use crate::island::St;
    matches!(
        st,
        St::Dashboard
            | St::OmniCalendar
            | St::Wallpaper
            | St::GifPicker
            | St::AppLauncher
            | St::Notifications
            | St::TimerSetup
            | St::OmniExpanded
            | St::MusicExpanded
            | St::Settings
    )
}

/// Side inset of the volume / brightness OSD row. It is a pill, not a card: the Notch pads its
/// panel already, so the row needs the same 16 px as Classic.
pub const OSD_PAD: f32 = 16.0;

/// Top inset of the expanded player's block (artwork, timeline, transport). The block has no frame
/// under the transport row, so the original 20 px inset read as bottom-heavy; 17 px lifts the
/// block by 3 px. The Notch preserves that position inside the content box and adds the shared
/// insets around the panel.
pub const PLAYER_TOP: f32 = 17.0;

/// Half-axes `(fx, fy)` of the concave shoulder fillet at each top corner of a Curved Notch
/// panel. `fx` is how far the top edge reaches beyond the panel side, `fy` how far down the side
/// the flare runs. Both shrink with the panel so short rows (the resting pill, the OSD) keep a
/// sane corner: the flare never eats the straight side, and a narrow panel never flares wider
/// than a tenth of its width on each side.
pub fn shoulder(w: f32, h: f32) -> (f32, f32) {
    let fy = CURVED_NOTCH_FLARE_Y.min(h * 0.5).max(0.0);
    let fx = CURVED_NOTCH_FLARE_X.min(w * 0.1).min(fy * 0.6).max(0.0);
    (fx, fy)
}

/// Horizontal extension of the drawn panel beyond its rect at the top edge. Classic and Notch are
/// zero; the Curved Notch flares out by `shoulder().0` on each side, so the mask and the damage
/// box have to grow by that much.
#[allow(dead_code)]
pub fn flare(preset: Appearance, w: f32, h: f32) -> f32 {
    match preset {
        Appearance::CurvedNotch => shoulder(w, h).0,
        Appearance::Classic | Appearance::Notch | Appearance::Bar | Appearance::Floating => 0.0,
    }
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
/// * an entity with its own surface grows downward: `w + 2 * PAD_X x h + 2 * PAD_Y`, so expanded
///   panels keep Classic's content dimensions and always start below the notch;
/// * any other row is at least the resting notch: `max(notch, w) x max(40, h)`, so the resting
///   state is the notch and a row only grows sideways when its content needs the room.
/// Curved Notch keeps those size rules and uses a dedicated expanded bottom-corner radius.
pub fn metrics(preset: Appearance, w: f32, h: f32, r: f32, own_surface: bool) -> (f32, f32, f32) {
    match preset {
        Appearance::Classic => (w, h, r),
        // Dropdown panels keep Classic's content size so every state renders unchanged; only the
        // container radius is tightened to the bar card look.
        Appearance::Bar | Appearance::Floating => (w, h, r.min(BAR_PANEL_RADIUS)),
        Appearance::Notch if own_surface => {
            let pw = w + 2.0 * PAD_X;
            let ph = h + 2.0 * PAD_Y;
            (pw, ph, (r + PAD_Y).min(ph / 2.0).min(pw / 2.0))
        }
        Appearance::CurvedNotch if own_surface => {
            let pw = w + 2.0 * PAD_X;
            let ph = h + 2.0 * PAD_Y;
            (pw, ph, CURVED_NOTCH_EXPANDED_RADIUS.min(pw / 2.0).min(ph))
        }
        Appearance::Notch | Appearance::CurvedNotch => {
            let pw = w.max(NOTCH_W);
            let ph = h.max(NOTCH_H);
            (pw, ph, (r + (ph - h) / 2.0).min(ph / 2.0).min(pw / 2.0))
        }
    }
}

/// Content rect inside the animating panel rect. Classic is `anchors.fill`. Notch insets states
/// with their own padded surface by `PAD_X` horizontally and `PAD_Y` vertically; row states use
/// the full panel rect even when their row is taller than the resting notch.
#[allow(dead_code)]
pub fn content_rect(
    preset: Appearance,
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
    expanded: bool,
) -> (f32, f32, f32, f32) {
    match preset {
        Appearance::Classic | Appearance::Bar | Appearance::Floating => (ax, ay, aw, ah),
        Appearance::Notch | Appearance::CurvedNotch if expanded => (
            ax + PAD_X,
            ay + PAD_Y,
            (aw - 2.0 * PAD_X).max(0.0),
            (ah - 2.0 * PAD_Y).max(0.0),
        ),
        Appearance::Notch | Appearance::CurvedNotch => (ax, ay, aw, ah),
    }
}

/// Solid background used by content covers/headers inside the container. Every preset uses the
/// same near-black panel colour, so scrolled content never leaves a tinted band and Classic matches
/// the Notch's black.
pub fn surface_bg(_preset: Appearance, _base: [u8; 3]) -> [u8; 3] {
    NOTCH_BG
}

/// Raised card surface for panels stacked inside the container.
pub fn card_bg(preset: Appearance, base: [u8; 3]) -> [u8; 3] {
    match preset {
        Appearance::Classic => base,
        Appearance::Notch | Appearance::CurvedNotch | Appearance::Bar | Appearance::Floating => {
            NOTCH_CARD_BG
        }
    }
}

pub fn style(preset: Appearance, _base: [u8; 3]) -> SurfaceStyle {
    match preset {
        Appearance::Classic => SurfaceStyle {
            bg: NOTCH_BG,
            bg_alpha: 1.0,
            border_alpha: 0.08,
            border_width: 1.0,
        },
        // Opaque near-black panel, no border or decoration.
        Appearance::Notch | Appearance::CurvedNotch => SurfaceStyle {
            bg: NOTCH_BG,
            bg_alpha: 1.0,
            border_alpha: 0.0,
            border_width: 0.0,
        },
        // Dropdown panel: near-black card with a hairline outline.
        Appearance::Bar | Appearance::Floating => SurfaceStyle {
            bg: NOTCH_BG,
            bg_alpha: 1.0,
            border_alpha: 0.12,
            border_width: 1.0,
        },
    }
}

/// Notch shape: square top edge (it is attached to the screen edge), rounded bottom corners.
#[allow(dead_code)]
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

/// Curved Notch shape: attached to the top edge, with each side flaring outward into that edge
/// through a concave shoulder fillet, straight sides below the shoulder and rounded bottom
/// corners. The shoulder reaches `shoulder().0` past the panel rect on each side, which is why
/// `flare()` exists: the shape is wider than its rect at the very top.
#[allow(dead_code)]
pub fn curved_notch_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let radius = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let (fx, fy) = shoulder(w, h);
    let fx = fx.min(w / 2.0);
    // the shoulder must leave a straight side between itself and the bottom corner
    let fy = fy.min(h - radius).max(0.0);
    let k = 0.552_284_75;
    let (l, rr) = (x, x + w);
    let mut pb = PathBuilder::new();
    // top edge, extended past both sides by the flare
    pb.move_to(l - fx, y);
    pb.line_to(rr + fx, y);
    // right shoulder: concave fillet from the top edge down into the side
    pb.cubic_to(rr + fx - k * fx, y, rr, y + fy - k * fy, rr, y + fy);
    // right side, then the rounded bottom-right corner
    pb.line_to(rr, y + h - radius);
    pb.cubic_to(
        rr,
        y + h - radius + k * radius,
        rr - radius + k * radius,
        y + h,
        rr - radius,
        y + h,
    );
    // bottom edge and rounded bottom-left corner
    pb.line_to(l + radius, y + h);
    pb.cubic_to(
        l + radius - k * radius,
        y + h,
        l,
        y + h - radius + k * radius,
        l,
        y + h - radius,
    );
    // left side up to the shoulder, then the concave fillet out to the top edge
    pb.line_to(l, y + fy);
    pb.cubic_to(l, y + fy - k * fy, l - fx + k * fx, y, l - fx, y);
    pb.close();
    pb.finish()
}

/// Smooth shoulder sizes for attached Top Bar popups: wider and taller than the Curved Notch
/// preset so the join flows into the bar instead of reading as a tight hook.
pub const BAR_FLARE_X: f32 = 34.0;
pub const BAR_FLARE_Y: f32 = 56.0;

pub fn bar_shoulder(w: f32, h: f32) -> (f32, f32) {
    let fy = BAR_FLARE_Y.min(h * 0.5).max(0.0);
    let fx = BAR_FLARE_X.min(w * 0.17).min(fy * 0.7).max(0.0);
    (fx, fy)
}

/// Evaluate a quintic Bezier shoulder (zero curvature at both ends, so it eases out of the
/// straight bar edge and into the vertical side) and append it to `pb`.
fn quintic_shoulder(pb: &mut PathBuilder, p: [(f32, f32); 6]) {
    const STEPS: usize = 28;
    for i in 1..=STEPS {
        let t = i as f32 / STEPS as f32;
        let u = 1.0 - t;
        let b0 = u * u * u * u * u;
        let b1 = 5.0 * u * u * u * u * t;
        let b2 = 10.0 * u * u * u * t * t;
        let b3 = 10.0 * u * u * t * t * t;
        let b4 = 5.0 * u * t * t * t * t;
        let b5 = t * t * t * t * t;
        let x = p[0].0 * b0 + p[1].0 * b1 + p[2].0 * b2 + p[3].0 * b3 + p[4].0 * b4 + p[5].0 * b5;
        let y = p[0].1 * b0 + p[1].1 * b1 + p[2].1 * b2 + p[3].1 * b3 + p[4].1 * b4 + p[5].1 * b5;
        pb.line_to(x, y);
    }
}

/// Top Bar attached popup shape: curved-notch join with quintic shoulders, straight sides and
/// rounded bottom corners.
pub fn bar_popup_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let radius = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let (fx, fy) = bar_shoulder(w, h);
    let fx = fx.min(w / 2.0);
    let fy = fy.min(h - radius).max(0.0);
    let k = 0.552_284_75;
    let (l, rr) = (x, x + w);
    let mut pb = PathBuilder::new();
    pb.move_to(l - fx, y);
    pb.line_to(rr + fx, y);
    // right shoulder: top edge tip -> vertical side
    quintic_shoulder(
        &mut pb,
        [
            (rr + fx, y),
            (rr + 0.70 * fx, y),
            (rr + 0.38 * fx, y),
            (rr, y + 0.38 * fy),
            (rr, y + 0.70 * fy),
            (rr, y + fy),
        ],
    );
    pb.line_to(rr, y + h - radius);
    pb.cubic_to(
        rr,
        y + h - radius + k * radius,
        rr - radius + k * radius,
        y + h,
        rr - radius,
        y + h,
    );
    pb.line_to(l + radius, y + h);
    pb.cubic_to(
        l + radius - k * radius,
        y + h,
        l,
        y + h - radius + k * radius,
        l,
        y + h - radius,
    );
    pb.line_to(l, y + fy);
    // left shoulder: vertical side -> top edge tip
    quintic_shoulder(
        &mut pb,
        [
            (l, y + fy),
            (l, y + 0.70 * fy),
            (l, y + 0.38 * fy),
            (l - 0.38 * fx, y),
            (l - 0.70 * fx, y),
            (l - fx, y),
        ],
    );
    pb.close();
    pb.finish()
}

/// Left-docked Top Bar popup (the Start menu): the panel touches the screen's left edge with a
/// straight left side and square bottom-left corner (no shoulder/curve there), while keeping the
/// curved shoulder join + rounded bottom corner on the right so it blends into the bar.
pub fn bar_popup_path_left_flush(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let radius = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let (fx, fy) = bar_shoulder(w, h);
    let fx = fx.min(w / 2.0);
    let fy = fy.min(h - radius).max(0.0);
    let k = 0.552_284_75;
    let (l, rr) = (x, x + w);
    let mut pb = PathBuilder::new();
    pb.move_to(l, y);
    pb.line_to(rr + fx, y);
    // right shoulder: attached to the bar -> vertical side
    quintic_shoulder(
        &mut pb,
        [
            (rr + fx, y),
            (rr + 0.70 * fx, y),
            (rr + 0.38 * fx, y),
            (rr, y + 0.38 * fy),
            (rr, y + 0.70 * fy),
            (rr, y + fy),
        ],
    );
    pb.line_to(rr, y + h - radius);
    pb.cubic_to(
        rr,
        y + h - radius + k * radius,
        rr - radius + k * radius,
        y + h,
        rr - radius,
        y + h,
    );
    // bottom edge all the way to the flush left edge, then straight up
    pb.line_to(l, y + h);
    pb.close();
    pb.finish()
}

/// Right-docked Top Bar popup (Settings): mirror of `bar_popup_path_left_flush` — the panel
/// touches the screen's right edge with a straight right side and square bottom-right corner
/// (no shoulder/curve there), while keeping the curved shoulder join + rounded bottom corner on
/// the left so it blends into the bar.
pub fn bar_popup_path_right_flush(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let radius = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let (fx, fy) = bar_shoulder(w, h);
    let fx = fx.min(w / 2.0);
    let fy = fy.min(h - radius).max(0.0);
    let k = 0.552_284_75;
    let (l, rr) = (x, x + w);
    let mut pb = PathBuilder::new();
    pb.move_to(l - fx, y);
    // top edge all the way to the flush right edge
    pb.line_to(rr, y);
    // straight right side down to the square bottom-right corner
    pb.line_to(rr, y + h);
    // bottom edge, then the rounded bottom-left corner
    pb.line_to(l + radius, y + h);
    pb.cubic_to(
        l + radius - k * radius,
        y + h,
        l,
        y + h - radius + k * radius,
        l,
        y + h - radius,
    );
    pb.line_to(l, y + fy);
    // left shoulder: vertical side -> top edge tip
    quintic_shoulder(
        &mut pb,
        [
            (l, y + fy),
            (l, y + 0.70 * fy),
            (l, y + 0.38 * fy),
            (l - 0.38 * fx, y),
            (l - 0.70 * fx, y),
            (l - fx, y),
        ],
    );
    pb.close();
    pb.finish()
}

/// Blend weights `(classic, curved)` of the three non-bar presets for the appearance-switch
/// morph: `classic` is the floating rounded pill, `curved` the outward shoulder flare, and
/// Notch is `(0, 0)`. Bar has its own surface geometry and never uses this blend.
pub fn look_weights(preset: Appearance) -> (f32, f32) {
    match preset {
        Appearance::Classic => (1.0, 0.0),
        Appearance::Notch => (0.0, 0.0),
        Appearance::CurvedNotch => (0.0, 1.0),
        Appearance::Bar | Appearance::Floating => (1.0, 0.0),
    }
}

/// One continuous shape family for Classic / Notch / Curved Notch. The top corners are a single
/// cubic parameterised by a signed horizontal offset `ex` (positive rounds inward like Classic,
/// negative flares outward like the Curved Notch shoulder) and vertical drop `ey`; the bottom
/// corners use the animated panel radius `r`. The pure weights reproduce `rrect_path`,
/// `notch_path` and `curved_notch_path` exactly, so a preset switch can morph between them
/// frame by frame without swapping paths.
pub fn morph_clip_path(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    classic: f32,
    curved: f32,
) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let classic = classic.clamp(0.0, 1.0);
    let curved = curved.clamp(0.0, 1.0);
    let rb = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let (fx_full, fy_full) = shoulder(w, h);
    let fx = fx_full.min(w / 2.0);
    let fy = fy_full.min((h - rb).max(0.0));
    let ex = classic * rb - curved * fx;
    let ey = (classic * rb + curved * fy).min((h - rb).max(0.0));
    let k = 0.552_284_75;
    let (l, rr) = (x, x + w);
    let top = y;
    let mut pb = PathBuilder::new();
    pb.move_to(l + ex, top);
    pb.line_to(rr - ex, top);
    if ex.abs() > 1e-4 || ey > 1e-4 {
        pb.cubic_to(
            rr - ex * (1.0 - k),
            top,
            rr,
            top + ey * (1.0 - k),
            rr,
            top + ey,
        );
    }
    pb.line_to(rr, top + h - rb);
    pb.cubic_to(
        rr,
        top + h - rb + k * rb,
        rr - rb + k * rb,
        top + h,
        rr - rb,
        top + h,
    );
    pb.line_to(l + rb, top + h);
    pb.cubic_to(
        l + rb - k * rb,
        top + h,
        l,
        top + h - rb + k * rb,
        l,
        top + h - rb,
    );
    pb.line_to(l, top + ey);
    if ex.abs() > 1e-4 || ey > 1e-4 {
        pb.cubic_to(
            l,
            top + ey * (1.0 - k),
            l + ex * (1.0 - k),
            top,
            l + ex,
            top,
        );
    }
    pb.close();
    pb.finish()
}

/// Draw the shell for a blended preset look (see `look_weights` / `morph_clip_path`). `alpha`
/// scales the whole surface (used for the Classic-transparent calendar fading its panel in).
pub fn draw_morph_surface(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    classic: f32,
    curved: f32,
    base: [u8; 3],
    alpha: f32,
) {
    if alpha <= 0.002 {
        return;
    }
    let st = style(Appearance::Classic, base);
    if let Some(p) = morph_clip_path(x, y, w, h, r, classic, curved) {
        let mut paint = Paint::default();
        paint.set_color(rgba(st.bg, st.bg_alpha * alpha));
        paint.anti_alias = true;
        pm.fill_path(&p, &paint, FillRule::Winding, tf(), None);
    }
    let border_a = st.border_alpha * classic.clamp(0.0, 1.0) * alpha;
    if border_a > 0.004 {
        if let Some(p) = morph_clip_path(x + 0.5, y + 0.5, w - 1.0, h - 1.0, r, classic, curved) {
            let mut paint = Paint::default();
            paint.set_color(rgba([255, 255, 255], border_a));
            paint.anti_alias = true;
            let stroke = Stroke {
                width: st.border_width,
                ..Stroke::default()
            };
            pm.stroke_path(&p, &paint, &stroke, tf(), None);
        }
    }
}

/// Clip/mask path for the current preset.
#[allow(dead_code)]
pub fn clip_path(preset: Appearance, x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    match preset {
        Appearance::Classic => rrect_path(x, y, w, h, r),
        Appearance::Notch => notch_path(x, y, w, h, r),
        Appearance::CurvedNotch => curved_notch_path(x, y, w, h, r),
        Appearance::Bar | Appearance::Floating => rrect_path(x, y, w, h, r),
    }
}

/// Draw the island's container background and border for the active preset.
#[allow(dead_code)]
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
    if st.border_alpha > 0.0 {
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

#[allow(dead_code)]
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
        // Dashboard 380 x 336 with a 5 px inset on every side.
        let (w, h, r) = metrics(Appearance::Notch, 380.0, 336.0, 24.0, true);
        assert_eq!((w, h), (390.0, 346.0));
        assert_eq!(r, 29.0_f32); // 24 + PAD_Y
                                 // Calendar: the three 312 px cards plus the shared insets.
        let (w, h, r) = metrics(Appearance::Notch, 348.0, 312.0, 24.0, true);
        assert_eq!((w, h, r), (358.0, 322.0, 29.0));
        // Every "own surface" state is hosted, every row is not.
        for st in [
            St::Dashboard,
            St::OmniCalendar,
            St::Wallpaper,
            St::GifPicker,
            St::AppLauncher,
            St::Notifications,
            St::TimerSetup,
            St::Settings,
            // not cards, but layouts with their own insets that the notch must pad
            St::OmniExpanded,
            St::MusicExpanded,
        ] {
            assert!(own_surface(st), "{st:?} carries its own surface");
        }
        for st in [
            St::Idle,
            St::Omni,
            St::Visualizer,
            St::Power,
            St::Osd,
            St::NotificationPill,
        ] {
            assert!(!own_surface(st), "{st:?} is a row");
        }
        // Player content is unchanged; the outer frame adds a 5 px inset on every side.
        assert_eq!(
            metrics(Appearance::Notch, 410.0, 165.0, 32.0, true),
            (420.0, 175.0, 37.0)
        );
    }

    #[test]
    fn curved_notch_uses_its_expanded_radius_and_keeps_resting_geometry() {
        assert_eq!(
            metrics(Appearance::CurvedNotch, 380.0, 336.0, 24.0, true),
            (390.0, 346.0, CURVED_NOTCH_EXPANDED_RADIUS)
        );
        // The existing Notch retains its content radius.
        assert_eq!(
            metrics(Appearance::Notch, 380.0, 336.0, 24.0, true),
            (390.0, 346.0, 29.0)
        );
        // Curved Notch keeps the established resting box and radius.
        assert_eq!(
            metrics(Appearance::CurvedNotch, 140.0, 40.0, 20.0, false),
            (NOTCH_W, NOTCH_H, NOTCH_RADIUS)
        );
    }

    #[test]
    fn curved_notch_flares_outward_into_the_top_edge() {
        let (fx, fy) = shoulder(390.0, 346.0);
        assert_eq!((fx, fy), (CURVED_NOTCH_FLARE_X, CURVED_NOTCH_FLARE_Y));
        // The mask/damage boxes have to grow by exactly the flare, and only for this preset.
        assert_eq!(flare(Appearance::CurvedNotch, 390.0, 346.0), fx);
        assert_eq!(flare(Appearance::Notch, 390.0, 346.0), 0.0);
        assert_eq!(flare(Appearance::Classic, 390.0, 346.0), 0.0);
        // Short rows keep a proportional shoulder: it never eats the straight side.
        let (sfx, sfy) = shoulder(140.0, 40.0);
        assert!(sfx > 0.0 && sfx < fx);
        assert!(sfy <= 20.0);
        assert_eq!(sfy, 20.0);

        let base = [32, 33, 40];
        let (x, y, w, h, r) = (80.0, 0.0, 390.0, 346.0, CURVED_NOTCH_EXPANDED_RADIUS);
        let mut pm = Pixmap::new(560, 400).unwrap();
        draw_surface(Appearance::CurvedNotch, &mut pm, x, y, w, h, r, base);
        let px = |x: u32, y: u32| {
            let i = ((y * pm.width() + x) * 4) as usize;
            let d = pm.data();
            [d[i], d[i + 1], d[i + 2], d[i + 3]]
        };

        // The top edge is attached and reaches `fx` past the panel rect on each side. The flare
        // tip itself is tangent to the edge, so sample a little inside it.
        assert_eq!(px(62, 0)[3], 255);
        assert_eq!(px(52, 0)[3], 0);
        assert_eq!(px(490, 0)[3], 255);
        assert_eq!(px(498, 0)[3], 0);
        // Below the shoulder the sides are straight and sit on the panel rect.
        for yy in [100, 180, 260] {
            assert_eq!(px(78, yy)[3], 0);
            assert_eq!(px(82, yy)[3], 255);
            assert_eq!(px(468, yy)[3], 255);
            assert_eq!(px(472, yy)[3], 0);
        }
        // Halfway down the shoulder the background has already scooped inward, so the corner
        // region between the rect and the flare tip is transparent while the body is filled.
        assert_eq!(px(57, 23)[3], 0);
        assert_eq!(px(82, 23)[3], 255);
        // Bottom corners are rounded away, the flat bottom centre is filled.
        assert_eq!(px(81, 345)[3], 0);
        assert_eq!(px(468, 345)[3], 0);
        assert_eq!(px(275, 345)[3], 255);
    }

    #[test]
    fn curved_notch_path_rejects_invalid_dimensions() {
        assert!(curved_notch_path(0.0, 0.0, 0.0, 100.0, 48.0).is_none());
        assert!(curved_notch_path(0.0, 0.0, 100.0, 0.0, 48.0).is_none());
        assert!(curved_notch_path(0.0, 0.0, 0.5, 100.0, 48.0).is_none());
        assert!(curved_notch_path(0.0, 0.0, 100.0, 0.5, 48.0).is_none());
    }

    #[test]
    fn content_sits_in_the_notch_until_the_panel_expands() {
        // Compact: content keeps the notch box (centred rows do the rest).
        assert_eq!(
            content_rect(Appearance::Notch, 465.0, 0.0, 140.0, 40.0, false),
            (465.0, 0.0, 140.0, 40.0)
        );
        // Expanded: 5 px insets preserve Classic-sized content inside the panel.
        assert_eq!(
            content_rect(Appearance::Notch, 502.0, 0.0, 390.0, 346.0, true),
            (507.0, 5.0, 380.0, 336.0)
        );
        // Classic content still fills the animating island rect.
        assert_eq!(
            content_rect(Appearance::Classic, 10.0, 0.0, 140.0, 40.0, true),
            (10.0, 0.0, 140.0, 40.0)
        );
        // Inside a settled panel, the content is horizontally centred.
        let (x, _, w, _) = content_rect(Appearance::Notch, 502.0, 0.0, 390.0, 346.0, true);
        assert!((x - 502.0 - PAD_X).abs() < 1e-4);
        assert!((502.0 + 390.0 - x - w - PAD_X).abs() < 1e-4);
        // Inside a settled panel the content is also vertically centred in it.
        let (_, y, _, ch) = content_rect(Appearance::Notch, 502.0, 0.0, 390.0, 346.0, true);
        assert!((y - PAD_Y).abs() < 1e-4);
        assert!((346.0 - y - ch - PAD_Y).abs() < 1e-4);
        // Notch is narrower than before while preserving Classic's 380 x 336 content size.
        let (w, h, _) = metrics(Appearance::Notch, 380.0, 336.0, 24.0, true);
        assert_eq!((w * NOTCH_SCALE, h * NOTCH_SCALE), (390.0, 346.0));
    }

    #[test]
    fn the_notch_is_a_black_top_attached_panel_with_rounded_bottom_only() {
        let base = [32, 33, 40];
        let classic = style(Appearance::Classic, base);
        let notch = style(Appearance::Notch, base);
        assert_eq!(notch.bg, NOTCH_BG);
        assert_eq!(notch.bg_alpha, 1.0);
        assert_eq!(notch.border_alpha, 0.0);
        assert!(Appearance::Notch.top_attached());
        assert!(!Appearance::Classic.top_attached());
        // Both presets use the same near-black panel colour; cards keep their own surfaces.
        let themed = [11, 27, 14];
        assert_eq!(classic.bg, NOTCH_BG);
        assert_eq!(surface_bg(Appearance::Notch, themed), NOTCH_BG);
        assert_eq!(card_bg(Appearance::Notch, themed), NOTCH_CARD_BG);
        assert_eq!(surface_bg(Appearance::Classic, themed), NOTCH_BG);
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
        let dash = to_screen_rect(Appearance::Notch, (502.0, 0.0, 390.0, 346.0), 1000.0);
        assert_eq!((dash.2, dash.3), (390.0, 346.0));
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
        assert_eq!(Appearance::Notch.next(), Appearance::CurvedNotch);
        assert_eq!(Appearance::CurvedNotch.next(), Appearance::Bar);
        assert_eq!(Appearance::Bar.next(), Appearance::Floating);
        assert_eq!(Appearance::Floating.next(), Appearance::Classic);
        assert_eq!(Appearance::Bar.label(), "Top Bar");
        assert_eq!(Appearance::Floating.label(), "Floating Bar");
        assert_eq!(Appearance::Floating.slug(), "floating-bar");
        assert_eq!(
            serde_json::to_string(&Appearance::Floating).unwrap(),
            "\"floating-bar\""
        );
        assert!(Appearance::Floating.is_bar());
        assert!(Appearance::Floating.is_floating());
        assert!(!Appearance::Bar.is_floating());
        assert_eq!(Appearance::Floating.exclusive_zone(), 36);
        assert_eq!(Appearance::Floating.top_offset(), 0.0);
        assert_eq!(serde_json::to_string(&Appearance::Bar).unwrap(), "\"bar\"");
        // The top bar reserves exactly its own height; the notch reserves the resting pill.
        assert_eq!(Appearance::Bar.exclusive_zone(), 36);
        assert_eq!(Appearance::Notch.exclusive_zone(), 40);
        assert_eq!(Appearance::Classic.exclusive_zone(), 45);
        assert_eq!(Appearance::Bar.top_offset(), 0.0);
        assert_eq!(Appearance::Classic.top_offset(), 5.0);
        assert_eq!(Appearance::Notch.top_offset(), 0.0);
        assert_eq!(Appearance::CurvedNotch.top_offset(), 0.0);
        let c: Appearance = serde_json::from_str("\"notch\"").unwrap();
        assert_eq!(c, Appearance::Notch);
        assert_eq!(
            serde_json::to_string(&Appearance::Notch).unwrap(),
            "\"notch\""
        );
    }
    #[test]
    fn top_bar_keeps_classic_panel_metrics_and_rounds_the_dropdown() {
        // Panels keep Classic's content size (no padding) so every state renders unchanged; only
        // the container radius is pulled down to the dropdown card radius.
        assert_eq!(
            metrics(Appearance::Bar, 380.0, 336.0, 24.0, true),
            (380.0, 336.0, BAR_PANEL_RADIUS)
        );
        assert_eq!(
            metrics(Appearance::Bar, 140.0, 40.0, 20.0, false),
            (140.0, 40.0, BAR_PANEL_RADIUS)
        );
        assert_eq!(
            content_rect(Appearance::Bar, 10.0, 42.0, 380.0, 336.0, true),
            (10.0, 42.0, 380.0, 336.0)
        );
        assert_eq!(content_width(Appearance::Bar, 380.0), 380.0);
        assert_eq!(scale(Appearance::Bar), 1.0);
        assert_eq!(flare(Appearance::Bar, 380.0, 336.0), 0.0);
        assert!(Appearance::Bar.top_attached());
        assert!(!Appearance::Bar.is_notch());
        assert!(Appearance::Bar.is_bar());
        // Dropdown surface: opaque near-black card with a hairline outline, rounded rect clip.
        let st = style(Appearance::Bar, [32, 33, 40]);
        assert_eq!(st.bg, NOTCH_BG);
        assert_eq!(st.bg_alpha, 1.0);
        assert!(st.border_alpha > 0.0);
        assert_eq!(surface_bg(Appearance::Bar, [32, 33, 40]), NOTCH_BG);
        assert_eq!(card_bg(Appearance::Bar, [32, 33, 40]), NOTCH_CARD_BG);
        assert!(clip_path(Appearance::Bar, 0.0, 0.0, 100.0, 50.0, 16.0).is_some());
        let bar: Appearance = serde_json::from_str("\"bar\"").unwrap();
        assert_eq!(bar, Appearance::Bar);
    }

    #[test]
    fn the_morph_shape_matches_each_pure_preset() {
        let base = [32, 33, 40];
        let (x, y, w, h, r) = (30.0, 4.0, 170.0, 120.0, 24.0);
        for (preset, classic, curved) in [
            (Appearance::Classic, 1.0f32, 0.0f32),
            (Appearance::Notch, 0.0, 0.0),
            (Appearance::CurvedNotch, 0.0, 1.0),
        ] {
            let mut a = Pixmap::new(240, 180).unwrap();
            let mut b = Pixmap::new(240, 180).unwrap();
            draw_surface(preset, &mut a, x, y, w, h, r, base);
            draw_morph_surface(&mut b, x, y, w, h, r, classic, curved, base, 1.0);
            let mut diff = 0usize;
            for (pa, pb) in a.data().chunks_exact(4).zip(b.data().chunks_exact(4)) {
                if pa != pb {
                    diff += 1;
                }
            }
            assert_eq!(diff, 0, "{preset:?}: morph shape differs in {diff} px");
        }
        // A mid Classic -> Curved blend is a distinct intermediate shape.
        let mut mid = Pixmap::new(240, 180).unwrap();
        let mut classic = Pixmap::new(240, 180).unwrap();
        draw_morph_surface(&mut mid, x, y, w, h, r, 0.5, 0.5, base, 1.0);
        draw_surface(Appearance::Classic, &mut classic, x, y, w, h, r, base);
        assert_ne!(mid.data(), classic.data());
    }

    #[test]
    fn look_weights_cover_the_three_non_bar_presets() {
        assert_eq!(look_weights(Appearance::Classic), (1.0, 0.0));
        assert_eq!(look_weights(Appearance::Notch), (0.0, 0.0));
        assert_eq!(look_weights(Appearance::CurvedNotch), (0.0, 1.0));
        assert_eq!(look_weights(Appearance::Bar), (1.0, 0.0));
        assert_eq!(look_weights(Appearance::Floating), (1.0, 0.0));
    }

    #[test]
    fn shell_shape_morphs_between_notch_bar_and_classic_floating() {
        // Notch -> Bar flat: width grows to the full surface and the notch bottom radius vanishes.
        let notch = ShellShape::island(Appearance::Notch, (630.0, 0.0, 140.0, 40.0), 20.0);
        let bar = ShellShape::flat(1400.0, 36.0);
        let mid = ShellShape::lerp(notch, bar, 0.5);
        assert!(mid.path().is_some());
        assert!((mid.left - 315.0).abs() < 0.01);
        assert!((mid.right - 1085.0).abs() < 0.01);
        assert!(mid.r_bl > 0.0 && mid.r_bl < 20.0);
        assert!((mid.tab_bottom - 38.0).abs() < 0.01);
        // Floating -> Classic: rounded caps shrink into the centered Classic pill.
        let floating = ShellShape::floating(1400.0, 36.0, 180.0, 1.0).unwrap();
        let classic = ShellShape::island(Appearance::Classic, (630.0, 5.0, 140.0, 40.0), 20.0);
        let mid = ShellShape::lerp(floating, classic, 0.5);
        assert!(mid.path().is_some());
        assert!(mid.left > 300.0 && mid.left < 630.0);
        assert!((mid.center - 700.0).abs() < 0.01);
        assert!(mid.tab_bottom > floating.tab_bottom && mid.tab_bottom < classic.tab_bottom);
        // The floating tab can be flattened while the shell is still an intermediate pill.
        assert!(floating.has_tab() && !classic.has_tab() && !bar.has_tab());
        let flat_mid = mid.scale_tab(0.0);
        assert!(!flat_mid.has_tab());
        assert!((flat_mid.tab_bottom - flat_mid.bottom).abs() < 0.01);
        // Pure endpoints keep their geometry.
        let end = ShellShape::lerp(floating, classic, 1.0);
        assert_eq!(end.left, classic.left);
        assert_eq!(end.tab_bottom, classic.tab_bottom);
    }

    #[test]
    fn names_round_trip() {
        for a in Appearance::ALL {
            assert_eq!(Appearance::from_name(a.slug()), Some(a));
            assert_eq!(Appearance::from_name(a.label()), Some(a));
        }
        assert_eq!(
            Appearance::from_name(" Curved Notch "),
            Some(Appearance::CurvedNotch)
        );
        assert_eq!(Appearance::from_name("top bar"), Some(Appearance::Bar));
        assert_eq!(
            Appearance::from_name("floating bar"),
            Some(Appearance::Floating)
        );
        assert_eq!(Appearance::from_name("capsule"), Some(Appearance::Notch));
        assert_eq!(Appearance::from_name("nope"), None);
    }
}
