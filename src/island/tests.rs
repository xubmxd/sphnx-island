use super::*;

/// Shared non-island models for tests that need a real `Ctx` (fonts, theme, a playing track).
struct Fx {
    fonts: crate::gfx::Fonts,
    theme: Theme,
    cfg: crate::config::Config,
    launcher: crate::apps::Launcher,
    wall: crate::wallpaper::Wallpaper,
    gif: crate::gifpicker::GifPicker,
    timer: crate::timer::TimerModel,
    dash: crate::dash::Dash,
    cal: crate::cal::CalModel,
    lyrics: crate::lyrics::Lyrics,
    tray: crate::tray::TrayModel,
    vis: crate::vis::Vis,
    music: PlayerState,
    now: crate::timeinfo::Now,
}

impl Fx {
    fn new(appearance: crate::appearance::Appearance) -> Self {
        let mut cfg = crate::config::get();
        cfg.appearance = appearance;
        Fx {
            fonts: crate::gfx::Fonts::load().expect("fonts"),
            theme: Theme::new(),
            cfg,
            launcher: crate::apps::Launcher::new(),
            wall: crate::wallpaper::Wallpaper::new(),
            gif: crate::gifpicker::GifPicker::new(),
            timer: crate::timer::TimerModel::new(),
            dash: crate::dash::Dash::new(),
            cal: crate::cal::CalModel::new(),
            lyrics: crate::lyrics::Lyrics::new(),
            tray: crate::tray::TrayModel::new(),
            vis: crate::vis::Vis::new(),
            music: PlayerState {
                bus: "org.mpris.MediaPlayer2.test".into(),
                playing: true,
                title: "Midnight City".into(),
                artist: "M83".into(),
                art_url: String::new(),
                track_id: "/org/mpris/MediaPlayer2/test/Track1".into(),
                length_us: 240_000_000,
                position_us: 60_000_000,
                can_seek: true,
                can_prev: true,
                can_next: true,
                can_control: true,
            },
            now: crate::timeinfo::now(),
        }
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx {
            fonts: &self.fonts,
            theme: &self.theme,
            cfg: &self.cfg,
            ws_ids: &[1, 2, 3],
            ws_active: 1,
            ws_name: "2",
            now: self.now,
            batt: None,
            notifs: &[],
            latest: None,
            music: Some(&self.music),
            liked: false,
            art: None,
            pos_s: 60.0,
            seek_preview: None,
            vis_phase: 3.7,
            vis: &self.vis,
            osd_kind: OsdKind::Volume,
            osd_value: 0.5,
            muted: false,
            power_idx: 0,
            power_armed: None,
            launcher: &self.launcher,
            wall: &self.wall,
            gif: &self.gif,
            timer: &self.timer,
            timer_rem: 0,
            dash: &self.dash,
            bright: 0.5,
            vol: 0.5,
            cal: &self.cal,
            lyrics: &self.lyrics,
            tray: &self.tray,
            tray_hover: None,
            hover: None,
        }
    }
}

#[test]
fn state_change_invalidates_the_cached_destination() {
    // Regression: the size cache is kept for the whole morph, so a state change has to drop
    // it. Otherwise the island keeps the previous state's rect until the cross-fade ends and
    // the content visibly resizes inside a stale pill.
    let mut isl = Island::new();
    isl.target_cache = Some((140.0, 40.0, 20.0));
    let n = timeinfo::now();
    isl.set_state(St::Dashboard, &n);
    assert!(
        isl.target_cache.is_none(),
        "a new state must re-measure its destination"
    );
}

#[test]
fn a_stale_destination_keeps_the_loop_alive_until_it_is_re_measured() {
    // A model that fills in while the island morphs (wallpaper categories arriving during the
    // opening animation) gets its size cached mid-morph. The next frame after the tween ends
    // must still be drawn so `targets_cached()` can re-measure instead of freezing the pill.
    let mut isl = Island::new();
    assert!(!isl.animating());
    isl.remeasure = true;
    assert!(
        isl.animating(),
        "the settle frame must re-measure the destination"
    );
    // a model change mid-morph drops the cached destination and re-measures immediately
    isl.target_cache = Some((420.0, 280.0, 28.0));
    isl.invalidate_target();
    assert!(isl.target_cache.is_none());
}

#[test]
fn cycle_skips_disabled_islands() {
    let n = timeinfo::now();
    let mut isl = Island::new();
    isl.has_track = true;
    isl.has_timer = true;
    isl.set_enabled(false, true, true, false);
    isl.sel = Sel::Clock;
    let mut seen = Vec::new();
    for _ in 0..8 {
        isl.cycle(1, &n);
        seen.push(isl.sel);
    }
    assert!(!seen.contains(&Sel::Omni));
    assert!(!seen.contains(&Sel::Timer));
    assert!(seen.contains(&Sel::Music));

    // a disabled selected island is skipped, not stuck
    isl.sel = Sel::Omni;
    isl.cycle(1, &n);
    assert_eq!(isl.sel, Sel::Music);
    assert_eq!(isl.resting(), St::MusicCompact);
}

#[test]
fn visualizer_island_is_optional_and_needs_a_track() {
    let n = timeinfo::now();
    let mut isl = Island::new();
    isl.has_track = true;
    let mut seen = Vec::new();
    for _ in 0..8 {
        isl.cycle(1, &n);
        seen.push(isl.sel);
    }
    assert!(seen.contains(&Sel::Visualizer));
    isl.sel = Sel::Visualizer;
    assert_eq!(isl.resting(), St::Visualizer);

    // the settings toggle removes it from the rotation and it never rests on the pill
    isl.set_enabled(true, true, false, true);
    isl.cycle(1, &n);
    assert_ne!(isl.sel, Sel::Visualizer);
    isl.sel = Sel::Visualizer;
    assert_eq!(isl.resting(), St::Idle);

    // re-enabled but without a track it still cannot be shown
    isl.set_enabled(true, true, true, true);
    isl.has_track = false;
    isl.sel = Sel::Visualizer;
    assert_eq!(isl.resting(), St::Idle);
}

/// The pill is laid out in the animating island rect, so during the 400 ms morph it is only a
/// few px wide. Every size on the way up must draw without panicking (the text is elided
/// against whatever space the right-anchored spectrum leaves).
#[test]
fn visualizer_pill_draws_while_the_island_morphs() {
    // renders: text measurement uses process-wide globals shared with the gfx tests
    let _g = crate::gfx::lock_render();
    let fonts = crate::gfx::Fonts::load().expect("fonts");
    let theme = Theme::new();
    let cfg = crate::config::get();
    let launcher = crate::apps::Launcher::new();
    let wall = crate::wallpaper::Wallpaper::new();
    let gif = crate::gifpicker::GifPicker::new();
    let timer = crate::timer::TimerModel::new();
    let dash = crate::dash::Dash::new();
    let cal = crate::cal::CalModel::new();
    let lyrics = crate::lyrics::Lyrics::new();
    let tray = crate::tray::TrayModel::new();
    let now = crate::timeinfo::now();
    let ws_ids: Vec<i32> = Vec::new();
    let vis = crate::vis::Vis::new();
    let music = PlayerState {
        bus: "org.mpris.MediaPlayer2.test".into(),
        playing: true,
        title: "Midnight City".into(),
        artist: "M83".into(),
        art_url: String::new(),
        track_id: "/org/mpris/MediaPlayer2/test/Track1".into(),
        length_us: 240_000_000,
        position_us: 60_000_000,
        can_seek: true,
        can_prev: true,
        can_next: true,
        can_control: true,
    };
    let cx = Ctx {
        fonts: &fonts,
        theme: &theme,
        cfg: &cfg,
        ws_ids: &ws_ids,
        ws_active: 0,
        ws_name: "1",
        now,
        batt: None,
        notifs: &[],
        latest: None,
        music: Some(&music),
        liked: false,
        art: None,
        pos_s: 60.0,
        seek_preview: None,
        vis_phase: 3.7,
        vis: &vis,
        osd_kind: OsdKind::Volume,
        osd_value: 0.5,
        muted: false,
        power_idx: 0,
        power_armed: None,
        launcher: &launcher,
        wall: &wall,
        gif: &gif,
        timer: &timer,
        timer_rem: 0,
        dash: &dash,
        bright: 0.5,
        vol: 0.5,
        cal: &cal,
        lyrics: &lyrics,
        tray: &tray,
        tray_hover: None,
        hover: None,
    };
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    let mut isl = Island::new();
    isl.has_track = true;
    isl.sel = Sel::Visualizer;
    isl.state = St::Visualizer;
    isl.prev_state = St::Visualizer;
    isl.trans = MORPH;
    isl.vis_mix.jump(1.0);
    for w in [20.0, 60.0, 95.0, 140.0, 200.0, 260.0, 320.0, 353.0] {
        for h in [4.0, 20.0, 40.0, 44.0] {
            isl.w.jump(w);
            isl.h.jump(h);
            isl.r.jump((h / 2.0).min(22.0));
            let hits = isl.render(&mut pm, &cx);
            assert!(hits.iter().any(|x| x.act == Act::MediaToggle));
        }
    }
}

/// The pill is drawn in the animating rect and the renderer clips only to that rect, so a bar
/// taller or wider than the pill at that frame would be committed. This mirrors the geometry
/// of `draw_visualizer_pill` across the whole 400 ms morph (44 px settles the layout): every
/// bar must sit inside the 8 px band, and a pill too small for one must draw none.
#[test]
fn visualizer_bars_stay_inside_the_pill() {
    let bar_span = (crate::vis::BARS - 1) as f32 * (VIS_BAR_W + VIS_BAR_GAP) + VIS_BAR_W;
    let mut drew = 0;
    let mut heights = Vec::new();
    // 4 px is the smallest the island gets; 44 px is its settled pill height
    for ih in [
        4.0, 6.0, 10.0, 13.0, 16.0, 19.0, 20.0, 24.0, 30.0, 36.0, 40.0, 44.0,
    ] {
        for iw in [
            VIS_PILL_W,
            VIS_PILL_W + 10.0,
            VIS_PILL_W + 60.0,
            VIS_PILL_W + 180.0,
        ] {
            let band = ih - 16.0;
            // same gate as the draw code
            if band < 4.0 || VIS_PAD + bar_span > iw {
                continue;
            }
            drew += 1;
            let cy = ih / 2.0;
            for v in [0u8, 1, crate::vis::MAX] {
                let f = v as f32 / crate::vis::MAX as f32;
                let bhh = 3.0 + (band - 3.0) * f;
                assert!(bhh <= band, "h={ih}: bar {bhh} taller than the band {band}");
                assert!(
                    cy - bhh / 2.0 >= 8.0 - 1e-6 && cy + bhh / 2.0 <= ih - 8.0 + 1e-6,
                    "h={ih} v={v}: bar leaves the 8 px margin"
                );
                heights.push(bhh);
            }
            // the last bar's right edge stays inside the pill
            let right =
                VIS_PAD + (crate::vis::BARS - 1) as f32 * (VIS_BAR_W + VIS_BAR_GAP) + VIS_BAR_W;
            assert!(right <= iw, "w={iw}: bars run {right} px wide");
        }
    }
    assert!(drew > 0 && !heights.is_empty());
}

/// The timeline maps a press/drag x to a fraction of the track. The press captures the bar's
/// `(x, w)` and the release reuses it, so the bar's geometry must not move while scrubbing:
/// a label that changed width mid-drag would shift every later update of the same drag.
#[test]
#[test]
fn expanded_player_has_a_like_button_in_both_presets() {
    let _g = crate::gfx::lock_render();
    for preset in [
        crate::appearance::Appearance::Classic,
        crate::appearance::Appearance::Notch,
    ] {
        let fx = Fx::new(preset);
        for st in [St::MusicExpanded, St::OmniExpanded] {
            let mut isl = Island::new();
            isl.has_track = true;
            isl.state = st;
            isl.prev_state = st;
            isl.trans = MORPH;
            isl.retarget(&fx.ctx());
            let (w, h, r) = isl.target_cache.unwrap();
            isl.w.jump(w);
            isl.h.jump(h);
            isl.r.jump(r);
            let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
            let hits = isl.render(&mut pm, &fx.ctx());
            let hit = hits
                .iter()
                .find(|h| h.act == Act::Like)
                .copied()
                .expect("like hit");
            assert!(hit.w > 20.0 && hit.h > 20.0);

            // liked vs unliked must paint the heart differently
            let ctx_liked = Ctx {
                liked: true,
                ..fx.ctx()
            };
            let mut pm_liked = Pixmap::new(SURF_W, SURF_H).unwrap();
            isl.render(&mut pm_liked, &ctx_liked);
            assert!(
                pm.data() != pm_liked.data(),
                "{preset:?}/{st:?}: heart did not change"
            );
        }
    }
}

