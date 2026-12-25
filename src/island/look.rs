use super::*;

impl Island {
    /// Switch the appearance presentation. `animate` morphs the non-bar presets' shell in place
    /// (Classic's rounded floating pill -> attached notch -> flared curved notch); transitions
    /// involving the Top Bar snap the look and use `start_preset_reveal` on the new surface.
    pub fn set_appearance_look(&mut self, preset: appearance::Appearance, animate: bool) {
        let to = appearance::look_weights(preset);
        let floating_to = if preset.is_floating() { 1.0 } else { 0.0 };
        if animate {
            let from = self.preset_look();
            if (from.0 - to.0).abs() > 1e-4 || (from.1 - to.1).abs() > 1e-4 {
                self.preset_from = from;
                self.preset_to = to;
                self.preset_t.dur = PRESET_MORPH;
                self.preset_t.ease = out_quint;
                self.preset_t.restart(0.0, 1.0);
            }
            self.floating_t.dur = PRESET_MORPH;
            self.floating_t.ease = out_quint;
            self.floating_t.set(floating_to);
        } else {
            self.preset_from = to;
            self.preset_to = to;
            self.preset_t.jump(1.0);
            self.floating_t.jump(floating_to);
        }
    }

    /// Begin the enter/leave Top Bar reveal on the incoming surface.
    #[allow(dead_code)]
    pub fn start_preset_reveal(&mut self) {
        self.preset_exit.jump(0.0);
        self.preset_in.dur = PRESET_REVEAL;
        self.preset_in.ease = out_cubic;
        self.preset_in.restart(0.0, 1.0);
    }

    /// Retract the current appearance into the top edge before a Top Bar geometry swap.
    #[allow(dead_code)]
    pub fn start_preset_exit(&mut self) {
        self.preset_exit.dur = PRESET_EXIT;
        self.preset_exit.ease = out_quad;
        self.preset_exit.restart(0.0, 1.0);
    }





    /// Clip the finished bar strip to the in-between silhouette, blending from notch black.
    pub(super) fn draw_notch_morph(&self, pm: &mut Pixmap, bar_h: f32) {
        let t = self.notch_t.value().clamp(0.0, 1.0);
        if t >= 0.999 {
            return;
        }
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let (nw, nh, nr) = self.notch_rest;
        let w = mix(nw, self.surf_w);
        let h = mix(nh.min(bar_h), bar_h);
        let Some(mut mask) = Mask::new(pm.width(), pm.height()) else {
            return;
        };
        let x = (self.surf_w - w) / 2.0;
        if let Some(p) =
            appearance::morph_clip_path(x, 0.0, w, h, mix(nr, 0.0), 0.0, 1.0 - t)
        {
            mask.fill_path(&p, FillRule::Winding, true, tf());
        }
        // bar content arrives in the second part of the stretch
        let c = ((t - 0.2) / 0.6).clamp(0.0, 1.0);
        let [br, bg, bb] = appearance::NOTCH_BG;
        let notch = [br, bg, bb, 255];
        for (px, m) in pm.data_mut().chunks_exact_mut(4).zip(mask.data()) {
            let m = *m as f32 / 255.0;
            for i in 0..4 {
                let v = notch[i] as f32 * (1.0 - c) + px[i] as f32 * c;
                px[i] = (v * m).round() as u8;
            }
        }
    }

    /// Abort a pending retract (the appearance switch was redirected or reverted).
    pub fn cancel_preset_exit(&mut self) {
        self.preset_exit.jump(0.0);
    }

    /// True once the outgoing appearance has fully retracted (its last frame is transparent).
    pub fn preset_exit_done(&self) -> bool {
        self.preset_exit.done()
    }

    /// Current `(classic, curved)` presentation blend.
    pub fn preset_look(&self) -> (f32, f32) {
        let t = self.preset_t.value();
        (
            self.preset_from.0 + (self.preset_to.0 - self.preset_from.0) * t,
            self.preset_from.1 + (self.preset_to.1 - self.preset_from.1) * t,
        )
    }

    /// Current top-corner flare (Curved Notch shoulder) for mask/damage/input boxes.
    pub fn appearance_flare(&self, w: f32, h: f32) -> f32 {
        let (_, curved) = self.preset_look();
        crate::appearance::shoulder(w, h).0 * curved.clamp(0.0, 1.0)
    }
}
