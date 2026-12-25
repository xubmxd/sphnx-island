use crate::*;
use super::overlay::*;
use super::surfaces::*;

mod frame_tests {
    use super::{copy_swizzled, frame_ready};

    #[test]
    fn shm_copy_swaps_red_and_blue_only() {
        // tiny-skia RGBA -> wl_shm Argb8888 little endian: bytes B G R A
        let src = [10u8, 20, 30, 255, 1, 2, 3, 4];
        let mut dst = [0u8; 8];
        copy_swizzled(&mut dst, &src);
        assert_eq!(dst, [30, 20, 10, 255, 3, 2, 1, 4]);
    }

    /// One `pump_frame` call: a draw always requests the next frame callback.
    fn pump(got_callback: bool, frame_pending: bool, dirty: bool, busy: bool) -> (bool, bool) {
        if frame_ready(got_callback, frame_pending, dirty, busy) {
            (true, true)
        } else {
            (false, frame_pending)
        }
    }

    #[test]
    fn a_bus_event_cannot_paint_twice_in_one_frame_period() {
        // Callback still outstanding: the request only marks the frame dirty.
        assert!(!frame_ready(true, true, true, false));
        // Callback delivered: the request draws.
        assert!(frame_ready(true, false, true, false));
    }

    #[test]
    fn animations_keep_drawing_without_new_events() {
        assert!(
            frame_ready(true, false, false, true),
            "busy island must draw"
        );
        assert!(
            !frame_ready(true, false, false, false),
            "idle island stays asleep"
        );
    }

    #[test]
    fn startup_draws_before_the_first_callback() {
        assert!(frame_ready(false, true, true, false));
    }

    #[test]
    fn release_first_does_not_stall_the_loop() {
        // Regression: the release used to be the only pump. When it arrived before the frame
        // callback it stood down (callback still pending) and the callback then neither drew nor
        // asked for another one, so every morph froze until an unrelated event woke the app.
        let got = true;
        let (drew, pending) = pump(got, true, true, true); // release, callback outstanding
        assert!(!drew);
        assert!(pending);
        let (drew, _) = pump(got, false, true, true); // frame callback, buffer free
        assert!(drew, "the callback must draw the next frame itself");
    }

    #[test]
    fn callback_first_does_not_draw_twice() {
        let got = true;
        let (drew, pending) = pump(got, false, true, true); // frame callback
        assert!(drew);
        let (drew, _) = pump(got, pending, true, true); // late release in the same period
        assert!(!drew);
    }
    #[test]
    fn keybind_capture_strips_xk_prefix_and_ignores_modifiers() {
        use smithay_client_toolkit::seat::keyboard::{Keysym, Modifiers};
        let mut m = Modifiers::default();
        m.logo = true;
        assert_eq!(
            super::App::combo_for_key(Keysym::e, &m),
            Some("SUPER + E".to_string())
        );
        assert_eq!(super::App::combo_for_key(Keysym::Super_L, &m), None);
        assert_eq!(super::App::combo_for_key(Keysym::Control_L, &m), None);
        assert_eq!(
            super::App::combo_for_key(Keysym::Return, &m),
            Some("SUPER + RETURN".to_string())
        );
    }

    #[test]
    fn overlay_height_covers_snapshot_content_below_the_island() {
        let mut tall = tiny_skia::Pixmap::new(40, 100).unwrap();
        tall.data_mut().fill(0);
        // A bubble/tray popup painted well below the resting pill on the snapshot.
        let i = (78 * 40 * 4) as usize;
        tall.data_mut()[i..i + 4].copy_from_slice(&[10, 20, 30, 255]);
        let mut empty = tiny_skia::Pixmap::new(40, 20).unwrap();
        empty.data_mut().fill(0);
        let h = super::overlay_height(
            (0.0, 5.0, 140.0, 40.0),
            (600.0, 0.0, 140.0, 36.0),
            &tall,
            &empty,
            1.0,
        );
        assert_eq!(h, 79.0, "overlay height must include snapshot content below both shells");
        assert_eq!(super::alpha_bottom(&empty), 0);
        let tiny = tiny_skia::Pixmap::new(4, 4).unwrap();
        assert_eq!(
            super::overlay_height(
                (0.0, 0.0, 10.0, 5.0),
                (0.0, 0.0, 10.0, 6.0),
                &tiny,
                &empty,
                1.0
            ),
            24.0,
            "overlay height keeps its minimum for empty tiny surfaces"
        );
        // Fractional scale: pixel-row content is converted back to logical rows.
        let h = super::overlay_height(
            (0.0, 5.0, 140.0, 25.0),
            (0.0, 0.0, 140.0, 20.0),
            &tall,
            &empty,
            2.0,
        );
        assert_eq!(h, 40.0, "79 px at 2x is 39.5 logical rows, rounded up");
    }