fn timeline_scrub_keeps_the_bar_geometry() {
    // rasterizes Latin text at 1:1, like every other renderer: serialize with the gfx tests
    let _g = crate::gfx::lock_render();

    struct Fixture {
        fonts: crate::gfx::Fonts,
        theme: Theme,
        cfg: crate::config::Config,
        launcher: crate::apps::Launcher,
        wall: crate::wallpaper::Wallpaper,
        gif: crate::gifpicker::GifPicker,
        timer: crate::timer::TimerModel,
        dash: crate::dash::Dash,
        cal: crate::cal::CalModel,
        lyrics: crate::lyrics::Lyrics,
        tray: crate::tray::TrayModel,
        vis: crate::vis::Vis,
        music: PlayerState,
        ws_ids: Vec<i32>,
        now: Now,
    }
    impl Fixture {
        fn new() -> Self {
            Fixture {
                fonts: crate::gfx::Fonts::load().expect("fonts"),
                theme: Theme::new(),
                cfg: crate::config::get(),
                launcher: crate::apps::Launcher::new(),
                wall: crate::wallpaper::Wallpaper::new(),
                gif: crate::gifpicker::GifPicker::new(),
                timer: crate::timer::TimerModel::new(),
                dash: crate::dash::Dash::new(),
                cal: crate::cal::CalModel::new(),
                lyrics: crate::lyrics::Lyrics::new(),
                tray: crate::tray::TrayModel::new(),
                vis: crate::vis::Vis::new(),
                music: PlayerState {
                    bus: "org.mpris.MediaPlayer2.test".into(),
                    playing: true,
                    title: "Midnight City".into(),
                    artist: "M83".into(),
                    art_url: String::new(),
                    track_id: "/org/mpris/MediaPlayer2/test/Track1".into(),
                    length_us: 240_000_000,
                    position_us: 60_000_000,
                    can_seek: true,
                    can_prev: true,
                    can_next: true,
                    can_control: true,
                },
                ws_ids: Vec::new(),
                now: crate::timeinfo::now(),
            }
        }

        fn ctx(&self, pos_s: f64, seek_preview: Option<f32>) -> Ctx<'_> {
            Ctx {
                fonts: &self.fonts,
                theme: &self.theme,
                cfg: &self.cfg,
                ws_ids: &self.ws_ids,
                ws_active: 0,
                ws_name: "1",
                now: self.now,
                batt: None,
                notifs: &[],
                latest: None,
                music: Some(&self.music),
                liked: false,
                art: None,
                pos_s,
                seek_preview,
                vis_phase: 3.7,
                vis: &self.vis,
                osd_kind: OsdKind::Volume,
                osd_value: 0.5,
                muted: false,
                power_idx: 0,
                power_armed: None,
                launcher: &self.launcher,
                wall: &self.wall,
                gif: &self.gif,
                timer: &self.timer,
                timer_rem: 0,
                dash: &self.dash,
                bright: 0.5,
                vol: 0.5,
                cal: &self.cal,
                lyrics: &self.lyrics,
                tray: &self.tray,
                tray_hover: None,
                hover: None,
            }
        }
    }

    let fx = Fixture::new();
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    let mut isl = Island::new();
    isl.has_track = true;
    isl.state = St::MusicExpanded;
    isl.prev_state = St::MusicExpanded;
    isl.trans = MORPH;
    isl.w.jump(410.0);
    isl.h.jump(165.0);
    isl.r.jump(32.0);

    let (ix, iy, iw, ih) = isl.rect();
    let settled = isl.render(&mut pm, &fx.ctx(60.0, None));
    let bar = settled
        .iter()
        .find(|h| h.act == Act::SeekBar)
        .copied()
        .expect("seekable track must expose the timeline hit");
    assert!(bar.w > 20.0 && bar.h >= 20.0, "{bar:?}");
    // the hit sits inside the island so the press can reach it at all
    assert!(
        bar.x >= ix && bar.x + bar.w <= ix + iw,
        "hit {bar:?} outside the island"
    );
    assert!(
        bar.y >= iy && bar.y + bar.h <= iy + ih,
        "hit {bar:?} outside the island"
    );

    // scrubbing draws the fill at the finger and the handle on it, never past the bar's ends
    for frac in [0.0f32, 0.005, 0.25, 0.5, 0.75, 0.995, 1.0] {
        let hits = isl.render(&mut pm, &fx.ctx(60.0, Some(frac)));
        let again = hits
            .iter()
            .find(|h| h.act == Act::SeekBar)
            .copied()
            .unwrap();
        assert_eq!(
            (again.x, again.w),
            (bar.x, bar.w),
            "bar moved while scrubbing to {frac}"
        );
        // the 12 px handle straddles the fill end; both stay inside the island's content box
        let hx = bar.x + bar.w * frac;
        assert!(
            hx - 6.0 >= ix && hx + 6.0 <= ix + iw,
            "handle leaves the island at {frac}"
        );
    }

    // a track that cannot be seeked exposes no hit at all
    let mut fx = Fixture::new();
    fx.music.can_seek = false;
    let hits = isl.render(&mut pm, &fx.ctx(60.0, None));
    assert!(!hits.iter().any(|h| h.act == Act::SeekBar));
}

#[test]
fn fading_album_art_has_no_opaque_outline() {
    // tiny-skia paints the anti-aliased edge of a shader fill as if the pattern were
    // opaque, so fading the art with `Pattern` opacity left a bright 1 px outline of the
    // thumbnail during a collapse. The fade must live in the pixmap's alpha.
    let mut art = Pixmap::new(8, 8).unwrap();
    for px in art.data_mut().chunks_exact_mut(4) {
        px.copy_from_slice(&[255, 0, 255, 255]);
    }
    let mut pm = Pixmap::new(120, 120).unwrap();
    draw_art(
        &mut pm,
        Some(&art),
        20.0,
        20.0,
        60.0,
        10.0,
        0.05,
        [255, 255, 255],
    );
    let max = pm.data().chunks_exact(4).map(|p| p[0]).max().unwrap_or(0);
    assert!(max <= 16, "faded art still has an opaque edge: {max}");
}

#[test]
fn the_resting_notch_stays_inside_classics_pill_height() {
    let _g = crate::gfx::lock_render();
    let fx = Fx::new(crate::appearance::Appearance::Notch);
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    let mut isl = Island::new();
    isl.state = St::Idle;
    isl.prev_state = St::Idle;
    isl.retarget(&fx.ctx());
    let (w, h, r) = isl.target_cache.unwrap_or((140.0, 40.0, 20.0));
    isl.w.jump(w);
    isl.h.jump(h);
    isl.r.jump(r);
    isl.trans = MORPH;
    isl.render(&mut pm, &fx.ctx());
    let zone = (crate::appearance::NOTCH_ZONE * gscale()).ceil() as u32;
    let data = pm.data();
    for y in zone..SURF_H {
        for x in 0..SURF_W {
            let i = ((y * SURF_W + x) * 4 + 3) as usize;
            assert_eq!(
                data[i], 0,
                "resting notch paints at ({x}, {y}) below the {zone} px zone"
            );
        }
    }
    let mid = (((zone / 4) * SURF_W + SURF_W / 2) * 4 + 3) as usize;
    assert_eq!(data[mid], 255, "the resting notch must paint its panel");
}

#[test]
fn the_curved_notch_shoulders_survive_the_clip_and_damage_boxes() {
    // The Curved Notch flares outside the panel rect at the top edge. The mask and the
    // clear-outside pass run over the island bbox, so that box has to be grown by the flare;
    // otherwise the shoulders are wiped the moment they are drawn.
    let _g = crate::gfx::lock_render();
    use crate::appearance::{flare, shoulder, Appearance};
    let fx = Fx::new(Appearance::CurvedNotch);
    let mut isl = Island::new();
    isl.state = St::Idle;
    isl.prev_state = St::Idle;
    isl.retarget(&fx.ctx());
    let (w, h, r) = isl.target_cache.unwrap();
    isl.w.jump(w);
    isl.h.jump(h);
    isl.r.jump(r);
    isl.trans = MORPH;
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    isl.render(&mut pm, &fx.ctx());

    let (ax, _ay, aw, ah) = isl.rect();
    let f = flare(Appearance::CurvedNotch, aw, ah);
    let (sfx, sfy) = shoulder(aw, ah);
    assert!(f > 0.0, "the curved notch must flare");
    let y = (sfy * 0.5) as u32;
    // halfway down the shoulder the panel still reaches outside the rect
    let inside = (ax - f * 0.05) as u32;
    let outside = (ax - f * 0.9) as u32;
    assert!(
        pm.pixel(inside, y).unwrap().alpha() > 200,
        "flare was wiped"
    );
    assert_eq!(pm.pixel(outside, y).unwrap().alpha(), 0);
    // and the body is untouched
    assert_eq!(pm.pixel(ax as u32 + 2, y).unwrap().alpha(), 255);
    // sanity: the shoulder half-axis is what the path used
    assert!(sfx > 0.0 && sfy > 0.0);
}

#[test]
fn the_timer_stays_inside_the_right_edge_of_tall_notch_panels() {
    use crate::appearance::{timer_pos, BUBBLE, EDGE_INSET};
    for (w, h) in [(356.0, 348.0), (426.0, 213.0), (396.0, 384.0)] {
        let (ax, ay) = (300.0, 0.0);
        let (tx, ty) = timer_pos(ax, ay, w, h);
        assert!(tx >= ax && tx + BUBBLE <= ax + w - EDGE_INSET + 1e-4);
        assert!(ty >= ay && ty + BUBBLE <= ay + h + 1e-4);
        assert!((ty + BUBBLE / 2.0 - h / 2.0).abs() < 1e-4);
    }
}

fn the_lyric_line_starts_after_the_artwork() {
    let _g = crate::gfx::lock_render();
    for preset in [
        crate::appearance::Appearance::Classic,
        crate::appearance::Appearance::Notch,
    ] {
        let fx = Fx::new(preset);
        let mut isl = Island::new();
        let text = "and we'll keep on fighting till the end";
        let mut lyr = crate::lyrics::Lyrics::new();
        lyr.has = true;
        lyr.line = text.into();
        let ctx = Ctx {
            lyrics: &lyr,
            ..fx.ctx()
        };
        isl.sel = Sel::Lyrics;
        isl.has_track = true;
        isl.has_lyrics = true;
        isl.set_state(St::Lyrics, &ctx.now);
        for _ in 0..3 {
            isl.retarget(&ctx);
            isl.step(1.0 / 60.0);
        }
        let (w, h, r) = isl.target_cache.unwrap();
        isl.w.jump(w);
        isl.h.jump(h);
        isl.r.jump(r);
        isl.trans = MORPH;
        isl.lyr_cur = text.into();
        isl.lyr_y.jump(1.0);
        isl.lyr_a.jump(1.0);
        // the text starts `art + gap` right of the pill's left edge, whatever the row width
        let sx = 14.0 + 24.0 + 16.0;
        let final_iw = crate::appearance::content_width(preset, w);
        let room = final_iw - sx - (16.0 + 32.0 + 14.0);
        let drawn = ui::elide_to(&fx.fonts, &ui::LYRIC, text, room);
        // a centred line would start under the art: `sx + width` must still fit the room
        assert!(
            ui::width(&fx.fonts, &ui::LYRIC, &drawn) <= room + 0.5,
            "{preset:?}: {drawn:?}"
        );
        assert!(
            sx + ui::width(&fx.fonts, &ui::LYRIC, &drawn)
                <= final_iw - (16.0 + 32.0 + 14.0) + 0.5
        );
    }
}

/// The visualizer pill: the Notch pads an expanded panel, and the pill is exactly as tall as
/// its own layout, so a padded content box squeezed the bars to a zero-height band and the
/// pill came out empty. The bars are drawn across the pill itself, whatever the preset.
#[test]
fn the_visualizer_bars_are_drawn_in_both_presets() {
    let _g = crate::gfx::lock_render();
    for preset in [
        crate::appearance::Appearance::Classic,
        crate::appearance::Appearance::Notch,
    ] {
        let fx = Fx::new(preset);
        let mut vis = crate::vis::Vis::new();
        vis.bars = [crate::vis::MAX; crate::vis::BARS];
        let ctx = Ctx {
            vis: &vis,
            ..fx.ctx()
        };
        let mut isl = Island::new();
        isl.sel = Sel::Visualizer;
        isl.has_track = true;
        isl.set_state(St::Visualizer, &ctx.now);
        for _ in 0..3 {
            isl.retarget(&ctx);
            isl.step(1.0 / 60.0);
        }
        let (w, h, r) = isl.target_cache.unwrap();
        isl.w.jump(w);
        isl.h.jump(h);
        isl.r.jump(r);
        isl.trans = MORPH;
        isl.vis_mix.jump(1.0);
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        isl.render(&mut pm, &ctx);
        // the pill is centred; count rows inside it that carry bar colour (lighter than the
        // near-black panel)
        let (px, py, pw, _ph) = crate::appearance::to_screen_rect(
            preset,
            ((SURF_W as f32 - w) / 2.0, 0.0, w, h),
            SURF_W as f32,
        );
        let gs = gscale();
        let mut rows = std::collections::BTreeSet::new();
        for y in 0..((py + 40.0) * gs) as i32 {
            for x in ((px + 20.0) * gs) as i32..((px + pw - 40.0) * gs) as i32 {
                let p = pm.pixel(x as u32, y as u32).unwrap();
                if p.alpha() > 0 && p.red() as u32 + p.green() as u32 + p.blue() as u32 > 60 {
                    rows.insert(y);
                }
            }
        }
        assert!(
            rows.len() > 6,
            "{preset:?}: the pill drew {} bright rows",
            rows.len()
        );
    }
}

/// The calendar row is laid out left-aligned inside the island, so the island itself must
/// stay centered: with one or two side cards the whole row (not the calendar card) is what
/// sits on the screen center.
#[test]
fn calendar_cards_are_centered_as_a_group_in_every_arrangement() {
    let _g = crate::gfx::lock_render();
    for preset in [
        crate::appearance::Appearance::Classic,
        crate::appearance::Appearance::Notch,
        crate::appearance::Appearance::CurvedNotch,
    ] {
        for (has_left, note_open) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut fx = Fx::new(preset);
            fx.cal.has_left = has_left;
            fx.cal.left_today = has_left;
            if has_left {
                fx.cal.left_keys = vec!["2026-12-18".into()];
            }
            if note_open {
                fx.cal.sel_day = Some(18);
            }
            let mut isl = Island::new();
            {
                let ctx = fx.ctx();
                isl.set_state(St::OmniCalendar, &ctx.now);
                for _ in 0..45 {
                    isl.retarget(&ctx);
                    isl.step(1.0 / 60.0);
                }
                let (ax, ay, aw, ah) = isl.rect();
                assert!(
                    (ax + aw / 2.0 - SURF_W as f32 / 2.0).abs() < 0.51,
                    "{preset:?} left={has_left} note={note_open}: island center {}",
                    ax + aw / 2.0
                );
                let (ix, _, iw, _) =
                    crate::appearance::content_rect(preset, ax, ay, aw, ah, true);
                let cal_x = isl.cal_x.value();
                let cal_left = ix + 12.0 + cal_x;
                let cal_right = cal_left + cal_ui::CAL_W;
                let leftmost = if has_left { ix + 12.0 } else { cal_left };
                let rightmost = if note_open {
                    assert!(isl.note_mounted, "note card mounted after opening");
                    cal_right + cal_ui::GAP + cal_ui::CARD_W
                } else {
                    cal_right
                };
                let center = (leftmost + rightmost) / 2.0;
                assert!(
                    (center - SURF_W as f32 / 2.0).abs() < 0.51,
                    "{preset:?} left={has_left} note={note_open}: row center {center}"
                );
                assert!(
                    ((leftmost - ix) - 12.0).abs() < 0.01
                        && ((ix + iw - rightmost) - 12.0).abs() < 0.01,
                    "{preset:?} left={has_left} note={note_open}: margins {:.2}/{:.2} for width {iw}",
                    leftmost - ix,
                    ix + iw - rightmost
                );
            }
        }
    }
}

