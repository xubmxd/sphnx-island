//! Tray icon loading: freedesktop theme lookup (PNG + SVG), IconPixmap conversion, and the
//! dominant-colour accent used for the bubble ring. Everything here runs in worker threads.

use std::path::{Path, PathBuf};

pub const ICON_PX: u32 = 36;

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn dir_size(name: &str) -> Option<u32> {
    // "32x32", "48", "scalable" ...
    let first = name.split('x').next()?;
    first.parse().ok()
}

/// Walk `dir` (directories only) up to `depth` levels looking for `name.png` / `name.svg`.
/// Returns true as soon as an SVG is found (nothing can beat it).
fn search(dir: &Path, name: &str, depth: u32, best: &mut Option<(i32, PathBuf)>) -> bool {
    for ext in ["svg", "png"] {
        let p = dir.join(format!("{name}.{ext}"));
        if p.is_file() {
            // SVG renders sharp at any size: prefer it; otherwise the PNG nearest to 48 px
            let size = dir
                .components()
                .filter_map(|c| c.as_os_str().to_str().and_then(dir_size))
                .last()
                .unwrap_or(48) as i32;
            let score = if ext == "svg" {
                1000
            } else {
                500 - (size - 48).abs()
            };
            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                *best = Some((score, p));
            }
            if ext == "svg" {
                return true;
            }
        }
    }
    if depth == 0 {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let skip = e.file_name().to_string_lossy() == "cursors";
        if (ft.is_dir() || ft.is_symlink()) && !skip && e.path().is_dir() {
            if search(&e.path(), name, depth - 1, best) {
                return true;
            }
        }
    }
    false
}

/// Directory of an installed icon theme by name (user and system icon dirs).
pub fn theme_dir(theme: &str) -> String {
    if theme.is_empty() {
        return String::new();
    }
    let h = home();
    for base in [
        format!("{h}/.local/share/icons"),
        format!("{h}/.icons"),
        format!("{h}/.local/share/flatpak/exports/share/icons"),
        "/usr/share/icons".to_string(),
        "/usr/local/share/icons".to_string(),
        "/var/lib/flatpak/exports/share/icons".to_string(),
    ] {
        let p = PathBuf::from(&base).join(theme);
        if p.join("index.theme").is_file() {
            return p.to_string_lossy().into_owned();
        }
    }
    String::new()
}

pub fn find_icon(name: &str, theme_path: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') {
        let p = PathBuf::from(name);
        return if p.is_file() { Some(p) } else { None };
    }
    let h = home();
    // Only look in the requested theme (or the configured one) plus hicolor and pixmaps.
    // Walking every directory under ~/.local/share/icons and /usr/share/icons was ~50 ms per
    // lookup and made icon-heavy screens (the app launcher) crawl.
    let mut roots: Vec<String> = Vec::new();
    let mut theme = theme_path.to_string();
    if theme.is_empty() {
        theme = theme_dir(&crate::sys::read_icon_theme());
    }
    if !theme.is_empty() {
        roots.push(theme);
    }
    for base in [
        format!("{h}/.local/share/icons"),
        format!("{h}/.icons"),
        "/usr/share/icons".to_string(),
        "/usr/local/share/icons".to_string(),
        format!("{h}/.local/share/flatpak/exports/share/icons"),
        "/var/lib/flatpak/exports/share/icons".to_string(),
    ] {
        roots.push(format!("{base}/hicolor"));
    }
    roots.push("/usr/share/pixmaps".to_string());
    let mut best: Option<(i32, PathBuf)> = None;
    for r in &roots {
        // Theme trees are size/category/file (2 levels); deeper walks only burn time.
        search(Path::new(r), name, 2, &mut best);
        // An SVG is the best possible match (sharp at any size); stop early.
        if best.as_ref().map(|(s, _)| *s == 1000).unwrap_or(false) {
            break;
        }
    }
    // Last resort for icons only shipped by another installed theme: check each theme folder
    // shallowly (never recurse across all of them for the common case above).
    if best.is_none() {
        for base in [
            format!("{h}/.local/share/icons"),
            format!("{h}/.icons"),
            "/usr/share/icons".to_string(),
            "/usr/local/share/icons".to_string(),
        ] {
            let Ok(rd) = std::fs::read_dir(&base) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if !p.is_dir() || e.file_name().to_string_lossy() == "cursors" {
                    continue;
                }
                if search(&p, name, 2, &mut best) {
                    break;
                }
            }
            if best.is_some() {
                break;
            }
        }
    }
    best.map(|(_, p)| p)
}

fn demultiply(pm: &tiny_skia::Pixmap) -> Vec<u8> {
    let mut out = Vec::with_capacity(pm.data().len());
    for p in pm.data().chunks_exact(4) {
        let a = p[3] as u32;
        if a == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
        } else {
            out.push(((p[0] as u32 * 255 + a / 2) / a).min(255) as u8);
            out.push(((p[1] as u32 * 255 + a / 2) / a).min(255) as u8);
            out.push(((p[2] as u32 * 255 + a / 2) / a).min(255) as u8);
            out.push(a as u8);
        }
    }
    out
}

