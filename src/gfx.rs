//! tiny-skia + ab_glyph helpers.

use ab_glyph::{point, Font, FontArc, FontVec, GlyphId, OutlinedGlyph, PxScale, ScaleFont};
use std::path::Path as FsPath;
use std::sync::{Mutex, OnceLock};
use tiny_skia::*;
use unicode_script::{Script, UnicodeScript};

static SCALE_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f80_0000);

/// Output scale (1.0, 1.25, 1.5 ...). All drawing coordinates stay logical;
/// helpers multiply by this so the buffer is rendered at native resolution.
pub fn gscale() -> f32 {
    f32::from_bits(SCALE_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

pub fn set_gscale(s: f32) {
    SCALE_BITS.store(s.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

static SNAP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
static GAMMA_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f1e_b852); // 0.62

/// Snap glyphs to whole pixels (only while nothing is animating).
pub fn set_snap(b: bool) {
    SNAP.store(b, std::sync::atomic::Ordering::Relaxed);
}

/// Content scale about a point, matching QML's `scale` plus `transformOrigin`.
/// Everything the island content draws (shapes and text) goes through this, so
/// the content can grow out of 0.45 without an offscreen buffer.
static CONTENT_BITS: [std::sync::atomic::AtomicU32; 3] = [
    std::sync::atomic::AtomicU32::new(0x3f80_0000), // 1.0
    std::sync::atomic::AtomicU32::new(0),
    std::sync::atomic::AtomicU32::new(0),
];

pub fn set_content_scale(scale: f32, cx: f32, cy: f32) {
    use std::sync::atomic::Ordering::Relaxed;
    CONTENT_BITS[0].store(scale.to_bits(), Relaxed);
    CONTENT_BITS[1].store(cx.to_bits(), Relaxed);
    CONTENT_BITS[2].store(cy.to_bits(), Relaxed);
}

/// Local transform inside the content: scale `r` about (ox, oy), then translate x by `tx`
/// (QML `Scale` + `Translate` on a card). Applied before the content scale.
static LOCAL_BITS: [std::sync::atomic::AtomicU32; 4] = [
    std::sync::atomic::AtomicU32::new(0x3f80_0000), // r = 1.0
    std::sync::atomic::AtomicU32::new(0),
    std::sync::atomic::AtomicU32::new(0),
    std::sync::atomic::AtomicU32::new(0),
];

pub fn set_local_transform(r: f32, ox: f32, oy: f32, tx: f32) {
    use std::sync::atomic::Ordering::Relaxed;
    LOCAL_BITS[0].store(r.max(0.001).to_bits(), Relaxed);
    LOCAL_BITS[1].store(ox.to_bits(), Relaxed);
    LOCAL_BITS[2].store(oy.to_bits(), Relaxed);
    LOCAL_BITS[3].store(tx.to_bits(), Relaxed);
}

pub fn reset_local_transform() {
    LOCAL_BITS[0].store(1.0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
    LOCAL_BITS[3].store(0, std::sync::atomic::Ordering::Relaxed);
}

fn local_transform() -> (f32, f32, f32, f32) {
    use std::sync::atomic::Ordering::Relaxed;
    (
        f32::from_bits(LOCAL_BITS[0].load(Relaxed)),
        f32::from_bits(LOCAL_BITS[1].load(Relaxed)),
        f32::from_bits(LOCAL_BITS[2].load(Relaxed)),
        f32::from_bits(LOCAL_BITS[3].load(Relaxed)),
    )
}

fn local_active() -> bool {
    let (r, _, _, tx) = local_transform();
    (r - 1.0).abs() > 1e-4 || tx.abs() > 1e-4
}

pub fn reset_content_scale() {
    CONTENT_BITS[0].store(1.0f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// Presentation projection of the active appearance preset (e.g. the Notch's half-size pill),
/// applied after the content scale. Layout keeps its logical coordinates; shapes and text are
/// rendered through the projection and pointer positions are mapped back by `main.rs`, so one
/// factor owns the whole presentation and nothing needs a second scale.
static SCENE_BITS: [std::sync::atomic::AtomicU32; 3] = [
    std::sync::atomic::AtomicU32::new(0x3f80_0000), // 1.0
    std::sync::atomic::AtomicU32::new(0),
    std::sync::atomic::AtomicU32::new(0),
];

pub fn set_scene_scale(scale: f32, px: f32, py: f32) {
    use std::sync::atomic::Ordering::Relaxed;
    SCENE_BITS[0].store(scale.to_bits(), Relaxed);
    SCENE_BITS[1].store(px.to_bits(), Relaxed);
    SCENE_BITS[2].store(py.to_bits(), Relaxed);
}

pub fn reset_scene_scale() {
    use std::sync::atomic::Ordering::Relaxed;
    SCENE_BITS[0].store(1.0f32.to_bits(), Relaxed);
    SCENE_BITS[1].store(0, Relaxed);
    SCENE_BITS[2].store(0, Relaxed);
}

/// `(scale, anchor x, anchor y)` of the active presentation projection, in logical px.
pub fn scene_scale() -> (f32, f32, f32) {
    use std::sync::atomic::Ordering::Relaxed;
    (
        f32::from_bits(SCENE_BITS[0].load(Relaxed)),
        f32::from_bits(SCENE_BITS[1].load(Relaxed)),
        f32::from_bits(SCENE_BITS[2].load(Relaxed)),
    )
}

fn content_scale() -> f32 {
    f32::from_bits(CONTENT_BITS[0].load(std::sync::atomic::Ordering::Relaxed))
}

fn content_center() -> (f32, f32) {
    use std::sync::atomic::Ordering::Relaxed;
    (
        f32::from_bits(CONTENT_BITS[1].load(Relaxed)),
        f32::from_bits(CONTENT_BITS[2].load(Relaxed)),
    )
}

/// Text coverage exponent: lower = heavier/brighter text. ISLAND_TEXT_GAMMA overrides.
pub fn set_text_gamma(g: f32) {
    GAMMA_BITS.store(
        g.clamp(0.3, 1.2).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn text_gamma() -> f32 {
    f32::from_bits(GAMMA_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

/// Font size whose physical size is a whole number of pixels (crisper, stable metrics).
fn eff_px(px: f32) -> f32 {
    let s = gscale();
    ((px * s).round().max(1.0)) / s
}

fn tf_content() -> Transform {
    let gs = gscale();
    let cs = content_scale();
    let (sc, spx, spy) = scene_scale();
    if (cs - 1.0).abs() < 1e-4 && (sc - 1.0).abs() < 1e-4 {
        return Transform::from_scale(gs, gs);
    }
    // Logical virtual point -> content scale about its centre -> scene scale about its anchor.
    let (cx, cy) = content_center();
    let a = cs * sc;
    let tx = spx * (1.0 - sc) + sc * cx * (1.0 - cs);
    let ty = spy * (1.0 - sc) + sc * cy * (1.0 - cs);
    Transform::from_row(a * gs, 0.0, 0.0, a * gs, tx * gs, ty * gs)
}

pub fn tf() -> Transform {
    let base = tf_content();
    if !local_active() {
        return base;
    }
    let (r, ox, oy, tx) = local_transform();
    base.pre_concat(
        Transform::from_translate(ox + tx, oy)
            .pre_scale(r, r)
            .pre_translate(-ox, -oy),
    )
}

pub struct Fonts {
    pub regular: FontVec,
    pub bold: FontVec,
    pub fake_bold: bool,
    /// 500 / 600 weights (None -> fall back to regular / bold)
    pub medium: Option<FontVec>,
    pub semibold: Option<FontVec>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weight {
    Regular,
    Medium,
    Semi,
    Bold,
}

impl Fonts {
    /// Font for a weight, and whether it needs the fake-bold double strike.
    pub fn weight(&self, w: Weight) -> (&FontVec, bool) {
        match w {
            Weight::Regular => (&self.regular, false),
            Weight::Medium => (self.medium.as_ref().unwrap_or(&self.regular), false),
            Weight::Semi => match &self.semibold {
                Some(f) => (f, false),
                None => (&self.bold, self.fake_bold),
            },
            Weight::Bold => (&self.bold, self.fake_bold),
        }
    }
}

static TRACK_BITS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Letter spacing in logical px applied by `text_width` / `draw_text` until reset to 0.
pub fn set_tracking(t: f32) {
    TRACK_BITS.store(t.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

fn tracking() -> f32 {
    f32::from_bits(TRACK_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

fn walk(dir: &FsPath, depth: u32, f: &mut dyn FnMut(&FsPath)) {
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, depth - 1, f);
        } else {
            f(&p);
        }
    }
}

fn find_font(exact: &[&str]) -> Option<Vec<u8>> {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        "/usr/share/fonts".to_string(),
        "/usr/local/share/fonts".to_string(),
        format!("{home}/.local/share/fonts"),
        format!("{home}/.fonts"),
    ];
    for want in exact {
        let mut found: Option<std::path::PathBuf> = None;
        for d in &dirs {
            walk(FsPath::new(d), 6, &mut |p| {
                if found.is_some() {
                    return;
                }
                if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
                    if n.eq_ignore_ascii_case(want) {
                        found = Some(p.to_path_buf());
                    }
                }
            });
            if found.is_some() {
                break;
            }
        }
        if let Some(p) = found {
            if let Ok(b) = std::fs::read(p) {
                return Some(b);
            }
        }
    }
    None
}

/// One weight instance of a variable font (wght axis).
fn variable_instance(bytes: &[u8], wght: f32) -> Option<FontVec> {
    use ab_glyph::VariableFont;
    let mut f = FontVec::try_from_vec(bytes.to_vec()).ok()?;
    if f.set_variation(b"wght", wght) {
        Some(f)
    } else {
        None
    }
}

fn static_font(names: &[&str]) -> Option<FontVec> {
    find_font(names).and_then(|b| FontVec::try_from_vec(b).ok())
}

// ---------------------------------------------------------------------------
// Non-Latin text: fallback faces + shaping
// ---------------------------------------------------------------------------
// Inter covers Latin, Greek and Cyrillic only, but lyrics (and any other user
// text) can be Devanagari, Arabic/Urdu, CJK, Thai, ... Strings the primary face
// cannot draw are shaped with HarfBuzz and rasterized with the first fallback
// face that has the glyphs. Everything the primary font covers keeps the plain
// ab_glyph path, so Latin metrics and cost are unchanged.

struct FbFace {
    /// Memory-mapped fallback face: file-backed clean pages, so a big CJK collection only
    /// charges RSS for the tables/glyphs actually touched instead of its full ~19 MB file.
    font: FontArc,
}

impl FbFace {
    fn covers(&self, c: char) -> bool {
        self.font.glyph_id(c) != GlyphId(0)
    }
}

/// Read-only memory map of a font file, kept for the life of the process (fallback faces are
/// cached once and loaded lazily). Returns a `'static` slice; the mapping is intentionally never
/// unmapped.
fn map_font_file(path: &FsPath) -> Option<&'static [u8]> {
    use std::os::unix::io::AsRawFd;
    let f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len() as usize;
    if len == 0 {
        return None;
    }
    unsafe {
        let ptr = libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            f.as_raw_fd(),
            0,
        );
        if ptr == libc::MAP_FAILED {
            return None;
        }
        Some(std::slice::from_raw_parts(ptr as *const u8, len))
    }
}

#[derive(Default)]
struct FbCache {
    faces: Vec<FbFace>,
    tried: Vec<&'static str>,
    index: Option<std::collections::HashMap<String, std::path::PathBuf>>,
}

static FALLBACK: OnceLock<Mutex<FbCache>> = OnceLock::new();

fn fb_cache() -> &'static Mutex<FbCache> {
    FALLBACK.get_or_init(|| Mutex::new(FbCache::default()))
}

// Fallback faces are chosen per script by `preferred_face` and mapped lazily.

impl FbCache {
    /// Probe one candidate once; returns the index of the loaded face.
    fn load(&mut self, name: &'static str) -> Option<usize> {
        if self.tried.iter().any(|t| *t == name) {
            return None;
        }
        self.tried.push(name);
        let path = self.lookup(name)?;
        let bytes = map_font_file(&path)?;
        let font = FontArc::try_from_slice(bytes).ok()?;
        self.faces.push(FbFace { font });
        Some(self.faces.len() - 1)
    }

    fn lookup(&mut self, name: &str) -> Option<std::path::PathBuf> {
        if self.index.is_none() {
            let home = std::env::var("HOME").unwrap_or_default();
            let dirs = [
                "/usr/share/fonts".to_string(),
                "/usr/local/share/fonts".to_string(),
                format!("{home}/.local/share/fonts"),
                format!("{home}/.fonts"),
            ];
            let mut map = std::collections::HashMap::new();
            for d in &dirs {
                walk(FsPath::new(d), 6, &mut |p| {
                    if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
                        map.entry(n.to_ascii_lowercase())
                            .or_insert_with(|| p.to_path_buf());
                    }
                });
            }
            self.index = Some(map);
        }
        self.index
            .as_ref()?
            .get(&name.to_ascii_lowercase())
            .cloned()
    }

    /// Load the fallback face for the char's script (if any); returns its index. Unsupported
    /// characters (emoji, symbols) stay on the primary face: never scan every candidate, which
    /// used to pull the whole ~19 MB Noto CJK collection (plus all other scripts) into RAM just
    /// because a track title contained one emoji.
    fn find(&mut self, c: char) -> Option<usize> {
        if let Some(i) = self.faces.iter().position(|f| f.covers(c)) {
            return Some(i);
        }
        let name = preferred_face(c)?;
        if let Some(i) = self.load(name) {
            if self.faces[i].covers(c) {
                return Some(i);
            }
        }
        None
    }
}

/// Candidate that should be probed first for a char's script.
fn preferred_face(c: char) -> Option<&'static str> {
    Some(match c.script() {
        Script::Devanagari => "NotoSansDevanagari-Regular.ttf",
        Script::Bengali => "NotoSansBengali-Regular.ttf",
        Script::Gurmukhi => "NotoSansGurmukhi-Regular.ttf",
        Script::Gujarati => "NotoSansGujarati-Regular.ttf",
        Script::Oriya => "NotoSansOriya-Regular.ttf",
        Script::Tamil => "NotoSansTamil-Regular.ttf",
        Script::Telugu => "NotoSansTelugu-Regular.ttf",
        Script::Kannada => "NotoSansKannada-Regular.ttf",
        Script::Malayalam => "NotoSansMalayalam-Regular.ttf",
        Script::Sinhala => "NotoSansSinhala-Regular.ttf",
        Script::Thai => "NotoSansThai-Regular.ttf",
        Script::Lao => "NotoSansLao-Regular.ttf",
        Script::Khmer => "NotoSansKhmer-Regular.ttf",
        Script::Myanmar => "NotoSansMyanmar-Regular.ttf",
        Script::Georgian => "NotoSansGeorgian-Regular.ttf",
        Script::Armenian => "NotoSansArmenian-Regular.ttf",
        Script::Ethiopic => "NotoSansEthiopic-Regular.ttf",
        Script::Syriac => "NotoSansSyriac-Regular.ttf",
        Script::Arabic => "NotoSansArabic-Regular.ttf",
        Script::Hebrew => "NotoSansHebrew-Regular.ttf",
        Script::Thaana => "NotoSansThaana-Regular.ttf",
        Script::Han | Script::Hiragana | Script::Katakana | Script::Bopomofo | Script::Hangul => {
            "NotoSansCJK-Regular.ttc"
        }
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FaceId {
    Primary,
    Fb(usize),
}

fn face_for(primary: &FontVec, c: char) -> FaceId {
    if primary.glyph_id(c) != GlyphId(0) {
        return FaceId::Primary;
    }
    match fb_cache().lock().unwrap().find(c) {
        Some(i) => FaceId::Fb(i),
        None => FaceId::Primary,
    }
}

/// Scripts that need reordering / joining / mark positioning, so HarfBuzz must
/// run even when the primary face happens to have the glyphs.
fn complex_script(c: char) -> bool {
    matches!(c as u32,
        0x0300..=0x036F // combining diacritics
        | 0x0590..=0x05FF // Hebrew
        | 0x0600..=0x06FF | 0x0700..=0x074F | 0x0750..=0x077F | 0x08A0..=0x08FF // Arabic / Syriac / Thaana
        | 0x0900..=0x0DFF // Indic (Devanagari .. Sinhala)
        | 0x0E00..=0x0E7F | 0x0E80..=0x0EFF // Thai / Lao
        | 0x1000..=0x109F | 0x10A0..=0x10FF | 0x1100..=0x11FF // Myanmar / Georgian / Hangul Jamo
        | 0x1780..=0x17FF | 0x1A20..=0x1AAF // Khmer / Tai Tham
        | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF // CJK / Hangul
        | 0xF900..=0xFAFF | 0xFB00..=0xFDFF | 0xFE70..=0xFEFF)
}

fn needs_shaping(font: &FontVec, s: &str) -> bool {
    // shaping is only worth running for text that actually needs it; the common case
    // (plain ASCII on every draw) should not take the per-char font lookup at all
    if s.is_ascii() && !s.chars().any(complex_script) {
        return false;
    }
    s.chars().any(|c| {
        if c.is_ascii() || c.is_control() {
            return false;
        }
        complex_script(c) || font.glyph_id(c) == GlyphId(0)
    })
}

struct SGlyph {
    gid: u16,
    /// offsets/advance in logical px at the requested size
    x: f32,
    y: f32,
    adv: f32,
}

struct SRun {
    /// None = the primary face; Some = a fallback face kept alive outside the lock
    font: Option<FontArc>,
    glyphs: Vec<SGlyph>,
}

fn shape_into<F: Font>(font: &F, text: &str, px: f32, rtl: bool, out: &mut Vec<SGlyph>) {
    let Some(face) = rustybuzz::Face::from_slice(font.font_data(), 0) else {
        return;
    };
    let upem = face.units_per_em().max(1) as f32;
    let units = px / upem;
    let mut buf = rustybuzz::UnicodeBuffer::new();
    buf.push_str(text);
    buf.set_direction(if rtl {
        rustybuzz::Direction::RightToLeft
    } else {
        rustybuzz::Direction::LeftToRight
    });
    buf.guess_segment_properties();
    let shaped = rustybuzz::shape(&face, &[], buf);
    // one scale lookup per run, not per glyph
    let sf = font.as_scaled(PxScale::from(px));
    let glyphs = shaped
        .glyph_infos()
        .iter()
        .zip(shaped.glyph_positions().iter())
        .map(|(i, p)| SGlyph {
            gid: i.glyph_id as u16,
            x: p.x_offset as f32 * units,
            y: p.y_offset as f32 * units,
            adv: if i.glyph_id == 0 {
                0.0
            } else {
                sf.h_advance(GlyphId(i.glyph_id as u16))
            },
        });
    out.extend(glyphs);
}

/// Layout a string as visual runs: bidi-reordered, then split by fallback face
/// (RTL runs are split in logical order and drawn right-to-left).
fn shaped_runs(primary: &FontVec, s: &str, px: f32) -> Vec<SRun> {
    let bidi = unicode_bidi::BidiInfo::new(s, None);
    let Some(para) = bidi.paragraphs.first() else {
        return Vec::new();
    };
    let (levels, runs) = bidi.visual_runs(para, para.range.clone());
    let mut out: Vec<SRun> = Vec::new();
    for range in runs {
        let rtl = levels[range.start].is_rtl();
        let mut subs: Vec<(FaceId, std::ops::Range<usize>)> = Vec::new();
        for (off, c) in s[range.clone()].char_indices() {
            let id = face_for(primary, c);
            let at = range.start + off;
            match subs.last_mut() {
                Some((lid, r)) if *lid == id => r.end = at + c.len_utf8(),
                _ => subs.push((id, at..at + c.len_utf8())),
            }
        }
        if rtl {
            // visual order of the pieces inside a right-to-left run
            subs.reverse();
        }
        for (id, r) in subs {
            let font = match id {
                FaceId::Primary => None,
                FaceId::Fb(i) => fb_cache()
                    .lock()
                    .unwrap()
                    .faces
                    .get(i)
                    .map(|f| f.font.clone()),
            };
            let mut glyphs = Vec::new();
            match &font {
                Some(f) => shape_into(f, &s[r], px, rtl, &mut glyphs),
                None => shape_into(primary, &s[r], px, rtl, &mut glyphs),
            }
            out.push(SRun { font, glyphs });
        }
    }
    out
}

/// Alpha-blend one rasterized glyph into the buffer (coverage gamma + opacity).
fn blit_glyph(
    og: &OutlinedGlyph,
    data: &mut [u8],
    pw: i32,
    ph: i32,
    color: [u8; 3],
    alpha: f32,
    gamma: f32,
) {
    let b = og.px_bounds();
    let (bx, by) = (b.min.x as i32, b.min.y as i32);
    og.draw(|gx, gy, cov| {
        let px_ = bx + gx as i32;
        let py_ = by + gy as i32;
        if px_ < 0 || py_ < 0 || px_ >= pw || py_ >= ph {
            return;
        }
        // coverage boost: light text on a dark island looks thin without it
        let a = (cov.clamp(0.0, 1.0).powf(gamma) * alpha).clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let i = ((py_ * pw + px_) * 4) as usize;
        let inv = 1.0 - a;
        data[i] = (color[0] as f32 * a + data[i] as f32 * inv) as u8;
        data[i + 1] = (color[1] as f32 * a + data[i + 1] as f32 * inv) as u8;
        data[i + 2] = (color[2] as f32 * a + data[i + 2] as f32 * inv) as u8;
        data[i + 3] = (255.0 * a + data[i + 3] as f32 * inv) as u8;
    });
}

impl Fonts {
    /// Resolution order (Tide): Inter Display -> Inter -> variable Inter -> DejaVu/Liberation/Noto.
    pub fn load() -> Result<Fonts, String> {
        let variable = find_font(&[
            "InterVariable.ttf",
            "Inter-Variable.ttf",
            "InterDisplay-Variable.ttf",
        ]);

        let regular = static_font(&[
            "InterDisplay-Regular.ttf",
            "InterDisplay-Regular.otf",
            "Inter-Regular.ttf",
            "Inter-Regular.otf",
        ])
        .or_else(|| variable.as_ref().and_then(|v| variable_instance(v, 400.0)))
        .or_else(|| {
            static_font(&[
                "Inter.ttf",
                "DejaVuSans.ttf",
                "LiberationSans-Regular.ttf",
                "NotoSans-Regular.ttf",
            ])
        })
        .ok_or("no usable font found (install Inter or DejaVu)")?;

        let real_bold = static_font(&[
            "InterDisplay-Bold.ttf",
            "InterDisplay-Bold.otf",
            "Inter-Bold.ttf",
            "Inter-Bold.otf",
        ])
        .or_else(|| variable.as_ref().and_then(|v| variable_instance(v, 700.0)))
        .or_else(|| {
            static_font(&[
                "DejaVuSans-Bold.ttf",
                "LiberationSans-Bold.ttf",
                "NotoSans-Bold.ttf",
            ])
        });
        let (bold, fake_bold) = match real_bold {
            Some(b) => (b, false),
            None => {
                let again =
                    static_font(&["Inter-Regular.ttf", "InterVariable.ttf", "DejaVuSans.ttf"])
                        .ok_or("font reload failed")?;
                (again, true)
            }
        };

        let medium = static_font(&[
            "InterDisplay-Medium.ttf",
            "InterDisplay-Medium.otf",
            "Inter-Medium.ttf",
            "Inter-Medium.otf",
        ])
        .or_else(|| variable.as_ref().and_then(|v| variable_instance(v, 500.0)));
        let semibold = static_font(&[
            "InterDisplay-SemiBold.ttf",
            "InterDisplay-SemiBold.otf",
            "Inter-SemiBold.ttf",
            "Inter-SemiBold.otf",
        ])
        .or_else(|| variable.as_ref().and_then(|v| variable_instance(v, 600.0)));

        Ok(Fonts {
            regular,
            bold,
            fake_bold,
            medium,
            semibold,
        })
    }
}

pub fn rgba(rgb: [u8; 3], a: f32) -> Color {
    Color::from_rgba8(rgb[0], rgb[1], rgb[2], (a.clamp(0.0, 1.0) * 255.0) as u8)
}

pub fn text_width(font: &FontVec, px: f32, s: &str) -> f32 {
    // same glyph size `draw_text` uses: rounded in screen px, including the presentation
    // projection, so a line's measured advance never drifts from the one that is drawn
    let px = eff_px(px * scene_scale().0) / scene_scale().0;
    let tr = tracking();
    if needs_shaping(font, s) {
        return shaped_runs(font, s, px)
            .iter()
            .flat_map(|r| r.glyphs.iter())
            .map(|g| g.adv + tr)
            .sum();
    }
    let sf = font.as_scaled(PxScale::from(px));
    let mut w = 0.0;
    let mut prev = None;
    for c in s.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = prev {
            w += sf.kern(p, id);
        }
        w += sf.h_advance(id) + tr;
        prev = Some(id);
    }
    w
}

pub fn elide(font: &FontVec, px: f32, s: &str, max_w: f32) -> String {
    if text_width(font, px, s) <= max_w {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() {
        out.pop();
        let cand = format!("{}…", out.trim_end());
        if text_width(font, px, &cand) <= max_w {
            return cand;
        }
    }
    String::new()
}

/// Keep the tail when the string is wider than `max_w` (long folder paths).
pub fn elide_start(font: &FontVec, px: f32, s: &str, max_w: f32) -> String {
    if text_width(font, px, s) <= max_w {
        return s.to_string();
    }
    let mut out: String = s.to_string();
    while !out.is_empty() {
        out.remove(0);
        let cand = format!("…{out}");
        if text_width(font, px, &cand) <= max_w {
            return cand;
        }
    }
    "…".to_string()
}

/// Rasterize one shaped run (fallback faces use `FontArc`, primary uses `FontVec`).
#[allow(clippy::too_many_arguments)]
fn draw_shaped_run<F: Font>(
    face: &F,
    glyphs: &[SGlyph],
    mut cx: f32,
    scale: f32,
    px_scale: f32,
    baseline: f32,
    snap: bool,
    data: &mut [u8],
    pw: i32,
    ph: i32,
    color: [u8; 3],
    alpha: f32,
    gamma: f32,
    track_px: f32,
) -> f32 {
    for g in glyphs {
        let gx = cx + g.x * scale;
        // HarfBuzz offsets are y-up; the buffer is y-down
        let gy = baseline - g.y * scale;
        // rasterize at exactly the size drawn: outlines are cached per outlined glyph and the
        // regular/fallback faces packed into one shaped line were sharing 1:1 entries, so a face
        // could outline at another face's size (advance ~4% too wide there)
        let glyph = GlyphId(g.gid).with_scale_and_position(
            PxScale::from(px_scale),
            point(if snap { gx.round() } else { gx }, gy),
        );
        if let Some(og) = face.outline_glyph(glyph) {
            blit_glyph(&og, data, pw, ph, color, alpha, gamma);
        }
        cx += g.adv * scale + track_px;
    }
    cx
}

/// Draw one line with its left edge at `x`, vertically centered on `cy`.
/// Returns the advance width.
pub fn draw_text(
    pm: &mut Pixmap,
    font: &FontVec,
    px: f32,
    x: f32,
    cy: f32,
    color: [u8; 3],
    alpha: f32,
    s: &str,
) -> f32 {
    // local card transform (scale about a point + x shift), applied before the content scale
    let (lr, lox, loy, ltx) = local_transform();
    let local_on = local_active();
    let x = if local_on {
        lox + lr * (x - lox) + ltx
    } else {
        x
    };
    let cy = if local_on { loy + lr * (cy - loy) } else { cy };
    let gs = gscale();
    let cs = content_scale();
    let (sc, spx, spy) = scene_scale();
    // rounding happens in screen px, so the presentation projection belongs in the size too
    let px = eff_px(if local_on { px * lr * sc } else { px * sc }) / sc;
    // the presentation projection changes the glyph size too: snapping would jitter
    let scaled = (cs - 1.0).abs() > 1e-4 || (sc - 1.0).abs() > 1e-4 || local_on;
    let snap = SNAP.load(std::sync::atomic::Ordering::Relaxed) && !scaled;
    let gamma = text_gamma();
    // letter spacing in physical px (logical tracking * output * content * scene scale)
    let track_px = tracking() * gs * cs * sc;
    let base_scale = PxScale::from(px * gs);
    let sf = font.as_scaled(PxScale::from(px * gs * cs * sc));
    // snap baseline to a whole pixel: horizontal strokes stay crisp
    let base = font.as_scaled(base_scale);
    let baseline0 = cy * gs + (base.ascent() + base.descent()) / 2.0;
    let (ccx, ccy) = content_center();
    let (ccx, ccy) = (ccx * gs, ccy * gs);
    let baseline_f = if scaled {
        ccy + (baseline0 - ccy) * cs
    } else {
        baseline0
    };
    // scene transform is applied in logical surface space, then mapped to device pixels
    let scene_origin = spy * gs;
    let baseline_f = scene_origin + sc * (baseline_f - scene_origin);
    let baseline = if snap { baseline_f.round() } else { baseline_f };
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    let x0 = if scaled {
        ccx + (x * gs - ccx) * cs
    } else {
        x * gs
    };
    let scene_x = spx * gs;
    let x0 = scene_x + sc * (x0 - scene_x);
    if needs_shaping(font, s) {
        let mut cx = x0;
        for run in shaped_runs(font, s, px) {
            let gs_cs_sc = gs * cs * sc;
            match &run.font {
                Some(face) => {
                    cx = draw_shaped_run(
                        face,
                        &run.glyphs,
                        cx,
                        gs_cs_sc,
                        px * gs_cs_sc,
                        baseline,
                        snap,
                        data,
                        pw,
                        ph,
                        color,
                        alpha,
                        gamma,
                        track_px,
                    );
                }
                None => {
                    cx = draw_shaped_run(
                        font,
                        &run.glyphs,
                        cx,
                        gs_cs_sc,
                        px * gs_cs_sc,
                        baseline,
                        snap,
                        data,
                        pw,
                        ph,
                        color,
                        alpha,
                        gamma,
                        track_px,
                    );
                }
            }
        }
        let adv = (cx - x0) / (gs * cs * sc);
        return if local_on { adv / lr } else { adv };
    }
    let mut cx = x0;
    let mut prev = None;
    for c in s.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = prev {
            cx += sf.kern(p, id);
        }
        // snap glyph origin to a whole pixel: vertical stems stay crisp
        let gx = if snap { cx.round() } else { cx };
        let glyph =
            id.with_scale_and_position(PxScale::from(px * gs * cs * sc), point(gx, baseline));
        if let Some(og) = font.outline_glyph(glyph) {
            blit_glyph(&og, data, pw, ph, color, alpha, gamma);
        }
        cx += sf.h_advance(id) + track_px;
        prev = Some(id);
    }
    let adv = (cx - x0) / (gs * cs * sc);
    if local_on {
        adv / lr
    } else {
        adv
    }
}

pub fn text_centered(
    pm: &mut Pixmap,
    font: &FontVec,
    px: f32,
    cx: f32,
    cy: f32,
    color: [u8; 3],
    alpha: f32,
    s: &str,
) {
    let w = text_width(font, px, s);
    draw_text(pm, font, px, cx - w / 2.0, cy, color, alpha, s);
}

pub fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    if w <= 0.5 || h <= 0.5 {
        return None;
    }
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let k = 0.552_284_75 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

pub fn fill_rrect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
    if let Some(p) = rrect_path(x, y, w, h, r) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pm.fill_path(&p, &paint, FillRule::Winding, tf(), None);
    }
}

pub fn stroke_rrect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    lw: f32,
    color: Color,
) {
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

pub fn fill_circle(pm: &mut Pixmap, cx: f32, cy: f32, r: f32, color: Color) {
    fill_rrect(pm, cx - r, cy - r, r * 2.0, r * 2.0, r, color);
}

pub fn line(pm: &mut Pixmap, x1: f32, y1: f32, x2: f32, y2: f32, lw: f32, color: Color) {
    let mut pb = PathBuilder::new();
    pb.move_to(x1, y1);
    pb.line_to(x2, y2);
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        let stroke = Stroke {
            width: lw,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pm.stroke_path(&p, &paint, &stroke, tf(), None);
    }
}

/// Greedy word wrap. Last line is elided if text is cut by `max_lines`.
pub fn wrap(font: &FontVec, px: f32, s: &str, max_w: f32, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut truncated = false;
    'outer: for word in s.split_whitespace() {
        // hard-split words wider than the box
        let mut pieces: Vec<String> = Vec::new();
        if text_width(font, px, word) > max_w {
            let mut p = String::new();
            for ch in word.chars() {
                let mut t = p.clone();
                t.push(ch);
                if text_width(font, px, &t) > max_w && !p.is_empty() {
                    pieces.push(std::mem::take(&mut p));
                }
                p.push(ch);
            }
            if !p.is_empty() {
                pieces.push(p);
            }
        } else {
            pieces.push(word.to_string());
        }
        for piece in pieces {
            let cand = if cur.is_empty() {
                piece.clone()
            } else {
                format!("{cur} {piece}")
            };
            if text_width(font, px, &cand) <= max_w {
                cur = cand;
            } else {
                lines.push(std::mem::take(&mut cur));
                if lines.len() >= max_lines {
                    truncated = true;
                    break 'outer;
                }
                cur = piece;
            }
        }
    }
    if !truncated && !cur.is_empty() {
        lines.push(cur);
        if lines.len() > max_lines {
            lines.truncate(max_lines);
            truncated = true;
        }
    }
    if truncated {
        if let Some(last) = lines.last_mut() {
            let with = format!("{last}…");
            *last = elide(font, px, &with, max_w);
            if !last.ends_with('…') {
                *last = elide(font, px, &format!("{last} …"), max_w);
            }
        }
    }
    lines
}

pub fn fill_rect(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color) {
    if let Some(r) = Rect::from_xywh(x, y, w, h) {
        let mut paint = Paint::default();
        paint.set_color(color);
        pm.fill_rect(r, &paint, tf(), None);
    }
}

/// Multiply `pm` by `mask` inside one rect only, exactly like `Pixmap::apply_mask` does over
/// the whole surface. The island mask is zero outside the island shape, so only the shape's
/// bounding box needs the (premultiplied) RGBA multiply; the rest of the surface is already
/// zero before the content is drawn. This keeps the per-frame clip off the full 1000x680
/// surface, which `Pixmap::apply_mask` walks even when only a 40 px pill is on screen.
///
/// `Pixmap::apply_mask` requires `mask` to be the same size as `pm`; same here.
/// Zero every pixel outside `x0,y0..x1,y1` (surface px).
///
/// The clip mask used to be multiplied over the whole surface, which silently wiped anything
/// drawn outside the island shape. Some content does spill there: while a tall panel collapses,
/// its outgoing layout is still drawn at its own y offsets, beyond the shrinking island rect.
/// With the mask restricted to the island's bbox that spill stays in the buffer and the
/// compositor keeps it on screen (it stops being damaged once the pill is small). Since the
/// bubbles and the tray are drawn *after* the mask, they are drawn after this and unaffected.
pub fn clear_outside_rect(pm: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    if w <= 0 || h <= 0 {
        return;
    }
    let rx0 = (x0.floor() as i32).clamp(0, w) as usize;
    let rx1 = (x1.ceil() as i32).clamp(0, w) as usize;
    let ry0 = (y0.floor() as i32).clamp(0, h);
    let ry1 = (y1.ceil() as i32).clamp(0, h);
    let stride = (w as usize) * 4;
    let data = pm.data_mut();
    if ry0 > 0 {
        data[..(ry0 as usize) * stride].fill(0);
    }
    if ry1 < h {
        data[(ry1 as usize) * stride..].fill(0);
    }
    for y in ry0..ry1 {
        let row = (y as usize) * stride;
        data[row..row + rx0 * 4].fill(0);
        data[row + rx1 * 4..row + stride].fill(0);
    }
}

pub fn apply_mask_rect(pm: &mut Pixmap, mask: &Mask, x0: f32, y0: f32, x1: f32, y1: f32) {
    if mask.width() != pm.width() || mask.height() != pm.height() {
        return;
    }
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let (mw, mh) = (mask.width() as i32, mask.height() as i32);
    let (ax0, ay0) = (x0.floor() as i32, y0.floor() as i32);
    let (ax1, ay1) = (x1.ceil() as i32 + 1, y1.ceil() as i32 + 1);
    let (rx0, ry0) = (ax0.max(0), ay0.max(0));
    let (rx1, ry1) = (ax1.min(pw).min(mw), ay1.min(ph).min(mh));
    if rx1 <= rx0 || ry1 <= ry0 {
        return;
    }
    let stride = pw as usize;
    let data = pm.data_mut();
    let mdata = mask.data();
    for y in ry0..ry1 {
        let row = y as usize * stride;
        let mrow = y as usize * mask.width() as usize;
        let start = (row + rx0 as usize) * 4;
        let end = (row + rx1 as usize) * 4;
        let mstart = mrow + rx0 as usize;
        let mrow_bytes = &mdata[mstart..mrow + rx1 as usize];
        let pixels = &mut data[start..end];
        for (px, &m) in pixels.chunks_exact_mut(4).zip(mrow_bytes) {
            if m == 0 {
                px.copy_from_slice(&[0, 0, 0, 0]);
            } else if m != 255 {
                let a = m as u32;
                px[0] = ((px[0] as u32 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u32 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u32 * a + 127) / 255) as u8;
                px[3] = ((px[3] as u32 * a + 127) / 255) as u8;
            }
        }
    }
}

/// Smooth bell silhouette (dome + rim + clapper). `s` = scale (1.0 ~ 14px tall).
pub fn bell(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: Color) {
    let top = cy - 5.6 * s;
    let bottom = cy + 2.6 * s;
    let mut pb = PathBuilder::new();
    pb.move_to(cx - 5.1 * s, bottom);
    pb.cubic_to(
        cx - 3.6 * s,
        bottom - 0.6 * s,
        cx - 4.1 * s,
        top + 2.4 * s,
        cx - 2.5 * s,
        top + 0.9 * s,
    );
    pb.cubic_to(
        cx - 1.7 * s,
        top + 0.1 * s,
        cx - 0.8 * s,
        top - 0.3 * s,
        cx,
        top - 0.3 * s,
    );
    pb.cubic_to(
        cx + 0.8 * s,
        top - 0.3 * s,
        cx + 1.7 * s,
        top + 0.1 * s,
        cx + 2.5 * s,
        top + 0.9 * s,
    );
    pb.cubic_to(
        cx + 4.1 * s,
        top + 2.4 * s,
        cx + 3.6 * s,
        bottom - 0.6 * s,
        cx + 5.1 * s,
        bottom,
    );
    pb.close();
    if let Some(p) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = true;
        pm.fill_path(&p, &paint, FillRule::Winding, tf(), None);
    }
    fill_circle(pm, cx, top - 0.6 * s, 1.15 * s, color);
    fill_rrect(pm, cx - 6.4 * s, bottom - 0.5 * s, 12.8 * s, 2.1 * s, 1.05 * s, color);
    fill_circle(pm, cx, bottom + 2.5 * s, 1.5 * s, color);
}

/// Serializes every test that draws or measures text. The content scale and letter spacing are
/// process globals, and ab_glyph caches outlines per `(glyph id, scale, position)` for every
/// face at once, so two tests rasterizing at 1:1 in parallel can hand one face another face's
/// outline (`devanagari_falls_back_and_shapes` then measured 28.9 px and drew 25.9 px).
#[cfg(test)]
pub(crate) fn lock_render() -> std::sync::MutexGuard<'static, ()> {
    static RENDER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    RENDER_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primary() -> Option<FontVec> {
        Fonts::load().ok().map(|f| f.regular)
    }

    fn ink(pm: &Pixmap) -> usize {
        pm.data().chunks(4).filter(|p| p[3] > 0).count()
    }

    /// `apply_mask_rect` must be exactly `Pixmap::apply_mask` inside the island bbox (the only
    /// place content is drawn before the clip) and leave the rest of the buffer alone.
    #[test]
    fn rect_mask_matches_the_full_surface_mask() {
        let _g = lock_render();
        let (w, h) = (80u32, 60u32);
        let mut base = Pixmap::new(w, h).unwrap();
        for (i, px) in base.data_mut().chunks_exact_mut(4).enumerate() {
            let v = (i % 200) as u8;
            px.copy_from_slice(&[v, v / 2, v / 3, 255]);
        }
        let mut mask = Mask::new(w, h).unwrap();
        if let Some(p) = rrect_path(20.0, 10.0, 30.0, 25.0, 8.0) {
            mask.fill_path(&p, FillRule::Winding, true, Transform::identity());
        }

        let mut full = base.clone();
        full.apply_mask(&mask);
        let mut rect = base.clone();
        apply_mask_rect(&mut rect, &mask, 20.0, 10.0, 50.0, 35.0);

        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                // the helper rounds its box out by one pixel (ceil + 1)
                if (20..51).contains(&x) && (10..36).contains(&y) {
                    // the pipeline's fixed point rounding may differ by one step on AA edges
                    for k in 0..4 {
                        let (a, b) = (rect.data()[i + k] as i32, full.data()[i + k] as i32);
                        assert!((a - b).abs() <= 1, "{x},{y}[{k}]: {a} vs {b}");
                    }
                } else {
                    assert_eq!(
                        &rect.data()[i..i + 4],
                        &base.data()[i..i + 4],
                        "{x},{y} changed"
                    );
                }
            }
        }
    }

    /// Content that spills outside the island rect (an outgoing tall panel while the pill
    /// collapses) must be wiped, or the compositor keeps it on screen after the damage stops.
    #[test]
    fn clear_outside_rect_keeps_only_the_island_box() {
        let mut pm = Pixmap::new(64, 40).unwrap();
        pm.data_mut().fill(200);
        clear_outside_rect(&mut pm, 16.0, 8.0, 48.0, 24.0);
        let d = pm.data();
        for y in 0..40usize {
            for x in 0..64usize {
                let i = (y * 64 + x) * 4;
                let inside = (16..48).contains(&x) && (8..24).contains(&y);
                if inside {
                    assert_eq!(d[i], 200, "{x},{y} inside the box was cleared");
                } else {
                    assert_eq!(d[i], 0, "{x},{y} outside the box kept its pixels");
                }
            }
        }
    }

    #[test]
    fn latin_stays_on_the_fast_path() {
        let _g = lock_render();
        let Some(f) = primary() else { return };
        assert!(!needs_shaping(&f, "Hello, world 123"));
        assert!(!needs_shaping(&f, "café — déjà vu"));
    }

    #[test]
    fn devanagari_falls_back_and_shapes() {
        let _g = lock_render();
        let Some(f) = primary() else { return };
        if fb_cache().lock().unwrap().find('न').is_none() {
            return; // no Devanagari font installed on this machine
        }
        assert!(needs_shaping(&f, "नमस्ते"));
        let w = text_width(&f, 16.0, "नमस्ते");
        assert!(w > 12.0, "width {w}");
        // the ksha conjunct must come out as one glyph (no dotted circle / no tofu)
        let runs = shaped_runs(&f, "क्ष", 16.0);
        let n: usize = runs.iter().map(|r| r.glyphs.len()).sum();
        assert_eq!(n, 1, "conjunct not shaped: {n} glyphs");
        let mut pm = Pixmap::new(200, 40).unwrap();
        let drawn = draw_text(&mut pm, &f, 16.0, 8.0, 20.0, [255, 255, 255], 1.0, "नमस्ते");
        assert!(
            (drawn - w).abs() < 1.0,
            "measure/draw disagree: {w} vs {drawn}"
        );
        assert!(ink(&pm) > 40, "almost no ink drawn");
    }

    #[test]
    fn other_scripts_render() {
        let _g = lock_render();
        let Some(f) = primary() else { return };
        for (text, probe) in [
            ("こんにちは世界", 'こ'),
            ("تم کیسے ہو", 'ت'),
            ("שלום עולם", 'ש'),
        ] {
            if fb_cache().lock().unwrap().find(probe).is_none() {
                continue; // font not installed
            }
            assert!(needs_shaping(&f, text), "{text} should be shaped");
            let w = text_width(&f, 16.0, text);
            assert!(w > 20.0, "{text}: width {w}");
            let mut pm = Pixmap::new(300, 40).unwrap();
            draw_text(&mut pm, &f, 16.0, 4.0, 20.0, [255, 255, 255], 1.0, text);
            assert!(ink(&pm) > 40, "{text}: almost no ink");
        }
    }
    #[test]
    fn unsupported_emoji_does_not_load_fallback_fonts() {
        let mut c = FbCache::default();
        assert!(c.find('\u{1F973}').is_none());
        assert!(
            c.faces.is_empty(),
            "emoji must not pull in Noto fallback faces (19 MB CJK collection)"
        );
        // A real fallback script loads only its own face.
        if let Some(i) = c.find('न') {
            assert_eq!(c.faces.len(), 1);
            assert!(c.faces[i].covers('न'));
        }
    }

}