/// Closing the note must collapse the island width right away. Waiting for the 180 ms close
/// reveal before dropping the width left a note-card-sized empty strip on the panel.
#[test]
fn closing_the_note_collapses_the_width_immediately() {
    let _g = crate::gfx::lock_render();
    for preset in [
        crate::appearance::Appearance::Classic,
        crate::appearance::Appearance::Notch,
    ] {
        let pad = if preset == crate::appearance::Appearance::Classic {
            0.0
        } else {
            2.0 * crate::appearance::PAD_X
        };
        let open_w = 660.0 + pad;
        let closed_w = 348.0 + pad;
        let mut fx = Fx::new(preset);
        fx.cal.sel_day = Some(18);
        let mut isl = Island::new();
        // Opening: the first retarget already targets the note-open width.
        {
            let ctx = fx.ctx();
            isl.set_state(St::OmniCalendar, &ctx.now);
            isl.retarget(&ctx);
            assert!(
                (isl.w.to - open_w).abs() < 0.01,
                "{preset:?}: opening target {} instead of {open_w}",
                isl.w.to
            );
            for _ in 0..45 {
                isl.retarget(&ctx);
                isl.step(1.0 / 60.0);
            }
        }
        let wide = isl.w.value();
        assert!(isl.w.done() && (wide - open_w).abs() < 0.01);

        // Close: the very next retarget drops the destination to the calendar-only width.
        fx.cal.sel_day = None;
        {
            let ctx = fx.ctx();
            isl.retarget(&ctx);
            isl.step(1.0 / 60.0);
            assert!(
                (isl.w.to - closed_w).abs() < 0.01,
                "{preset:?}: width target {} did not drop to {closed_w}",
                isl.w.to
            );
            assert!(
                isl.w.value() < wide - 40.0,
                "{preset:?}: width only moved from {wide} to {} in the first frame",
                isl.w.value()
            );
            // By the end of the 180 ms note fade the width is essentially settled (OutQuint),
            // not only just starting to shrink.
            for _ in 0..10 {
                isl.retarget(&ctx);
                isl.step(1.0 / 60.0);
            }
            assert!(
                isl.w.value() < closed_w + 30.0,
                "{preset:?}: width still {} after 180 ms",
                isl.w.value()
            );
        }

        // Closing mid-open must retarget immediately too, instead of keeping the cached
        // open width until the opening morph settles.
        fx.cal.sel_day = Some(18);
        {
            let ctx = fx.ctx();
            for _ in 0..3 {
                isl.retarget(&ctx);
                isl.step(1.0 / 60.0);
            }
        }
        fx.cal.sel_day = None;
        {
            let ctx = fx.ctx();
            isl.retarget(&ctx);
            assert!(
                (isl.w.to - closed_w).abs() < 0.01,
                "{preset:?}: mid-morph close kept target {}",
                isl.w.to
            );
        }
    }
}

/// The Curved Notch shoulders flare 26 px outside the panel rect. The widest calendar state
/// (all three cards, 982 px) plus that flare has to stay inside the layer buffer; at 1000 px
/// the shoulders hit the surface edge and came out as a straight vertical cut.
#[test]
fn curved_notch_shoulders_fit_the_layer_in_the_three_card_calendar() {
    let _g = crate::gfx::lock_render();
    let preset = crate::appearance::Appearance::CurvedNotch;
    let mut fx = Fx::new(preset);
    fx.cal.has_left = true;
    fx.cal.left_keys = vec!["2026-12-20".into()];
    fx.cal.sel_day = Some(20);
    let mut isl = Island::new();
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    let ctx = fx.ctx();
    isl.set_state(St::OmniCalendar, &ctx.now);
    for _ in 0..45 {
        isl.retarget(&ctx);
        isl.step(1.0 / 60.0);
        let _ = isl.render(&mut pm, &ctx);
    }
    let (ax, ay, aw, ah) = isl.rect();
    let flare = crate::appearance::flare(preset, aw, ah);
    assert!(
        ax - flare > 4.0,
        "left shoulder reaches the buffer edge: ax={ax} flare={flare}"
    );
    assert!(
        ax + aw + flare < SURF_W as f32 - 4.0,
        "right shoulder reaches the buffer edge: right={} flare={flare}",
        ax + aw
    );
    // The shoulders are painted all the way out to their tips, with transparent buffer
    // beyond them (at 1000 the top row was opaque across the whole surface).
    let gs = gscale();
    let alpha = |x: f32, y: f32| pm.pixel((x * gs) as u32, (y * gs) as u32).unwrap().alpha();
    assert_eq!(alpha(ax - flare - 2.0, 0.0), 0, "left shoulder tip clipped");
    assert_eq!(alpha(0.0, 0.0), 0, "top row fills the whole surface");
    assert!(
        alpha(ax - flare * 0.5, 0.0) > 128,
        "left shoulder tip not painted"
    );
    assert!(
        alpha(ax + aw + flare * 0.5, 0.0) > 128,
        "right shoulder tip not painted"
    );
    assert_eq!(
        alpha(SURF_W as f32 - 1.0, 0.0),
        0,
        "top row fills the whole surface"
    );
    // Below the shoulder the side is the panel edge, so just outside it is transparent.
    let below = (crate::appearance::CURVED_NOTCH_FLARE_Y + 20.0).min(ah - 1.0);
    assert!(
        alpha(ax - 2.0, below) < 50,
        "left side still flared below the shoulder"
    );
    assert!(alpha(ax + 2.0, below) > 128, "left panel side not painted");
    assert!(
        alpha(ax + aw + 2.0, below) < 50,
        "right side still flared below the shoulder"
    );
    assert!(
        alpha(ax + aw - 2.0, below) > 128,
        "right panel side not painted"
    );
    // Surface constants hold the widest non-calendar row plus the flare as well.
    let lyric_max = 1000.0_f32;
    assert!(lyric_max + 2.0 * crate::appearance::CURVED_NOTCH_FLARE_X < SURF_W as f32);
}

#[test]
fn settings_navigation_transitions_the_content_pane_not_the_window() {
    let _g = crate::gfx::lock_render();
    let mut fx = Fx::new(crate::appearance::Appearance::Classic);
    let mut isl = Island::new();
    isl.set_state(St::Settings, &fx.now);
    fx.dash.set_cat = 0;
    {
        let cx = fx.ctx();
        for _ in 0..35 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
        }
    }
    assert!(isl.settings_view.is_some());
    // switching category snapshots the outgoing page and starts the 230 ms OutCubic fade
    fx.dash.set_cat = 7;
    isl.snap_dash_scroll();
    isl.pulse();
    {
        let cx = fx.ctx();
        isl.retarget(&cx);
    }
    assert!(isl.settings_prev.is_some());
    assert_eq!(isl.settings_dir, 1.0);
    assert!(
        isl.animating(),
        "the pane transition must keep drawing frames"
    );
    {
        let cx = fx.ctx();
        for _ in 0..25 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
        }
        isl.retarget(&cx);
    }
    assert!(
        isl.settings_prev.is_none(),
        "the outgoing pane is dropped when done"
    );
    // drill-in / back directions
    fx.dash.set_cat = 8;
    fx.dash.set_page = Some(crate::dash::SetPage::AudioOut);
    isl.pulse();
    {
        let cx = fx.ctx();
        isl.retarget(&cx);
    }
    assert_eq!(isl.settings_dir, 1.0);
    fx.dash.set_page = None;
    isl.pulse();
    {
        let cx = fx.ctx();
        isl.retarget(&cx);
    }
    assert_eq!(isl.settings_dir, -1.0);
}

#[test]
fn keybinds_page_renders_bind_hits() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Classic);
    fx.dash.set_cat = crate::config::CATEGORIES
        .iter()
        .position(|c| c.name == "Desktop")
        .unwrap();
    fx.dash.keybinds = crate::keybinds::load();
    fx.dash.set_page = Some(crate::dash::SetPage::Keybinds);
    let mut isl = Island::new();
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    isl.set_state(St::Settings, &fx.now);
    let cx = fx.ctx();
    let mut hits = Vec::new();
    for _ in 0..35 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        hits = isl.render(&mut pm, &cx);
    }
    assert!(
        hits.iter().any(|h| matches!(h.act, Act::BindKey(_))),
        "no keybind hits"
    );
    assert!(
        hits.iter().any(|h| matches!(h.act, Act::BindCmd(_))),
        "no command hits"
    );
    assert!(
        hits.iter().any(|h| matches!(h.act, Act::BindAdd)),
        "no add-keybind hit"
    );
    assert!(!fx.dash.keybinds.is_empty());
}

#[test]
fn settings_sidebar_is_an_inset_rail_in_notch_presets() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Notch);
    fx.dash.set_cat = 2;
    let mut isl = Island::new();
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    isl.set_state(St::Settings, &fx.now);
    let cx = fx.ctx();
    for _ in 0..35 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        let _ = isl.render(&mut pm, &cx);
    }
    let (ax, ay, _aw, ah) = isl.rect();
    // The inset rounded rail carries the lighter tint ...
    let rail = pm
        .pixel((ax + 100.0) as u32, (ay + ah - 20.0) as u32)
        .unwrap();
    assert!(rail.red() > 10, "sidebar rail tint missing: {rail:?}");
    // ... while the panel margin below/left of the rail stays the plain panel black.
    let below = pm
        .pixel((ax + 100.0) as u32, (ay + ah - 5.0) as u32)
        .unwrap();
    let left = pm.pixel((ax + 5.0) as u32, (ay + ah / 2.0) as u32).unwrap();
    assert!(
        below.red() < 10,
        "rail should not touch the panel bottom: {below:?}"
    );
    assert!(
        left.red() < 10,
        "rail should stay inset from the panel left: {left:?}"
    );
}

#[test]
fn settings_subpages_have_an_in_header_back_button() {
    let _g = crate::gfx::lock_render();
    let mut fx = Fx::new(crate::appearance::Appearance::Classic);
    fx.dash.set_cat = 9;
    fx.dash.set_page = Some(crate::dash::SetPage::CursorTheme);
    let mut isl = Island::new();
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    isl.set_state(St::Settings, &fx.now);
    let cx = fx.ctx();
    let mut hits = Vec::new();
    for _ in 0..35 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        hits = isl.render(&mut pm, &cx);
    }
    assert!(
        hits.iter().any(|h| h.act == Act::SettingsPageBack),
        "a Settings subpage must expose a header back control"
    );
}