    #[test]
    fn overlay_shell_interpolates_geometry_and_tab_scale() {
        use crate::appearance::{Appearance, ShellShape};
        let floating = ShellShape::floating(1400.0, 36.0, 180.0, 1.0).unwrap();
        let classic = ShellShape::island(Appearance::Classic, (630.0, 5.0, 140.0, 40.0), 20.0);
        let classic_w = classic.right - classic.left;
        let mut prev_w = floating.right - floating.left;
        for step in 1..=20 {
            let q = step as f32 / 20.0;
            let s = super::overlay_shape(floating, classic, q);
            let w = s.right - s.left;
            assert!(w <= prev_w + 0.01, "q={q}: shrinking width must not grow");
            assert!(w >= classic_w - 0.01, "q={q}: narrowed past the target pill");
            assert!((s.center - classic.center).abs() < 0.01);
            prev_w = w;
        }
        // Shrinking away, the tab is gone right after the first frame.
        assert!(super::overlay_shape(floating, classic, 0.0).has_tab());
        assert!(!super::overlay_shape(floating, classic, 0.02).has_tab());

        let mut prev_w = classic.right - classic.left;
        for step in 1..=20 {
            let q = step as f32 / 20.0;
            let s = super::overlay_shape(classic, floating, q);
            let w = s.right - s.left;
            assert!(w >= prev_w - 0.01, "q={q}: growing width must not shrink");
            assert!((s.center - floating.center).abs() < 0.01);
            if q < 0.75 {
                assert!(!s.has_tab(), "q={q}: floating tab appeared before full width");
            }
            prev_w = w;
        }
        assert!(super::overlay_shape(classic, floating, 1.0).has_tab());
        assert_eq!(super::overlay_shape(classic, floating, 0.0).left, classic.left);
        assert_eq!(super::overlay_shape(classic, floating, 1.0).right, floating.right);
    }

    #[test]
    fn overlay_content_alpha_dissolves_old_before_revealing_new() {
        assert_eq!(super::overlay_content_alpha(0.0), (1.0, 0.0));
        let (old, new) = super::overlay_content_alpha(0.20);
        assert_eq!(old, 0.0, "outgoing content is gone by the end of the fast shell start");
        assert!(new > 0.0 && new < 0.1, "incoming content only just starts at q=0.20: {new}");
        let (old, new) = super::overlay_content_alpha(0.70);
        assert_eq!(old, 0.0);
        assert_eq!(new, 1.0, "incoming content is fully opaque once the shell settles");
        assert_eq!(super::overlay_content_alpha(1.0), (0.0, 1.0));
        let mut prev_old = 1.0;
        let mut prev_new = 0.0;
        for step in 0..=100 {
            let q = step as f32 / 100.0;
            let (old, new) = super::overlay_content_alpha(q);
            assert!(old <= prev_old + 1e-6, "old alpha must be monotonic at q={q}");
            assert!(new >= prev_new - 1e-6, "new alpha must be monotonic at q={q}");
            assert!(old + new <= 1.36, "old and new must not overlap in full: q={q}");
            prev_old = old;
            prev_new = new;
        }
    }

    #[test]
    fn panel_configure_lifecycle_never_keeps_a_stale_viewport_destination() {
        // Hidden 1 px configure after a tall overlay: the size changed and the destination moves.
        let (changed, size, dest) = super::panel_size_apply((1536.0, 45.0), 1536.0, 1.0);
        assert!(changed);
        assert_eq!(size, (1536.0, 1.0));
        assert_eq!(dest, (1536, 1));
        // Same-size configure (e.g. the tracked height was already forced to 1): no realloc is
        // needed, but the destination must still be corrected so the next overlay size request
        // differs from the geometry Hyprland derives from a buffer-only commit.
        let (changed, size, dest) = super::panel_size_apply((1536.0, 1.0), 1536.0, 1.0);
        assert!(!changed);
        assert_eq!(size, (1536.0, 1.0));
        assert_eq!(dest, (1536, 1));
        // A matching 45 px overlay configure at 1.25 scale maps to the 57 px overlay canvas;
        // stale 1 px / previous-size configures must be rejected.
        assert_eq!(super::panel_pixel_size(1536, 45, 1.25), (1920, 57));
        assert!(super::overlay_configure_matches(1536, 45, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(1536, 1, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(1536, 44, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(0, 45, (1920, 57), 1.25));
        assert!(!super::overlay_configure_matches(1536, 45, (1920, 57), 1.0));
        assert!(super::overlay_configure_matches(1400, 45, (1400, 45), 1.0));
    }

    #[test]
    fn search_word_jumps_handle_spaces_and_unicode() {
        assert_eq!(super::App::prev_word("hello world", 11), 6);
        assert_eq!(super::App::prev_word("hello   ", 8), 0);
        assert_eq!(super::App::prev_word("", 0), 0);
        assert_eq!(super::App::next_word("hello world", 0), 6);
        assert_eq!(super::App::next_word("hello   world", 5), 13);
        assert_eq!(super::App::prev_word("héllo wörld", 11), 6);
    }
}