fn render_svg(path: &Path, px: u32) -> Option<Vec<u8>> {
    let data = std::fs::read(path).ok()?;
    let tree = resvg::usvg::Tree::from_data(&data, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let s = px as f32 / w.max(h);
    let mut pm = tiny_skia::Pixmap::new(px, px)?;
    let t =
        tiny_skia::Transform::from_translate((px as f32 - w * s) / 2.0, (px as f32 - h * s) / 2.0)
            .pre_scale(s, s);
    resvg::render(&tree, t, &mut pm.as_mut());
    Some(demultiply(&pm))
}

/// Straight-alpha RGBA, `px` x `px`.
pub fn load_icon_file(path: &Path, px: u32) -> Option<Vec<u8>> {
    let is_svg = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("svg"))
        .unwrap_or(false);
    if is_svg {
        render_svg(path, px)
    } else {
        crate::thumb::decode_cover(path.to_str()?, px, px)
    }
}

/// StatusNotifierItem IconPixmap entries are (w, h, ARGB32 bytes in network order).
pub fn from_argb_pixmap(entries: &[(i32, i32, Vec<u8>)], px: u32) -> Option<Vec<u8>> {
    // closest size at or above the target, else the largest
    let best = entries
        .iter()
        .filter(|(w, h, d)| *w > 0 && *h > 0 && d.len() >= (*w * *h * 4) as usize)
        .min_by_key(|(w, _, _)| {
            let d = *w - px as i32;
            if d >= 0 {
                d
            } else {
                10_000 - d
            }
        })?;
    let (w, h, data) = (best.0 as u32, best.1 as u32, &best.2);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for p in data.chunks_exact(4).take((w * h) as usize) {
        rgba.extend_from_slice(&[p[1], p[2], p[3], p[0]]);
    }
    let img = image::RgbaImage::from_raw(w, h, rgba)?;
    if w == px && h == px {
        return Some(img.into_raw());
    }
    let r = image::imageops::resize(&img, px, px, image::imageops::FilterType::Triangle);
    Some(r.into_raw())
}

fn hsv(r: f32, g: f32, b: f32) -> (f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let s = if max <= 0.0 { 0.0 } else { (max - min) / max };
    (s, max)
}

/// Ring colour of the bubble (QML: ColorQuantizer depth 2 + chroma / mono pick).
/// Returns RGBA: a colourful icon gives its dominant colour; a grey one a soft ring in its tone;
/// dark or empty icons the neutral hairline.
pub fn accent(rgba: &[u8]) -> [u8; 4] {
    let fallback = [255, 255, 255, 20];
    // 2 bits per channel = 64 bins, top 4 bins act as the quantized palette
    let mut count = [0u32; 64];
    let mut sum = [[0u32; 3]; 64];
    for p in rgba.chunks_exact(4) {
        if p[3] < 128 {
            continue;
        }
        let bin = ((p[0] >> 6) as usize) << 4 | ((p[1] >> 6) as usize) << 2 | (p[2] >> 6) as usize;
        count[bin] += 1;
        for k in 0..3 {
            sum[bin][k] += p[k] as u32;
        }
    }
    let mut order: Vec<usize> = (0..64).filter(|b| count[*b] > 0).collect();
    order.sort_by(|a, b| count[*b].cmp(&count[*a]));
    order.truncate(4);
    let mut best_chroma: Option<(f32, [u8; 3])> = None;
    let mut best_mono: Option<(f32, [u8; 3])> = None;
    for b in order {
        let n = count[b] as f32;
        let c = [
            (sum[b][0] as f32 / n) as u8,
            (sum[b][1] as f32 / n) as u8,
            (sum[b][2] as f32 / n) as u8,
        ];
        let (s, v) = hsv(
            c[0] as f32 / 255.0,
            c[1] as f32 / 255.0,
            c[2] as f32 / 255.0,
        );
        if s >= 0.25 && v >= 0.15 {
            let score = s * 0.7 + v * 0.3;
            if best_chroma.map(|(sc, _)| score > sc).unwrap_or(true) {
                best_chroma = Some((score, c));
            }
        } else if v >= 0.3 && best_mono.map(|(bv, _)| v > bv).unwrap_or(true) {
            best_mono = Some((v, c));
        }
    }
    if let Some((_, c)) = best_chroma {
        return [c[0], c[1], c[2], 255];
    }
    if let Some((_, c)) = best_mono {
        return [c[0], c[1], c[2], 97]; // 0.38 alpha
    }
    fallback
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_prefers_colour_over_grey() {
        let mut img = Vec::new();
        for _ in 0..50 {
            img.extend_from_slice(&[200, 200, 200, 255]); // grey, most pixels
        }
        for _ in 0..10 {
            img.extend_from_slice(&[230, 40, 40, 255]); // red
        }
        let a = accent(&img);
        assert!(a[0] > a[1] + 50 && a[3] == 255);
    }

    #[test]
    fn accent_of_empty_is_hairline() {
        assert_eq!(accent(&[0, 0, 0, 0]), [255, 255, 255, 20]);
    }

    #[test]
    fn argb_to_rgba() {
        let e = vec![(1, 1, vec![255, 10, 20, 30])]; // A R G B
        assert_eq!(from_argb_pixmap(&e, 1).unwrap(), vec![10, 20, 30, 255]);
    }
}