#[test]
fn every_settings_page_and_subpage_renders_without_panicking() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Classic);
    fx.dash.audio = crate::audio::AudioState {
        sinks: vec![crate::audio::AudioDevice {
            name: "sink".into(),
            desc: "Speakers".into(),
        }],
        sources: vec![crate::audio::AudioDevice {
            name: "mic".into(),
            desc: "Microphone".into(),
        }],
        cards: vec![crate::audio::AudioCard {
            name: "card".into(),
            desc: "Built-in Audio".into(),
            active: "output:analog-stereo".into(),
            profiles: vec![
                crate::audio::AudioProfile {
                    name: "off".into(),
                    desc: "Off".into(),
                    available: true,
                },
                crate::audio::AudioProfile {
                    name: "output:analog-stereo".into(),
                    desc: "Analog Stereo Output".into(),
                    available: true,
                },
                crate::audio::AudioProfile {
                    name: "output:hdmi".into(),
                    desc: "HDMI".into(),
                    available: false,
                },
            ],
        }],
        apps: vec![crate::audio::AudioApp {
            id: 55,
            name: "foot".into(),
            volume: 0.5,
            muted: false,
        }],
        default_sink: "sink".into(),
        default_source: "mic".into(),
        mic_muted: false,
        mic_volume: 0.5,
        available: true,
    };
    fx.dash.bt_devices = vec![crate::net::BtDevice {
        mac: "AA:BB".into(),
        name: "Headphones".into(),
        connected: true,
        paired: true,
        trusted: true,
        battery: Some(80),
    }];
    fx.dash.bt_powered = true;
    fx.dash.cursor_themes = vec!["Bibata".into(), "default".into()];
    fx.dash.icon_themes = vec!["Adwaita".into(), "Papirus".into()];
    fx.dash.gtk_themes = vec!["Adwaita".into(), "Graphite".into()];
    fx.dash.app_choices = vec![("Brave".into(), "brave.desktop".into())];
    fx.dash.cursor_theme = "Bibata".into();
    fx.dash.icon_theme = "Adwaita".into();
    fx.dash.gtk_theme = "Adwaita".into();
    fx.dash.default_apps[0] = "brave.desktop".into();
    fx.dash.default_app_names[0] = "Brave".into();
    fx.dash.sys_info = crate::sys::SysInfo {
        host: "host".into(),
        kernel: "6.12".into(),
        hyprland: "Hyprland 0.57.2".into(),
        ips: "192.168.1.2".into(),
        uptime: "1h 2m".into(),
        deps: crate::config::DEP_TOOLS
            .iter()
            .map(|t| (t.to_string(), true))
            .collect(),
    };
    let mut isl = Island::new();
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    isl.set_state(St::Settings, &fx.now);
    let mut render = |fx: &Fx, isl: &mut Island, pm: &mut Pixmap| -> Vec<Hit> {
        let cx = fx.ctx();
        let mut hits = Vec::new();
        for _ in 0..8 {
            isl.retarget(&cx);
            isl.step(1.0 / 60.0);
            hits = isl.render(pm, &cx);
        }
        hits
    };
    // every sidebar category
    for cat in 0..crate::config::CATEGORIES.len() {
        fx.dash.set_cat = cat;
        fx.dash.set_page = None;
        fx.dash.set_search.clear();
        fx.dash.set_search_edit = false;
        let hits = render(&fx, &mut isl, &mut pm);
        assert!(!hits.is_empty(), "category {cat} produced no hits");
    }
    // every picker subpage, populated and empty
    let subpages = [
        crate::dash::SetPage::AudioOut,
        crate::dash::SetPage::AudioIn,
        crate::dash::SetPage::CursorTheme,
        crate::dash::SetPage::IconTheme,
        crate::dash::SetPage::GtkTheme,
        crate::dash::SetPage::DefaultApp(0),
        crate::dash::SetPage::DefaultApp(1),
        crate::dash::SetPage::DefaultApp(2),
        crate::dash::SetPage::DefaultApp(3),
        crate::dash::SetPage::AudioProfile,
        crate::dash::SetPage::AppVolume,
        crate::dash::SetPage::Bluetooth,
        crate::dash::SetPage::Keybinds,
    ];
    for page in subpages {
        fx.dash.set_page = Some(page);
        let hits = render(&fx, &mut isl, &mut pm);
        assert!(
            hits.iter().any(|h| h.act == Act::SettingsPageBack),
            "subpage {page:?} has no back button"
        );
    }
    // search view
    fx.dash.set_page = None;
    fx.dash.set_search = "volume".into();
    fx.dash.set_focus = Some(0);
    let hits = render(&fx, &mut isl, &mut pm);
    assert!(!hits.is_empty());
    // empty states for the dynamic lists
    fx.dash.set_search.clear();
    fx.dash.audio.cards.clear();
    fx.dash.audio.apps.clear();
    fx.dash.bt_devices.clear();
    for page in [
        crate::dash::SetPage::AudioProfile,
        crate::dash::SetPage::AppVolume,
        crate::dash::SetPage::Bluetooth,
        crate::dash::SetPage::Keybinds,
    ] {
        fx.dash.set_page = Some(page);
        let _ = render(&fx, &mut isl, &mut pm);
    }
    // updates: System page, left wake bubble, and the update prompt panel
    fx.dash.update_count = 741;
    fx.dash.update_packages = vec!["linux".into(), "foot".into(), "git".into()];
    fx.dash.set_page = None;
    fx.dash.set_cat = 11;
    let hits = render(&fx, &mut isl, &mut pm);
    assert!(
        hits.iter().any(|h| h.act == Act::OpenUpdates),
        "update bubble hit missing"
    );
    assert!(isl.update_bubble.is_some());
    isl.set_state(St::Updates, &fx.now);
    let hits = render(&fx, &mut isl, &mut pm);
    assert!(hits.iter().any(|h| h.act == Act::UpdateRun));
    assert!(hits.iter().any(|h| h.act == Act::UpdateClose));
}

fn bar_frames(
    island: &mut Island,
    fx: &Fx,
    w: f32,
    panel_h: f32,
    frames: usize,
) -> (Vec<Hit>, Pixmap, Pixmap) {
    let mut bar_pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    let mut panel_pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
    let mut hits = Vec::new();
    for _ in 0..frames {
        let cx = fx.ctx();
        island.retarget(&cx);
        island.step(1.0 / 60.0);
        bar_pm.data_mut().fill(0);
        let bar_hits = island.render_bar_strip(&mut bar_pm, &cx);
        island.resize_mask(w as u32, panel_h as u32);
        panel_pm.data_mut().fill(0);
        let mut ph = island.render_bar_panel(&mut panel_pm, &cx, w, panel_h);
        let off = crate::appearance::BAR_H;
        for h in &mut ph {
            h.y += off;
        }
        ph.extend(bar_hits);
        hits = ph;
    }
    (hits, bar_pm, panel_pm)
}

fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * pm.width() + x) * 4) as usize;
    let d = pm.data();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

fn alpha_bbox(pm: &Pixmap) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = (pm.width(), pm.height());
    let d = pm.data();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if d[((y * w + x) * 4) as usize + 3] != 0 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 == 0 {
        None
    } else {
        Some((x0, y0, x1, y1))
    }
}

fn assert_shell_close(
    a: &crate::appearance::ShellShape,
    b: &crate::appearance::ShellShape,
    ctx: &str,
) {
    for (name, x, y) in [
        ("left", a.left, b.left),
        ("right", a.right, b.right),
        ("top", a.top, b.top),
        ("bottom", a.bottom, b.bottom),
        ("r_tl", a.r_tl, b.r_tl),
        ("r_tr", a.r_tr, b.r_tr),
        ("r_bl", a.r_bl, b.r_bl),
        ("r_br", a.r_br, b.r_br),
        ("center", a.center, b.center),
        ("tab_top", a.tab_top, b.tab_top),
        ("tab_bottom", a.tab_bottom, b.tab_bottom),
        ("tab_top_half", a.tab_top_half, b.tab_top_half),
        ("tab_bottom_half", a.tab_bottom_half, b.tab_bottom_half),
        ("tab_step", a.tab_step, b.tab_step),
        ("tab_curve", a.tab_curve, b.tab_curve),
    ] {
        assert!(
            (x - y).abs() < 1e-3,
            "{ctx}: {name} differs: {x} vs {y} ({a:?} vs {b:?})"
        );
    }
}

/// Snapshot an appearance/state pair through the same `snapshot_frame` path the overlay uses,
/// returning the snapshot, its natural shell rect/radius, and the bar clock width.
fn overlay_snapshot(
    preset: crate::appearance::Appearance,
    overlay_w: f32,
) -> (Pixmap, (f32, f32, f32, f32), f32, f32) {
    let mut fx = Fx::new(preset);
    fx.cfg.appearance = preset;
    fx.cfg.clock_date = false;
    let clock_w = crate::ui::width(&fx.fonts, &crate::ui::BAR_CLOCK, &fx.now.time_string());
    let cx = fx.ctx();
    let mut isl = Island::new();
    isl.set_state(St::Idle, &fx.now);
    let (pm, rect, r) = isl
        .snapshot_frame(&cx, overlay_w, St::Idle)
        .expect("snapshot frame");
    (pm, rect, r, clock_w)
}

#[test]
fn top_bar_draws_a_full_width_strip_and_modules() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let (hits, bar_pm, panel_pm) = bar_frames(&mut isl, &fx, w, 300.0, 40);
    // The strip surface is only BAR_H tall and opaque edge to edge.
    assert_eq!(bar_pm.height(), crate::appearance::BAR_H as u32);
    for x in [1, 10, 700, 1200, 1398] {
        assert_eq!(
            px(&bar_pm, x, 10)[3],
            255,
            "bar background missing at x={x}"
        );
    }
    // No white bottom hairline: the last bar row is the same near-black as the strip.
    assert_eq!(&px(&bar_pm, 700, 35)[..3], &[6, 6, 8]);
    // Resting states live in the modules: the panel surface stays fully transparent.
    assert_eq!(px(&panel_pm, 700, 6)[3], 0);
    assert_eq!(px(&panel_pm, 700, 100)[3], 0);
    // Modules are interactive.
    for want in [
        Act::BarWorkspace(1),
        Act::BarMedia,
        Act::BarCalendar,
        Act::BarNotif,
        Act::BarSettings,
    ] {
        assert!(
            hits.iter().any(|h| h.act == want),
            "missing top bar hit {want:?}"
        );
    }
    assert!(hits
        .iter()
        .find(|h| h.act == Act::BarCalendar)
        .is_some_and(|h| h.x >= 0.0 && h.x + h.w <= w && h.y < crate::appearance::BAR_H));
}

#[test]
fn snapshot_frames_render_for_every_appearance() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    for preset in [
        crate::appearance::Appearance::Classic,
        crate::appearance::Appearance::Notch,
        crate::appearance::Appearance::CurvedNotch,
        crate::appearance::Appearance::Bar,
        crate::appearance::Appearance::Floating,
    ] {
        let mut fx = Fx::new(preset);
        fx.cfg.appearance = preset;
        let mut isl = Island::new();
        isl.set_state(St::Idle, &fx.now);
        let mut ti = isl.clone();
        let cx = fx.ctx();
        let (pm, rect, _r) = ti
            .snapshot_frame(&cx, 1400.0, St::Idle)
            .expect("snapshot frame");
        assert!(pm.width() > 0 && pm.height() > 0, "{preset:?}");
        assert!(rect.2 > 0.0 && rect.3 > 0.0, "{preset:?}");
    }
}

#[test]
fn snapshot_alpha_bounds_stay_within_each_forms_strip() {
    let _g = crate::gfx::lock_render();
    let gs = 1.25f32;
    crate::gfx::set_gscale(gs);
    let overlay_w = 1400.0f32;
    for preset in [
        crate::appearance::Appearance::Classic,
        crate::appearance::Appearance::Notch,
        crate::appearance::Appearance::CurvedNotch,
        crate::appearance::Appearance::Bar,
        crate::appearance::Appearance::Floating,
    ] {
        let (pm, rect, _r, _cw) = overlay_snapshot(preset, overlay_w);
        let (x0, y0, x1, y1) = alpha_bbox(&pm).expect("snapshot has content");
        assert!(x0 < x1 && y0 < y1, "{preset:?}");
        if preset.is_bar() {
            let bar_limit = ((crate::appearance::BAR_H + 2.0) * gs).ceil() as u32;
            assert_eq!(pm.width(), ((overlay_w * gs).ceil() as u32).max(1));
            assert_eq!(
                pm.height(),
                ((crate::appearance::BAR_H * gs).ceil() as u32).max(1)
            );
            assert!(
                y1 <= bar_limit,
                "{preset:?} snapshot paints below the bar strip: bottom row {y1} > {bar_limit}"
            );
            assert!(x1 <= pm.width());
        } else {
            assert_eq!(pm.width(), ((SURF_W as f32 * gs).ceil() as u32).max(1));
            assert_eq!(pm.height(), ((SURF_H as f32 * gs).ceil() as u32).max(1));
            // Resting Classic/Notch content is the clock inside the pill; no leftover
            // surface or ghost content may survive below it.
            let pill_bottom = ((rect.1 + rect.3) * gs).ceil() as u32 + 1;
            assert!(
                y1 <= pill_bottom,
                "{preset:?} snapshot content reaches y={y1} below resting pill {rect:?}"
            );
            assert!(rect.0 >= 0.0 && rect.0 + rect.2 <= SURF_W as f32 + 0.01);
        }
    }
    crate::gfx::set_gscale(1.0);
}

