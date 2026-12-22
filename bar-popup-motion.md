# Top Bar popup motion — guidance

The Top Bar dropdown is a **tab attached to the bar**, not a floating card: it unfolds out of the
bar's bottom edge and retracts back into it. Every motion decision below serves that image — a
damped, slightly weighted roll-out and a crisp, decisive retract with a soft landing. No springs,
no overshoot, no bounce.

Classic/Notch keep the 400 ms OutQuint island morph untouched. The bar strip surface never moves;
only the panel surface (and its clip mask) animates.

## Appear (resting → dropdown)

| Property | Value |
|---|---|
| Duration | `BAR_MORPH` = 0.24 s |
| Easing | `out_cubic` |
| Shell | full-width at the target rect immediately, height unfolds downward from the bar join (`reveal_h = ah * presence`, `presence = content_anim().0`) |
| Background alpha | `presence` (fades in with the shell) |
| Content alpha | `presence` |
| Content scale | `0.94 → 1.0`, pivot = **bar join** (top centre of the panel), so content grows down out of the bar instead of popping in place |
| Leading edge | 20 px vertical feather into the panel colour while `reveal_h < ah` (`draw_edge_feather`) so the moving bottom edge dissolves the first rows instead of cutting glyphs |
| Bar module | highlighted for the whole opening transition |

Why: the user clicked a module in the bar, so the feedback starts at the bar edge and travels
downward. `out_cubic` moves ~23 % in the first 60 Hz frame (instant response) and spends the rest
of the 240 ms settling, which reads as deliberate rather than abrupt.

## Collapse (dropdown → resting)

| Property | Value |
|---|---|
| Duration | `BAR_CLOSE` = 0.20 s (faster than opening) |
| Easing | `out_quad` |
| Shell | height retracts upward into the bar (`presence = 1 - e`); the shell stays **fully opaque** (`bg_a = 1.0`) so it reads as sliding back into the bar, not fading away |
| Content alpha | equals the shell's remaining height fraction (`outgoing_anim().0 = out_a0 * presence`) |
| Content scale | `1.0 → 0.965`, pivot = **bar join**, so the content recedes/settles up into the bar |
| Leading edge | same 20 px feather as opening — the moving bottom edge dissolves whatever content is left |
| Bar module | stays highlighted until the shell finishes retracting |
| Interruption | re-opening mid-collapse resumes from the drawn alpha/scale (`set_state` handover), continuous in shape, opacity and scale |

Why each choice:

- **`out_quad`, not `in_out_cubic`.** A symmetric ease-in-out has ~2 % movement in the first
  frame and then whips through the middle (the old 200 ms collapse held still for ~40 ms and then
  jumped). A pure `out_cubic` on close is the opposite problem: it loses over half its height
  almost immediately and reads as a snap. `out_quad` moves ~16 % on the first frame and still
  decelerates into the bar (the final 25 % of the duration covers ~6 % of the distance).
- **Dissolve the content with the shell, never clip it at full opacity.** An opaque content slice
  guillotining text rows with rounded corners underneath is what reads as cheap. Alpha tied to the
  shell height plus the 20 px feather makes the bottom edge look like it sweeps content away.
- **Keep the shell opaque, don't fade the whole panel.** A fade-out hides the attached-tab
  identity. The black shape must visibly retract into the bar; only the pixels inside it dissolve.
- **Scale toward the bar join (0.965), not the centre.** Scaling about the centre expands the
  wrong way; about the top edge the content looks pulled back into the notch.
- **Keep the module lit until the end.** Turning the active module wash off on frame 0 while the
  panel still takes 200 ms to leave splits the gesture into two disconnected events.

## Panel → panel switch (unchanged)

`BAR_SWITCH` = 0.30 s `out_quint`: `bar_anchor_x` glides between module centres, `w/h/r` tween
with the same curve, contents slide 12 px / 18 px on the shared axis and cross-fade, shell stays
opaque at full height. Do not route switches through the collapse or open path.

## Rules / anti-patterns

- No springs, overshoot or bounce in the bar popup. No new timings outside `BAR_MORPH` /
  `BAR_CLOSE` / `BAR_SWITCH`.
- Never animate the bar strip or its modules' geometry; only the panel surface.
- Never jump `bar_panel_anchor` on a panel-to-panel change (only resting → open snaps to the module).
- Do not fade the shell background on close, and do not force content to full opacity during the
  collapse.
- Do not use a symmetric ease-in-out for the collapse; do not use `out_cubic`/`out_quint` there.
- Keep the edge feather conditional on `reveal_h < ah` so a settled panel is never darkened at the
  bottom.
- Any reversal must stay continuous: the handover values come from `outgoing_anim()` /
  `content_anim()`, never from constants.

## Where it lives

- `src/island.rs`: `BAR_MORPH` / `BAR_CLOSE` / `BAR_SWITCH`, `morph_dur()`, `morph_ease()`,
  `outgoing_anim()` (bar-closing branch), `draw_outgoing` / `draw_incoming` (bar-join pivot),
  `render_bar_panel` (presence, opaque shell, edge feather), `render_bar_strip` (module stays lit),
  `draw_edge_feather()`.
- `src/motion.rs`: `out_quad` (plus its first-frame/landing test).

## Verification

1. `cargo test` — `top_bar_uses_its_own_drop_in_motion`,
   `top_bar_popup_unfolds_downward_and_collapses_upward`,
   `top_bar_collapse_dissolves_content_and_keeps_the_module_lit` cover duration, curve, dissolve,
   module highlight and mid-flight reversal.
2. `cargo build --release`.
3. For a visual check, render collapse frames with `bar_frames`-style steps at 1/60 s and compare
   a filmstrip: the bottom edge must stay rounded, the content near the edge must be dimmed, and no
   frame may show a hard text slice or an empty black bar.