#[test]
fn cross_bar_overlay_frames_morph_cleanly_in_both_directions() {
    let _g = crate::gfx::lock_render();
    let overlay_w = 1400.0f32;
    use crate::appearance::{Appearance, ShellShape};
    for gs in [1.0f32, 1.25] {
        crate::gfx::set_gscale(gs);
        for (from, to) in [
            (Appearance::Floating, Appearance::Classic),
            (Appearance::Bar, Appearance::Classic),
            (Appearance::Classic, Appearance::Floating),
            (Appearance::Classic, Appearance::Bar),
        ] {
            let (old_pm, old_nat, old_r, old_clock) = overlay_snapshot(from, overlay_w);
            let (new_pm, new_nat, new_r, new_clock) = overlay_snapshot(to, overlay_w);
            let old_bar = from.is_bar();
            let new_bar = to.is_bar();
            let old_rect = crate::overlay_rect(old_bar, old_nat, overlay_w);
            let new_rect = crate::overlay_rect(new_bar, new_nat, overlay_w);
            let old_fmix = if from.is_floating() { 1.0 } else { 0.0 };
            let new_fmix = if to.is_floating() { 1.0 } else { 0.0 };
            let old_shape = if old_bar {
                crate::bar_shell_shape(from, overlay_w, old_rect.3, old_fmix, old_clock)
            } else {
                ShellShape::island(from, old_rect, old_r)
            };
            let new_shape = if new_bar {
                crate::bar_shell_shape(to, overlay_w, new_rect.3, new_fmix, new_clock)
            } else {
                ShellShape::island(to, new_rect, new_r)
            };
            let old_fill = crate::appearance_fill(from, old_fmix);
            let new_fill = crate::appearance_fill(to, new_fmix);
            let overlay_h = crate::overlay_height(old_rect, new_rect, &old_pm, &new_pm, gs);
            assert!(overlay_h >= old_rect.1 + old_rect.3 - 0.01);
            assert!(overlay_h >= new_rect.1 + new_rect.3 - 0.01);
            let ow_px = ((overlay_w * gs).ceil() as u32).max(1);
            let oh_px = ((overlay_h * gs).ceil() as u32).max(1);
            let mut old_canvas = Pixmap::new(ow_px, oh_px).unwrap();
            let mut new_canvas = Pixmap::new(ow_px, oh_px).unwrap();
            old_canvas.data_mut().fill(0);
            new_canvas.data_mut().fill(0);
            let img_paint = tiny_skia::PixmapPaint::default();
            let old_x = crate::overlay_canvas_offset(old_bar, overlay_w, gs);
            let new_x = crate::overlay_canvas_offset(new_bar, overlay_w, gs);
            old_canvas.draw_pixmap(
                old_x,
                0,
                old_pm.as_ref(),
                &img_paint,
                tiny_skia::Transform::identity(),
                None,
            );
            new_canvas.draw_pixmap(
                new_x,
                0,
                new_pm.as_ref(),
                &img_paint,
                tiny_skia::Transform::identity(),
                None,
            );
            let old_bbox = alpha_bbox(&old_canvas).expect("old canvas content");
            let new_bbox = alpha_bbox(&new_canvas).expect("new canvas content");
            let bar_limit = ((crate::appearance::BAR_H + 2.0) * gs).ceil() as u32;
            if old_bar {
                assert!(
                    old_bbox.3 <= bar_limit,
                    "{from:?} old snapshot paints below its strip: {old_bbox:?}"
                );
            }
            if new_bar {
                assert!(
                    new_bbox.3 <= bar_limit,
                    "{to:?} new snapshot paints below its strip: {new_bbox:?}"
                );
            }
            assert!(old_bbox.3 <= oh_px && new_bbox.3 <= oh_px);

            for &q in &[0.0f32, 0.05, 0.10, 0.18, 0.25, 0.5, 0.75, 0.9, 1.0] {
                let mut frame = Pixmap::new(ow_px, oh_px).unwrap();
                frame.data_mut().fill(0);
                let mut mask = tiny_skia::Mask::new(ow_px, oh_px).unwrap();
                let used = crate::draw_overlay_frame(
                    &mut frame,
                    &mut mask,
                    old_canvas.as_ref(),
                    new_canvas.as_ref(),
                    old_shape,
                    new_shape,
                    old_fill,
                    new_fill,
                    q,
                );
                assert_eq!(
                    (mask.width(), mask.height()),
                    (frame.width(), frame.height()),
                    "{from:?}->{to:?} q={q}: mask dimensions must match the frame"
                );
                let expected_shell = crate::overlay_shape(old_shape, new_shape, q);
                assert_shell_close(&used, &expected_shell, &format!("{from:?}->{to:?} q={q}"));
                let path = expected_shell.path().expect("shell path");
                let mut expected_mask = tiny_skia::Mask::new(ow_px, oh_px).unwrap();
                expected_mask.fill_path(
                    &path,
                    tiny_skia::FillRule::Winding,
                    true,
                    crate::gfx::tf(),
                );
                assert_eq!(
                    mask.data(),
                    expected_mask.data(),
                    "{from:?}->{to:?} q={q}: clip mask must match the drawn shell (same tab scale)"
                );
                let mut visible = 0usize;
                for (i, p) in frame.data().chunks_exact(4).enumerate() {
                    if expected_mask.data()[i] == 0 {
                        assert_eq!(
                            p[3], 0,
                            "{from:?}->{to:?} q={q}: alpha {} outside shell at pixel {i}",
                            p[3]
                        );
                    } else if p[3] != 0 {
                        visible += 1;
                    }
                }
                assert!(visible > 0, "{from:?}->{to:?} q={q}: frame is empty");
                if q == 0.0 {
                    assert_shell_close(&used, &old_shape, &format!("{from:?}->{to:?} q=0"));
                }
                if q == 1.0 {
                    assert_shell_close(&used, &new_shape, &format!("{from:?}->{to:?} q=1"));
                    let bbox = alpha_bbox(&frame).expect("final overlay frame");
                    let bottom = used.bottom * gs;
                    assert!(
                        (bbox.3 as f32 - bottom).abs() <= 2.5,
                        "{from:?}->{to:?}: final frame bottom {:?} != target shell bottom {bottom}",
                        bbox
                    );
                }
            }
        }
    }
    crate::gfx::set_gscale(1.0);
}

#[test]
fn overlay_handoff_renders_the_settled_target_appearance() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    // Classic target: snap the real island like the overlay handoff does and verify the
    // settled pill geometry and opaque surface with nothing below it.
    {
        let fx = Fx::new(crate::appearance::Appearance::Classic);
        let cx = fx.ctx();
        let mut isl = Island::new();
        isl.set_state(St::Idle, &fx.now);
        isl.snap_to_target(&cx);
        let (ax, ay, aw, ah) = isl.rect();
        assert!((aw - 140.0).abs() < 0.6, "classic width {aw}");
        assert!((ah - 40.0).abs() < 0.6, "classic height {ah}");
        assert!((ay - 5.0).abs() < 0.01);
        let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
        pm.data_mut().fill(0);
        let mut snap = isl.clone();
        snap.set_surf_size(SURF_W as f32, SURF_H as f32);
        snap.resize_mask(SURF_W, SURF_H);
        let _ = snap.render(&mut pm, &cx);
        assert_eq!(
            px(&pm, (ax + aw / 2.0) as u32, (ay + ah / 2.0) as u32)[3],
            255
        );
        let bbox = alpha_bbox(&pm).expect("classic content");
        assert!(
            bbox.3 <= (ay + ah + 2.0) as u32,
            "classic handoff leaves content below the pill: {bbox:?}"
        );
    }
    // Floating target: the settled target strip is confined to the bar rows and keeps the
    // rounded side margins transparent; no Classic-geometry ghost below it.
    {
        let mut fx = Fx::new(crate::appearance::Appearance::Floating);
        fx.cfg.appearance = crate::appearance::Appearance::Floating;
        let cx = fx.ctx();
        let mut isl = Island::new();
        isl.set_state(St::Idle, &fx.now);
        isl.set_surf_size(1400.0, crate::appearance::BAR_H);
        isl.snap_to_target(&cx);
        let mut pm = Pixmap::new(1400, crate::appearance::BAR_H as u32).unwrap();
        pm.data_mut().fill(0);
        let _ = isl.render_bar_strip(&mut pm, &cx);
        assert_eq!(px(&pm, 2, 10)[3], 0, "floating side margin must be clear");
        assert!(px(&pm, 700, 18)[3] > 0, "floating bar body missing");
        let bbox = alpha_bbox(&pm).expect("floating bar content");
        assert!(bbox.3 as f32 <= (crate::appearance::BAR_H + 2.0).ceil());
    }
    // The reverse target (Classic) and forward target (Floating) share the same endpoints
    // as the overlay shapes; a settled target rect matches the last overlay frame.
    let floating = crate::appearance::ShellShape::floating(
        1400.0,
        crate::appearance::BAR_H,
        180.0,
        1.0,
    )
    .unwrap();
    let classic = crate::appearance::ShellShape::island(
        crate::appearance::Appearance::Classic,
        (630.0, 5.0, 140.0, 40.0),
        20.0,
    );
    assert_shell_close(
        &crate::overlay_shape(floating, classic, 1.0),
        &classic,
        "floating->classic final",
    );
    assert_shell_close(
        &crate::overlay_shape(classic, floating, 1.0),
        &floating,
        "classic->floating final",
    );
}

#[test]
fn floating_bar_draws_rounded_sides_clock_tab_and_outline() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Floating);
    fx.theme.set_pywal(false);
    let w = 1400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let (hits, bar_pm, panel_pm) = bar_frames(&mut isl, &fx, w, 300.0, 40);
    assert_eq!(bar_pm.height(), crate::appearance::BAR_H as u32);
    // Transparent rounded side margins; dark translucent fill inside the capsule.
    for x in [1u32, (w as u32) - 2] {
        assert_eq!(
            px(&bar_pm, x, 10)[3],
            0,
            "side margin should be transparent at x={x}"
        );
    }
    for x in [60u32, 400, 700, 1100, 1340] {
        let p = px(&bar_pm, x, 6);
        assert!(p[3] >= 210, "floating background missing at x={x}: {p:?}");
        assert!(
            p[0] < 40 && p[1] < 40 && p[2] < 60,
            "floating fill should be dark at x={x}: {p:?}"
        );
    }
    // Raised center clock tab: its bottom edge is higher than the side pills.
    assert_eq!(
        px(&bar_pm, 700, 33)[3],
        0,
        "center tab lifts the bottom edge"
    );
    assert!(
        px(&bar_pm, 200, 33)[3] > 0,
        "side pill extends lower than the center tab"
    );
    // Light outline on the lower edge of the side pill.
    let edge = px(&bar_pm, 200, 34);
    assert!(
        edge[3] > 80 && edge[2] > edge[0],
        "outline missing: {edge:?}"
    );
    // Resting states stay in the bar modules; panel surface is empty.
    assert_eq!(px(&panel_pm, 700, 6)[3], 0);
    assert_eq!(px(&panel_pm, 700, 100)[3], 0);
    for want in [
        Act::BarWorkspace(1),
        Act::BarMedia,
        Act::BarCalendar,
        Act::BarNotif,
        Act::BarSettings,
    ] {
        assert!(
            hits.iter().any(|h| h.act == want),
            "missing floating bar hit {want:?}"
        );
    }
}

#[test]
fn top_bar_panels_open_centered_below_the_bar_and_close_cleanly() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);

    // Capture the volume module's anchor while the bar is rendered, then open the Dashboard:
    // it should anchor under that module (clamped to the screen), not in the middle.
    let (idle_hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 1);
    let vol_cx = idle_hits
        .iter()
        .find(|h| h.act == Act::BarVolume)
        .map(|h| h.x + h.w / 2.0)
        .expect("volume module hit");
    isl.set_state(St::Dashboard, &fx.now);
    let (hits, bar_pm, pm) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
    assert!((ry - crate::appearance::BAR_GAP).abs() < 0.01);
    let sh_fx = crate::appearance::bar_shoulder(rw, rh).0;
    let room = ((w - rw) / 2.0).max(0.0);
    let margin = (8.0 + sh_fx).min(room).max(0.0);
    let want_x = (vol_cx - rw / 2.0).clamp(margin, (w - rw - margin).max(margin));
    assert!(
        (rx - want_x.round()).abs() < 0.6,
        "dashboard should open under volume module: x={rx}, want={want_x}, vol={vol_cx}"
    );
    // Panel content hits are in screen coords after the +BAR_H translation.
    assert!(hits
        .iter()
        .any(|h| (h.act == Act::OpenDashboard || h.act == Act::DashClose)
            && h.y >= crate::appearance::BAR_H));
    // Panel body opaque inside its local rect, transparent just outside; bar strip intact.
    assert_eq!(px(&bar_pm, 700, 9)[3], 255);
    assert_eq!(px(&pm, (rx + 4.0) as u32, (ry + rh / 2.0) as u32)[3], 255);
    assert_eq!(
        px(&pm, (rx - 4.0).max(1.0) as u32, (ry + rh / 2.0) as u32)[3],
        0
    );
    // Curved-notch attached popup: the top flares out past the panel rect through concave
    // shoulders, while the body side below the shoulder and the bottom corner stay rounded.
    assert_eq!(
        px(&pm, rx as u32, ry as u32)[3],
        255,
        "top edge should be attached to the bar"
    );
    assert_eq!(
        px(&pm, (rx - 6.0) as u32, ry as u32)[3],
        255,
        "curved shoulder should flare past the panel side at the bar edge"
    );
    assert_eq!(
        px(&pm, (rx - 6.0) as u32, (ry + 60.0) as u32)[3],
        0,
        "below the shoulder the side should be straight"
    );
    assert_eq!(
        px(&pm, rx as u32, (ry + rh - 1.0) as u32)[3],
        0,
        "bottom corner should be rounded"
    );
    // Notifications anchor under the bell icon, not the screen centre.
    isl.set_state(St::Notifications, &fx.now);
    let (nhits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    let bell_cx = nhits
        .iter()
        .find(|h| h.act == Act::BarNotif)
        .map(|h| h.x + h.w / 2.0)
        .expect("bell hit");
    let (nrx, _, nrw, nrh) = isl.bar_panel_rect_for(w);
    let n_sh_fx = crate::appearance::bar_shoulder(nrw, nrh).0;
    let nroom = ((w - nrw) / 2.0).max(0.0);
    let nmargin = (8.0 + n_sh_fx).min(nroom).max(0.0);
    let want_nx = (bell_cx - nrw / 2.0).clamp(nmargin, (w - nrw - nmargin).max(nmargin));
    assert!(
        (nrx - want_nx.round()).abs() < 0.6,
        "notifications should open under bell: x={nrx}, want={want_nx}, bell={bell_cx}"
    );
    // Close: after the 400 ms fade the panel surface is completely transparent (no ghost).
    isl.set_state(St::Idle, &fx.now);
    let (_, bar_pm, pm) = bar_frames(&mut isl, &fx, w, panel_h, 45);
    for y in [2u32, 20, 100, 300] {
        for x in [20u32, 700, 1380] {
            assert_eq!(px(&pm, x, y)[3], 0, "stale panel pixel at ({x},{y})");
        }
    }
    assert_eq!(px(&bar_pm, 700, 9)[3], 255, "bar must remain after close");
}

#[test]
fn top_bar_modules_show_battery_volume_timer_and_update_hits() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    fx.cfg.update_bubble = true;
    fx.dash.update_count = 3;
    fx.timer.started = true;
    fx.timer.total = 300;
    fx.timer.remaining = 120;
    let batt = Batt {
        pct: 80,
        charging: false,
        mins_left: Some(120),
        full_wh: 50.0,
        design_wh: 50.0,
        health_pct: 96,
        cycles: Some(10),
    };
    let c = fx.ctx();
    let cx = Ctx {
        batt: Some(&batt),
        ..c
    };
    let w = 1500.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    let mut hits = Vec::new();
    for _ in 0..40 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        pm.data_mut().fill(0);
        hits = isl.render_bar_strip(&mut pm, &cx);
    }
    for want in [
        Act::BarBattery,
        Act::BarBrightness,
        Act::BarVolume,
        Act::BarUpdates,
        Act::TimerExpand,
    ] {
        assert!(
            hits.iter().any(|h| h.act == want),
            "missing top bar hit {want:?}"
        );
    }
}

#[test]
fn top_bar_uses_its_own_drop_in_motion() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
    assert!(isl.bar_mode);
    assert!((isl.morph_dur() - BAR_MORPH).abs() < 1e-6);
    assert!((isl.base_scale_for(St::Dashboard) - 0.94).abs() < 1e-6);

    // Opening a panel jumps straight to the full dropdown size (no grow-from-a-pill), then
    // slides/fades in over ~220 ms OutCubic.
    isl.set_state(St::Dashboard, &fx.now);
    let cx = fx.ctx();
    isl.retarget(&cx);
    assert!(
        isl.w.done() && isl.h.done(),
        "bar panel should open at full size"
    );
    let target_h = isl.h.to;
    isl.step(1.0 / 60.0);
    let early = isl.content_anim().0;
    assert!(
        early > 0.0 && early < 0.5,
        "panel should still be fading in: {early}"
    );
    // Bar motion is much quicker than the 400 ms island morph: settled well before 0.4 s.
    for _ in 0..16 {
        isl.step(1.0 / 60.0);
    }
    assert!(!isl.animating(), "bar drop-in should finish within ~250 ms");
    assert!(isl.bar_panel_visible());

    // Closing holds the panel geometry while it collapses/fades up instead of shrinking into
    // a small pill, and finishes faster than the opening.
    isl.set_state(St::Idle, &fx.now);
    assert!(isl.bar_closing);
    assert!(isl.morph_dur() < BAR_MORPH);
    let cx = fx.ctx();
    isl.retarget(&cx);
    assert!(
        (isl.h.to - target_h).abs() < 0.01,
        "closing must hold panel size"
    );
    for _ in 0..14 {
        isl.step(1.0 / 60.0);
    }
    assert!(
        !isl.bar_panel_visible(),
        "bar panel should be gone after ~180 ms"
    );
}

#[test]
fn top_bar_persistent_workspaces_fill_pills_and_keep_the_clock_centred() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    fx.lyrics.has = true;
    fx.lyrics.line = "A fairly long current lyric line".into();
    let w = 1400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);

    // Three real workspaces (<= 5): the media pill and lyrics stay together on the left
    // after the workspace pills, before the centred clock.
    let (hits, _, _) = bar_frames(&mut isl, &fx, w, 300.0, 40);
    let clock = hits
        .iter()
        .find(|h| h.act == Act::BarCalendar)
        .expect("bar clock hit")
        .clone();
    assert!(
        (clock.x + clock.w / 2.0 - w / 2.0).abs() < 1.0,
        "clock stays centred: {:?}",
        clock
    );
    let media = hits
        .iter()
        .find(|h| h.act == Act::BarMedia)
        .expect("media pill hit")
        .clone();
    let lyrics = hits
        .iter()
        .find(|h| h.act == Act::BarLyrics)
        .expect("lyrics pill hit")
        .clone();
    assert!(media.x + media.w <= lyrics.x + 0.01, "lyrics follows media");
    assert!(
        lyrics.x + lyrics.w <= clock.x + 0.01,
        "media+lyrics stay left of the clock: lyr right={} clock x={}",
        lyrics.x + lyrics.w,
        clock.x
    );

    // Ten persistent workspaces: pills fill 1..=10 without overlapping, the clock stays
    // centred and the lyric pill moves to the free span right of the clock while the media
    // pill keeps the left span.
    fx.cfg.bar_ws_persistent = true;
    fx.cfg.bar_ws_count = 10;
    let (hits, _, _) = bar_frames(&mut isl, &fx, w, 300.0, 40);
    let mut ws: Vec<&Hit> = (1..=10)
        .map(|id| {
            hits.iter()
                .find(|h| h.act == Act::BarWorkspace(id))
                .unwrap_or_else(|| panic!("missing persistent workspace pill {id}"))
        })
        .collect();
    ws.sort_by(|a, b| a.x.partial_cmp(&b.x).unwrap());
    for pair in ws.windows(2) {
        assert!(
            pair[0].x + pair[0].w <= pair[1].x + 0.01,
            "persistent workspace pills must not overlap"
        );
    }
    let clock = hits
        .iter()
        .find(|h| h.act == Act::BarCalendar)
        .expect("bar clock hit")
        .clone();
    assert!(
        (clock.x + clock.w / 2.0 - w / 2.0).abs() < 1.0,
        "clock stays centred with ten workspaces"
    );
    let media = hits
        .iter()
        .find(|h| h.act == Act::BarMedia)
        .expect("media pill hit")
        .clone();
    let lyrics = hits
        .iter()
        .find(|h| h.act == Act::BarLyrics)
        .expect("lyrics pill hit")
        .clone();
    let last = ws.last().unwrap();
    assert!(
        last.x + last.w <= media.x + 0.01,
        "workspace pills clear the media pill"
    );
    assert!(
        media.x + media.w <= clock.x + 0.01,
        "media pill stays left of the clock"
    );
    assert!(
        lyrics.x >= clock.x + clock.w - 0.01,
        "lyrics moves right of the clock with >5 workspaces: lyr x={} clock right={}",
        lyrics.x,
        clock.x + clock.w
    );
    assert!(lyrics.x + lyrics.w <= w, "lyrics pill stays on screen");
    // Toggling persistence off drops the synthetic pills (Fx has only workspaces 1..3).
    fx.cfg.bar_ws_persistent = false;
    let (hits, _, _) = bar_frames(&mut isl, &fx, w, 300.0, 4);
    assert!(!hits.iter().any(|h| h.act == Act::BarWorkspace(10)));
}

#[test]
fn top_bar_start_button_opens_a_paged_app_grid() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    fx.launcher.debug_set_results(
        (0..20)
            .map(|i| crate::apps::AppEntry {
                name: format!("App {i}"),
                exec: format!("app{i}"),
                icon: String::new(),
                terminal: false,
            })
            .collect(),
    );
    let w = 1400.0f32;
    let panel_h = 520.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let (hits, bar_pm, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    let start = hits
        .iter()
        .find(|h| h.act == Act::BarStart)
        .expect("start button hit");
    assert!(start.x < 60.0 && start.h >= crate::appearance::BAR_H);
    // The start button is drawn on the bar strip.
    let sx = (start.x + start.w / 2.0) as u32;
    assert_eq!(px(&bar_pm, sx, (start.h / 2.0) as u32)[3], 255);

    isl.set_state(St::AppLauncher, &fx.now);
    let (hits, _, panel_pm) = bar_frames(&mut isl, &fx, w, panel_h, 30);
    assert!(isl.bar_panel_visible());
    let (rx, _, rw, rh) = isl.bar_panel_rect_for(w);
    assert!((rw - crate::start_ui::START_W).abs() < 1.0);
    assert!((rh - crate::start_ui::START_H).abs() < 1.0);
    assert_eq!(
        rx, 0.0,
        "start menu must be flush with the screen's left edge"
    );
    // Flush left: straight left edge and square bottom-left corner (no shoulder/bottom curve),
    // while the right side keeps its curved shoulder + rounded corner.
    assert_eq!(px(&panel_pm, 0, 2)[3], 255, "top-left touches the bar");
    assert_eq!(
        px(&panel_pm, 1, rh as u32 - 2)[3],
        255,
        "bottom-left must stay square/flush"
    );
    assert_eq!(
        px(&panel_pm, rw as u32 - 2, rh as u32 - 2)[3],
        0,
        "bottom-right keeps its rounded corner"
    );
    // A 4x3 page of tiles (12 of the 20 apps) is hit-testable.
    let off = crate::appearance::BAR_H;
    let tile = hits
        .iter()
        .find(|h| h.act == Act::AppPick(0))
        .expect("first app tile");
    assert!(tile.x >= rx && tile.x + tile.w <= rx + rw);
    assert!(tile.y >= off && tile.y + tile.h <= off + rh);
    for i in 0..12u16 {
        assert!(
            hits.iter().any(|h| h.act == Act::AppPick(i)),
            "missing tile {i}"
        );
    }
    assert!(!hits.iter().any(|h| h.act == Act::AppPick(12)));
    // Page down selection -> next page tiles become hit-testable.
    fx.launcher.grid_page(1);
    let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 4);
    assert!(hits.iter().any(|h| h.act == Act::AppPick(12)));
    assert!(!hits.iter().any(|h| h.act == Act::AppPick(0)));
    // The panel is actually painted (opaque background inside the card).
    assert_eq!(
        px(&panel_pm, (rx + rw / 2.0) as u32, off as u32 + 30)[3],
        255
    );
    // Leaving the launcher collapses the panel.
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 20);
    assert!(!isl.bar_panel_visible());
}

#[test]
fn top_bar_settings_docks_flush_to_the_right_edge() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 560.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);

    isl.set_state(St::Settings, &fx.now);
    let (_, _, panel_pm) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    assert!(isl.bar_panel_visible());
    let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
    assert!(
        (rx + rw - w).abs() < 0.5,
        "settings panel must touch the right screen edge: rx={rx} rw={rw} w={w}"
    );
    // Flush right: straight right side and square bottom-right corner, while the left side
    // keeps its curved shoulder join + rounded bottom-left corner.
    assert_eq!(
        px(&panel_pm, w as u32 - 1, 2)[3],
        255,
        "top-right touches the screen/bar edge"
    );
    assert_eq!(
        px(&panel_pm, w as u32 - 2, (ry + rh - 2.0) as u32)[3],
        255,
        "bottom-right must stay square/flush"
    );
    assert_eq!(
        px(&panel_pm, rx as u32 + 1, (ry + rh - 2.0) as u32)[3],
        0,
        "bottom-left keeps its rounded corner"
    );
    assert_eq!(
        px(&panel_pm, (rx - 10.0) as u32, 0)[3],
        255,
        "left shoulder still flares into the bar"
    );
    assert_eq!(
        px(&panel_pm, (rx + rw / 2.0) as u32, (ry + rh / 2.0) as u32)[3],
        255
    );
}

#[test]
fn top_bar_osd_renders_as_a_centered_dropdown_panel() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
    isl.set_state(St::Osd, &fx.now);
    assert!(isl.bar_panel_visible(), "OSD must open a bar panel");
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 30);
    let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
    assert!((rw - 300.0).abs() < 1.0 && (rh - 60.0).abs() < 1.0);
    assert!(
        (rx + rw / 2.0 - w / 2.0).abs() < 1.0,
        "OSD panel stays centred"
    );
    let mut pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
    isl.resize_mask(w as u32, panel_h as u32);
    pm.data_mut().fill(0);
    let _ = isl.render_bar_panel(&mut pm, &fx.ctx(), w, panel_h);
    assert_eq!(
        px(&pm, (rx + rw / 2.0) as u32, (ry + rh / 2.0) as u32)[3],
        255
    );
    // It is a transient pill: once the state leaves it, the panel collapses away.
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 20);
    assert!(!isl.bar_panel_visible());
}

#[test]
fn top_bar_panel_switch_glides_between_modules_instead_of_jumping() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
    isl.set_state(St::OmniCalendar, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 30);
    let (old_x, _, _, _) = isl.bar_panel_rect_for(w);
    let old_anchor = isl.bar_anchor_x.value();

    // Switch to another panel: the notch glides (anchor tween) and morphs size over
    // BAR_SWITCH OutQuint, with the two contents sliding on a shared axis.
    isl.set_state(St::BarVolume, &fx.now);
    assert!(isl.bar_switching);
    assert!(!isl.bar_closing);
    assert!((isl.morph_dur() - BAR_SWITCH).abs() < 1e-6);
    let cx = fx.ctx();
    isl.retarget(&cx);
    assert!(
        !isl.bar_anchor_x.done(),
        "anchor should tween between modules"
    );
    assert!(!isl.w.done() && !isl.h.done());
    assert!((isl.w.w - SHELL_SPRING_W * MORPH / BAR_SWITCH).abs() < 1e-4);
    assert!((isl.h.w - SHELL_SPRING_W * MORPH / BAR_SWITCH).abs() < 1e-4);
    for _ in 0..4 {
        isl.step(1.0 / 60.0);
    }
    let (mid_x, _, mid_w, _) = isl.bar_panel_rect_for(w);
    let target_anchor = isl.bar_panel_anchor.unwrap();
    assert!(
        (mid_x - old_x).abs() > 0.5 && (mid_x + mid_w / 2.0 - target_anchor).abs() > 0.5,
        "panel mid-switch should be between the old and new module"
    );
    let (a_in, s_in) = isl.content_anim();
    assert!(
        a_in > 0.0 && a_in < 1.0,
        "incoming content fades in: {a_in}"
    );
    assert!(s_in > 0.94 && s_in < 1.0);
    let _ = isl.render_bar_panel(
        &mut Pixmap::new(w as u32, panel_h as u32).unwrap(),
        &cx,
        w,
        panel_h,
    );

    for _ in 0..30 {
        isl.step(1.0 / 60.0);
    }
    isl.retarget(&fx.ctx());
    assert!(isl.bar_anchor_x.done());
    assert!(
        !isl.animating(),
        "panel switch should settle within ~300 ms"
    );
    assert!(isl.bar_panel_visible());
    let (new_x, _, _, _) = isl.bar_panel_rect_for(w);
    assert!((isl.bar_anchor_x.value() - target_anchor).abs() < 0.01);
    assert!(
        (new_x - old_x).abs() > 1.0,
        "new panel lives under its own module"
    );
    // No collapse/fade-out during a panel-to-panel switch; the shape stays opaque.
    assert!(isl.content_anim().0 >= 0.999);
}

#[test]
fn top_bar_shows_lyrics_when_toggled_on_and_available() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    fx.cfg.islands.lyrics = true;
    fx.lyrics.has = true;
    fx.lyrics.loading = false;
    fx.lyrics.line = "I been thinking of our future, 'cause I'll never see them again".into();
    let w = 1500.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    let mut hits = Vec::new();
    for _ in 0..40 {
        let cx = fx.ctx();
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        pm.data_mut().fill(0);
        hits = isl.render_bar_strip(&mut pm, &cx);
    }
    let lyr = hits
        .iter()
        .find(|h| h.act == Act::BarLyrics)
        .expect("lyrics module missing");
    assert!(
        lyr.w > 260.0,
        "lyrics pill should use the available bar width: {}",
        lyr.w
    );
    // While the backend is searching (loading) the module still shows up.
    fx.lyrics.has = false;
    fx.lyrics.loading = true;
    fx.lyrics.line.clear();
    let cx = fx.ctx();
    pm.data_mut().fill(0);
    let hits = isl.render_bar_strip(&mut pm, &cx);
    assert!(hits.iter().any(|h| h.act == Act::BarLyrics));
    // Toggled off: no lyrics module in the bar.
    fx.cfg.islands.lyrics = false;
    let cx = fx.ctx();
    pm.data_mut().fill(0);
    let hits = isl.render_bar_strip(&mut pm, &cx);
    assert!(!hits.iter().any(|h| h.act == Act::BarLyrics));
}

#[test]
fn leaving_bar_restores_centered_island_and_outquint_motion() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, 400.0, 40);
    isl.set_state(St::Dashboard, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, 400.0, 40);
    assert!(isl.bar_panel_anchor.is_some());

    // Switch back to Classic while a panel state is open: the rect must be centred again
    // and the tweens back on the 400 ms OutQuint contract.
    fx.cfg.appearance = crate::appearance::Appearance::Classic;
    isl.set_surf_size(crate::island::SURF_W as f32, crate::island::SURF_H as f32);
    let cx = fx.ctx();
    isl.retarget(&cx);
    assert!(isl.bar_panel_anchor.is_none());
    assert!((isl.w.w - SHELL_SPRING_W).abs() < 1e-6);
    assert!((isl.h.w - SHELL_SPRING_W).abs() < 1e-6);
    let (x, y, rw, _) = isl.rect();
    // Classic floats 5 px below the (margin-less) layer surface top edge.
    assert_eq!(y, 5.0, "classic rect keeps its 5 px float");
    assert!(
        (x + rw / 2.0 - crate::island::SURF_W as f32 / 2.0).abs() < 1.0,
        "classic island must be centred, x={x} w={rw}"
    );
}

#[test]
fn top_bar_custom_popovers_replace_the_dashboard_triggers() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let (idle_hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    let vol_cx = idle_hits
        .iter()
        .find(|h| h.act == Act::BarVolume)
        .map(|h| h.x + h.w / 2.0)
        .unwrap();

    // Volume opens a compact custom popover (slider + mute), not the Dashboard.
    isl.set_state(St::BarVolume, &fx.now);
    let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    assert!(
        hits.iter().any(|h| h.act == Act::Slider(1)),
        "volume slider missing"
    );
    assert!(
        hits.iter().any(|h| h.act == Act::Slider(0)),
        "brightness slider missing"
    );
    assert!(
        hits.iter().any(|h| h.act == Act::BarMute),
        "mute button missing"
    );
    assert!(!hits.iter().any(|h| h.act == Act::OpenDashboard));
    let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
    assert_eq!((rw, rh), (BAR_POP_W, BAR_VOLUME_H));
    assert!((ry - crate::appearance::BAR_GAP).abs() < 0.01);
    let sh_fx = crate::appearance::bar_shoulder(rw, rh).0;
    let room = ((w - rw) / 2.0).max(0.0);
    let margin = (8.0 + sh_fx).min(room).max(0.0);
    let want_x = (vol_cx - rw / 2.0).clamp(margin, (w - rw - margin).max(margin));
    assert!(
        (rx - want_x.round()).abs() < 0.6,
        "volume popover not anchored under icon"
    );
    // Opening the same popover from the brightness module anchors it under the sun icon.
    let bright_cx = idle_hits
        .iter()
        .find(|h| h.act == Act::BarBrightness)
        .map(|h| h.x + h.w / 2.0)
        .unwrap();
    isl.set_bar_controls_source(true);
    let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    assert!(hits.iter().any(|h| h.act == Act::Slider(0)));
    let (brx, _, brw, brh) = isl.bar_panel_rect_for(w);
    let bfx = crate::appearance::bar_shoulder(brw, brh).0;
    let broom = ((w - brw) / 2.0).max(0.0);
    let bmargin = (8.0 + bfx).min(broom).max(0.0);
    let bwant = (bright_cx - brw / 2.0).clamp(bmargin, (w - brw - bmargin).max(bmargin));
    assert!(
        (brx - bwant.round()).abs() < 0.6,
        "brightness popover should anchor under the sun module"
    );
    isl.set_bar_controls_source(false);

    // Battery has its own compact details popover.
    isl.set_state(St::BarBattery, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
    let (_, _, rw, rh) = isl.bar_panel_rect_for(w);
    assert_eq!((rw, rh), (BAR_POP_W, BAR_BATTERY_H));

    // Notifications list is compact and dismissible instead of the big island panel.
    isl.set_state(St::BarNotifs, &fx.now);
    let notes = vec![
        Notif {
            id: 1,
            app: "Chat".into(),
            summary: "Hello".into(),
            body: "A message".into(),
        },
        Notif {
            id: 2,
            app: "Mail".into(),
            summary: "Update".into(),
            body: "New mail".into(),
        },
    ];
    let base = fx.ctx();
    let cx = Ctx {
        notifs: &notes,
        ..base
    };
    let mut pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
    let mut hits = Vec::new();
    for _ in 0..40 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        pm.data_mut().fill(0);
        isl.resize_mask(w as u32, panel_h as u32);
        let mut ph = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
        let off = crate::appearance::BAR_H;
        for h in &mut ph {
            h.y += off;
        }
        hits = ph;
    }
    let (_, _, rw, rh) = isl.bar_panel_rect_for(w);
    assert_eq!(rw, BAR_NOTIF_W);
    assert!(rh < 220.0, "compact notification list too tall: {rh}");
    assert!(hits.iter().any(|h| h.act == Act::Dismiss(1)));
    assert!(hits.iter().any(|h| h.act == Act::Dismiss(2)));
    assert!(hits.iter().any(|h| h.act == Act::ClearAll));
    assert!(!hits.iter().any(|h| h.act == Act::OpenDashboard));
}

#[test]
fn top_bar_lyrics_animates_line_changes_like_the_island_pill() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    fx.cfg.islands.lyrics = true;
    fx.lyrics.has = true;
    fx.lyrics.line = "First line".into();
    let w = 1500.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    for _ in 0..40 {
        let cx = fx.ctx();
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        pm.data_mut().fill(0);
        let _ = isl.render_bar_strip(&mut pm, &cx);
    }
    assert!((isl.lyr_a.value() - 1.0).abs() < 1e-6);
    fx.lyrics.line = "Second line".into();
    let cx = fx.ctx();
    isl.retarget(&cx);
    assert_eq!(isl.lyr_prev, "First line");
    assert!(isl.lyr_y.value() < 0.01 && isl.lyr_a.value() < 0.01);
    isl.step(1.0 / 60.0);
    let y = isl.lyr_y.value();
    let a = isl.lyr_a.value();
    assert!(y > 0.0 && y < 1.0, "lyrics y tween not running: {y}");
    assert!(a > 0.0 && a < 1.0, "lyrics alpha tween not running: {a}");
    for _ in 0..30 {
        isl.step(1.0 / 60.0);
    }
    assert!(isl.lyr_y.done() && isl.lyr_a.done());
}

#[test]
fn top_bar_customization_toggles_modules_labels_and_height() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    fx.cfg.bar_height = 44.0;
    fx.cfg.bar_media = false;
    fx.cfg.bar_lyrics = false;
    fx.cfg.bar_volume = false;
    fx.cfg.bar_brightness = false;
    fx.cfg.bar_labels = false;
    fx.cfg.islands.lyrics = true;
    fx.lyrics.has = true;
    fx.lyrics.line = "A line".into();
    let w = 1500.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, 44.0);
    isl.set_state(St::Idle, &fx.now);
    let mut pm = Pixmap::new(w as u32, 44).unwrap();
    let cx = fx.ctx();
    let mut hits = Vec::new();
    for _ in 0..40 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        pm.data_mut().fill(0);
        hits = isl.render_bar_strip(&mut pm, &cx);
    }
    for gone in [
        Act::BarMedia,
        Act::BarLyrics,
        Act::BarVolume,
        Act::BarBrightness,
    ] {
        assert!(
            !hits.iter().any(|h| h.act == gone),
            "module {gone:?} should be hidden"
        );
    }
    assert!(hits.iter().any(|h| h.act == Act::BarCalendar));
    assert!(hits.iter().any(|h| h.act == Act::BarNotif));
    assert!(hits.iter().all(|h| (h.h - 44.0).abs() < 1e-4));
    // The taller background fills the configured height.
    assert_eq!(px(&pm, 10, 43)[3], 255);
}

#[test]
fn top_bar_popup_unfolds_downward_and_collapses_upward() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, panel_h, 40);
    isl.set_state(St::Dashboard, &fx.now);
    let cx = fx.ctx();
    isl.retarget(&cx);
    isl.step(1.0 / 60.0);
    let (rx, ry, rw, rh) = isl.bar_panel_rect_for(w);
    let mut pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
    isl.resize_mask(w as u32, panel_h as u32);
    pm.data_mut().fill(0);
    let _ = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
    let presence = isl.content_anim().0.clamp(0.0, 1.0);
    let reveal_bottom = ry + rh * presence;
    assert!(
        presence > 0.05 && presence < 0.9,
        "mid-unfold presence={presence}"
    );
    // The top of the notch is already visible while the lower panel is still clipped away.
    assert!(
        px(&pm, (rx + rw / 2.0) as u32, (ry + 2.0) as u32)[3] > 0,
        "top of unfolding notch should be visible"
    );
    assert_eq!(
        px(&pm, (rx + rw / 2.0) as u32, (ry + rh - 2.0) as u32)[3],
        0,
        "bottom should still be clipped during unfold"
    );
    assert!(reveal_bottom < ry + rh);
    // Settle: full panel visible.
    for _ in 0..20 {
        isl.step(1.0 / 60.0);
    }
    pm.data_mut().fill(0);
    let _ = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
    assert_eq!(
        px(&pm, (rx + rw / 2.0) as u32, (ry + rh - 2.0) as u32)[3],
        255,
        "settled panel should reach its bottom"
    );
    // Close: after a couple of frames the panel has started collapsing upward (bottom gone).
    isl.set_state(St::Idle, &fx.now);
    let cx = fx.ctx();
    isl.retarget(&cx);
    for _ in 0..4 {
        isl.step(1.0 / 60.0);
    }
    pm.data_mut().fill(0);
    let _ = isl.render_bar_panel(&mut pm, &cx, w, panel_h);
    assert_eq!(
        px(&pm, (rx + rw / 2.0) as u32, (ry + rh - 2.0) as u32)[3],
        0,
        "closing panel bottom should clip away"
    );
    assert_eq!(
        px(&pm, (rx + rw / 2.0) as u32, (ry + 2.0) as u32)[3],
        255,
        "closing collapse must clip the notch upward without fading it out"
    );
}

#[test]
fn top_bar_workspace_switch_animates_the_active_pill() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    let cx1 = fx.ctx();
    isl.retarget(&cx1);
    isl.step(1.0 / 60.0);
    assert_eq!(isl.bar_ws_active, 1);
    assert!(isl.bar_ws_switch.done());
    pm.data_mut().fill(0);
    let _ = isl.render_bar_strip(&mut pm, &cx1);

    // Switching workspace starts the 260 ms slide/morph of the active indicator.
    let cx2 = Ctx {
        ws_active: 2,
        ..fx.ctx()
    };
    isl.retarget(&cx2);
    assert_eq!(isl.bar_ws_prev, 1);
    assert_eq!(isl.bar_ws_active, 2);
    assert!(!isl.bar_ws_switch.done());
    isl.step(1.0 / 60.0);
    assert!(isl.animating(), "workspace switch must drive redraws");
    let mid = isl.bar_ws_switch.value();
    assert!(mid > 0.0 && mid < 1.0, "workspace tween not running: {mid}");
    // The intermediate indicator is wider than either pill while it stretches between them.
    pm.data_mut().fill(0);
    let hits = isl.render_bar_strip(&mut pm, &cx2);
    let x1 = hits
        .iter()
        .find(|h| h.act == Act::BarWorkspace(1))
        .map(|h| h.x + h.w / 2.0)
        .unwrap();
    let x2 = hits
        .iter()
        .find(|h| h.act == Act::BarWorkspace(2))
        .map(|h| h.x + h.w / 2.0)
        .unwrap();
    // Somewhere between the two labels there is the accent indicator at this mid frame.
    let accent = cx2.theme.c[5];
    let mut found = false;
    for x in (x1.min(x2) as u32)..(x1.max(x2) as u32) {
        let p = px(&pm, x, rect_cy(crate::appearance::BAR_H));
        if p[3] > 0 && (p[0] as i32 - accent[0] as i32).abs() < 80 && p[0] != p[1] {
            found = true;
        }
    }
    assert!(
        found,
        "mid-switch accent pill should be between the workspace labels"
    );
    for _ in 0..24 {
        isl.step(1.0 / 60.0);
    }
    assert!(isl.bar_ws_switch.done());
}

#[test]
fn top_bar_collapse_dissolves_content_and_keeps_the_module_lit() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let panel_h = 300.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let (hits, _, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    let vol = hits
        .iter()
        .find(|h| h.act == Act::BarVolume)
        .cloned()
        .expect("volume module");
    let probe = (
        vol.x as u32 + 4,
        (crate::appearance::BAR_H / 2.0 - 9.0) as u32,
    );

    // Open the volume popover and let it settle: its bar module is lit.
    isl.set_state(St::BarVolume, &fx.now);
    let (_, bar_open, _) = bar_frames(&mut isl, &fx, w, panel_h, 40);
    let lit = px(&bar_open, probe.0, probe.1);

    // Collapse: the shell retracts, the content dissolves/settles toward the bar edge and
    // the module stays lit while the panel is still on screen.
    isl.set_state(St::Idle, &fx.now);
    let cx = fx.ctx();
    let mut bar_pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    let mut panel_pm = Pixmap::new(w as u32, panel_h as u32).unwrap();
    let mut mid_alpha = 0.0;
    for i in 0..4 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
        if i == 3 {
            mid_alpha = isl.outgoing_anim().0;
        }
        bar_pm.data_mut().fill(0);
        isl.resize_mask(w as u32, panel_h as u32);
        panel_pm.data_mut().fill(0);
        let _ = isl.render_bar_strip(&mut bar_pm, &cx);
        let _ = isl.render_bar_panel(&mut panel_pm, &cx, w, panel_h);
    }
    assert!(
        (0.05..0.95).contains(&mid_alpha),
        "collapse should have moved by frame 4: {mid_alpha}"
    );
    let (a_out, s_out) = isl.outgoing_anim();
    assert!((a_out - mid_alpha).abs() < 1e-4);
    assert!(
        s_out >= 0.965 && s_out < 1.0,
        "collapse content should settle toward the bar: scale={s_out}"
    );
    assert_eq!(
        px(&bar_pm, probe.0, probe.1),
        lit,
        "the bar module must stay lit while its popover collapses"
    );
    // The shell is still visible at the top of the panel at this point.
    let (rx, ry, rw, _) = isl.bar_panel_rect_for(w);
    assert!(px(&panel_pm, (rx + rw / 2.0) as u32, (ry + 2.0) as u32)[3] > 0);

    // Re-opening mid-collapse resumes from the currently drawn opacity/scale (no pop).
    let mid_scale = s_out;
    isl.set_state(St::BarVolume, &fx.now);
    let (a_in, s_in) = isl.content_anim();
    assert!(
        (a_in - mid_alpha).abs() < 1e-3,
        "re-open alpha should resume from the collapse: {a_in} vs {mid_alpha}"
    );
    assert!(
        (s_in - mid_scale).abs() < 1e-3,
        "re-open scale should resume from the collapse: {s_in} vs {mid_scale}"
    );

    // Finish closing: the module highlight returns to its resting state.
    isl.set_state(St::Idle, &fx.now);
    let (_, bar_closed, _) = bar_frames(&mut isl, &fx, w, panel_h, 20);
    assert!(!isl.bar_panel_visible());
    assert_ne!(
        px(&bar_closed, probe.0, probe.1),
        lit,
        "the module highlight should clear once the popover is gone"
    );
}

#[test]
fn appearance_switches_morph_the_shell_between_non_bar_presets() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Classic);
    let mut isl = Island::new();
    isl.state = St::Idle;
    isl.prev_state = St::Idle;
    let cx = fx.ctx();
    isl.retarget(&cx);
    let (w, h, r) = isl.target_cache.unwrap();
    isl.w.jump(w);
    isl.h.jump(h);
    isl.r.jump(r);
    isl.trans = MORPH;
    assert_eq!(isl.rect().1, 5.0);
    assert_eq!(isl.preset_look(), (1.0, 0.0));

    // Classic -> Curved Notch morphs in place over 400 ms OutQuint: the float eases out,
    // the top corners flatten and the shoulders flare in.
    fx.cfg.appearance = crate::appearance::Appearance::CurvedNotch;
    isl.set_appearance_look(crate::appearance::Appearance::CurvedNotch, true);
    isl.invalidate_target();
    let cx = fx.ctx();
    isl.retarget(&cx);
    assert!(isl.animating() && isl.morphing());
    assert_eq!(isl.preset_look(), (1.0, 0.0));
    for _ in 0..6 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
    }
    let (classic, curved) = isl.preset_look();
    assert!(
        classic > 0.0 && classic < 1.0,
        "classic weight mid-morph: {classic}"
    );
    assert!(
        curved > 0.0 && curved < 1.0,
        "curved weight mid-morph: {curved}"
    );
    let y = isl.rect().1;
    assert!(y > 0.0 && y < 5.0, "float offset eases out: {y}");
    assert!(isl.appearance_flare(140.0, 40.0) > 0.0);
    assert!(isl.animating(), "appearance morph must drive redraws");
    for _ in 0..30 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
    }
    assert!(
        !isl.animating(),
        "appearance morph should settle within ~400 ms"
    );
    assert_eq!(isl.preset_look(), (0.0, 1.0));
    assert_eq!(isl.rect().1, 0.0);
    let full = crate::appearance::shoulder(140.0, 40.0).0;
    assert!((isl.appearance_flare(140.0, 40.0) - full).abs() < 1e-4);
    let _ = w;
    let _ = h;
    let _ = r;
}

#[test]
fn bar_to_floating_morphs_the_strip_and_can_be_interrupted() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Bar);
    let w = 1400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.set_state(St::Idle, &fx.now);
    let _ = bar_frames(&mut isl, &fx, w, 300.0, 40);
    assert_eq!(isl.bar_floating(), 0.0);

    // Switching Bar -> Floating starts the 400 ms OutQuint style morph instead of snapping.
    fx.cfg.appearance = crate::appearance::Appearance::Floating;
    isl.set_appearance_look(crate::appearance::Appearance::Floating, true);
    let cx = fx.ctx();
    isl.retarget(&cx);
    isl.step(1.0 / 60.0);
    let mid = isl.bar_floating();
    assert!(mid > 0.0 && mid < 1.0, "morph should be in flight: {mid}");
    assert!(isl.animating() && isl.morphing());
    let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    pm.data_mut().fill(0);
    let _ = isl.render_bar_strip(&mut pm, &cx);

    // Reversing mid-flight resumes from the current blend (no pop) and runs back to 0.
    fx.cfg.appearance = crate::appearance::Appearance::Bar;
    isl.set_appearance_look(crate::appearance::Appearance::Bar, true);
    assert!((isl.bar_floating() - mid).abs() < 1e-4);
    let cx = fx.ctx();
    isl.retarget(&cx);
    isl.step(1.0 / 60.0);
    let back = isl.bar_floating();
    assert!(back < mid && back > 0.0, "reverse should move back: {back}");
    for _ in 0..30 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
    }
    assert_eq!(isl.bar_floating(), 0.0);
    assert!(isl.floating_t.done());
    assert!(!isl.animating());
}

#[test]
fn top_bar_appearance_switch_reveals_the_incoming_surface() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut fx = Fx::new(crate::appearance::Appearance::Classic);
    let w = 1400.0f32;
    let mut isl = Island::new();
    isl.set_surf_size(w, crate::appearance::BAR_H);
    isl.state = St::Idle;
    isl.prev_state = St::Idle;

    // Entering Top Bar: the strip unfolds downward from the screen's top edge.
    fx.cfg.appearance = crate::appearance::Appearance::Bar;
    isl.set_appearance_look(crate::appearance::Appearance::Bar, false);
    isl.start_preset_reveal();
    let cx = fx.ctx();
    isl.retarget(&cx);
    isl.step(1.0 / 60.0);
    let mut pm = Pixmap::new(w as u32, crate::appearance::BAR_H as u32).unwrap();
    pm.data_mut().fill(0);
    let _ = isl.render_bar_strip(&mut pm, &cx);
    assert!(
        px(&pm, (w / 2.0) as u32, 0)[3] > 0,
        "top of the unfolding bar should be visible"
    );
    assert_eq!(
        px(&pm, (w / 2.0) as u32, crate::appearance::BAR_H as u32 - 1)[3],
        0,
        "bottom of the bar is still clipped during unfold"
    );
    for _ in 0..20 {
        isl.retarget(&cx);
        isl.step(1.0 / 60.0);
    }
    pm.data_mut().fill(0);
    let _ = isl.render_bar_strip(&mut pm, &cx);
    assert_eq!(
        px(&pm, (w / 2.0) as u32, 0)[3],
        255,
        "settled bar fills the surface"
    );
    assert!(!isl.animating());

    // Leaving Top Bar: the incoming island unfolds downward from the top edge.
    let mut isl2 = Island::new();
    isl2.set_surf_size(SURF_W as f32, SURF_H as f32);
    isl2.state = St::Idle;
    isl2.prev_state = St::Idle;
    fx.cfg.appearance = crate::appearance::Appearance::Classic;
    isl2.set_appearance_look(crate::appearance::Appearance::Classic, false);
    isl2.start_preset_reveal();
    let cx = fx.ctx();
    isl2.retarget(&cx);
    let (w2, h2, r2) = isl2.target_cache.unwrap();
    isl2.w.jump(w2);
    isl2.h.jump(h2);
    isl2.r.jump(r2);
    isl2.trans = MORPH;
    for _ in 0..2 {
        isl2.retarget(&cx);
        isl2.step(1.0 / 60.0);
    }
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    let _ = isl2.render(&mut pm, &cx);
    let (ax, ay, aw, ah) = isl2.rect();
    assert!(
        px(&pm, (ax + aw / 2.0) as u32, (ay + 3.0) as u32)[3] > 0,
        "island top is revealed first"
    );
    assert_eq!(
        px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
        0,
        "island bottom is still hidden mid-reveal"
    );
    for _ in 0..20 {
        isl2.retarget(&cx);
        isl2.step(1.0 / 60.0);
    }
    pm.data_mut().fill(0);
    let _ = isl2.render(&mut pm, &cx);
    assert_eq!(
        px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
        255,
        "settled island is fully visible"
    );
    assert!(!isl2.animating());
}

#[test]
fn top_bar_appearance_switch_retracts_the_outgoing_appearance_upward() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Classic);
    let mut isl = Island::new();
    isl.state = St::Idle;
    isl.prev_state = St::Idle;
    let cx = fx.ctx();
    isl.retarget(&cx);
    let (w, h, r) = isl.target_cache.unwrap();
    isl.w.jump(w);
    isl.h.jump(h);
    isl.r.jump(r);
    isl.trans = MORPH;

    // Retracting into the top edge: the body is clipped away bottom-up with a soft edge.
    isl.start_preset_exit();
    assert!(isl.animating(), "the retract must drive redraws");
    for _ in 0..2 {
        isl.step(1.0 / 60.0);
    }
    let mut pm = Pixmap::new(SURF_W, SURF_H).unwrap();
    let _ = isl.render(&mut pm, &cx);
    let (ax, ay, aw, ah) = isl.rect();
    assert!(
        px(&pm, (ax + aw / 2.0) as u32, (ay + 2.0) as u32)[3] > 0,
        "top of the island stays visible while retracting"
    );
    assert_eq!(
        px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
        0,
        "bottom of the island retracts into the top edge"
    );
    for _ in 0..12 {
        isl.step(1.0 / 60.0);
    }
    assert!(isl.preset_exit.done());
    pm.data_mut().fill(0);
    let _ = isl.render(&mut pm, &cx);
    assert_eq!(
        px(&pm, (ax + aw / 2.0) as u32, (ay + 2.0) as u32)[3],
        0,
        "fully retracted appearance is invisible before the swap"
    );
    // Cancelling the retract restores the full appearance immediately.
    isl.cancel_preset_exit();
    pm.data_mut().fill(0);
    let _ = isl.render(&mut pm, &cx);
    assert_eq!(
        px(&pm, (ax + aw / 2.0) as u32, (ay + ah - 2.0) as u32)[3],
        255
    );
    assert!(isl.preset_exit.done());
}

#[test]
fn notch_morph_grows_from_centre_to_full_bar() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let mut isl = Island::new();
    isl.set_surf_size(800.0, 36.0);
    let frame = |isl: &Island| {
        let mut pm = Pixmap::new(800, 36).unwrap();
        pm.data_mut().fill(255);
        isl.draw_notch_morph(&mut pm, 36.0);
        pm
    };
    isl.start_notch_morph(true);
    let pm = frame(&isl);
    assert_eq!(px(&pm, 400, 10)[3], 255);
    assert_eq!(px(&pm, 20, 10)[3], 0);
    for _ in 0..40 {
        isl.step(1.0 / 60.0);
    }
    assert_eq!(px(&frame(&isl), 20, 10)[3], 255);
}

#[test]
fn floating_bar_popups_are_detached_and_clamped() {
    let _g = crate::gfx::lock_render();
    crate::gfx::set_gscale(1.0);
    let fx = Fx::new(crate::appearance::Appearance::Floating);
    let surf_w = 1400.0f32;
    let bar_h = 40.0f32;
    let m = crate::appearance::floating_margin(bar_h);
    let gap = crate::appearance::BAR_GAP + crate::appearance::FLOAT_POPUP_GAP;
    let make = |state: St, fx: &Fx| {
        let mut isl = Island::new();
        isl.set_surf_size(surf_w, bar_h);
        isl.set_appearance_look(crate::appearance::Appearance::Floating, false);
        isl.set_state(state, &fx.now);
        let cx = fx.ctx();
        isl.retarget(&cx);
        for _ in 0..30 {
            isl.step(1.0 / 60.0);
        }
        isl
    };

    let start = make(St::AppLauncher, &fx);
    let (x, y, _, _) = start.bar_panel_rect_for(surf_w);
    assert!((x - m).abs() < 0.6, "start menu left edge: {x} vs {m}");
    assert!((y - gap).abs() < 0.6, "start menu y: {y} vs {gap}");

    let settings = make(St::Settings, &fx);
    let (x, y, w, _) = settings.bar_panel_rect_for(surf_w);
    assert!(
        ((x + w) - (surf_w - m)).abs() < 0.6,
        "settings right edge: {} vs {}",
        x + w,
        surf_w - m
    );
    assert!((y - gap).abs() < 0.6);

    for state in [
        St::Dashboard,
        St::Settings,
        St::AppLauncher,
        St::OmniCalendar,
        St::MusicExpanded,
        St::Updates,
        St::TimerSetup,
        St::BarVolume,
        St::BarBattery,
        St::BarNotifs,
    ] {
        let isl = make(state, &fx);
        let (x, y, w, h) = isl.bar_panel_rect_for(surf_w);
        assert!((y - gap).abs() < 0.6, "{state:?} y: {y} vs {gap}");
        assert!(x >= m - 0.6, "{state:?} crosses left limit: {x} < {m}");
        assert!(
            x + w <= surf_w - m + 0.6,
            "{state:?} crosses right limit: {} > {}",
            x + w,
            surf_w - m
        );
        assert!(
            isl.bar_panel_target_bottom() >= y + h - 0.6,
            "{state:?} target bottom {} < panel bottom {}",
            isl.bar_panel_target_bottom(),
            y + h
        );
    }
}

fn rect_cy(h: f32) -> u32 {
    (h / 2.0) as u32
}
