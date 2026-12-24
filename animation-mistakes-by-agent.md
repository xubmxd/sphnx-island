# Animation pitfalls (island-shell)

Inferred from one code snapshot, not from the agent's history. There is no git log, so "repeated" means the same pattern shows up in several places. The fixes below are not compiled or tested yet.

## 1. New buffer attached without damage

**Mistake:** attach a zeroed buffer, commit, assume the screen is now blank. Without `damage_buffer`, the compositor may keep the old texture.

**Where:** `begin_overlay_layers()`, `hide_overlay_panel()`, `hide_panel_surface()`. `blank_main_surface()` had it right, so the fix was never carried to its copies.

**Effect:** stale bar texture squeezed or smeared into the 1100x680 surface (cyan box).

**Rule:** every `attach` gets damage before `commit`. Put blanking in one helper that takes the surface and size.

## 2. Two animations for one switch

**Mistake:** the overlay morph finishes on the final look, then `finish_preset_overlay()` calls `apply_config_with()`, which also runs `start_preset_reveal()`.

**Effect:** flash after the transition ends.

**Rule:** one switch, one animation owner. When reusing an apply function at the end of a transition, check every side effect it starts.

## 3. Frame callback requested after commit

**Mistake:** `surf.frame()` after `commit()` is not tied to that commit. A blank frame then gets no callback, and the swap waits for the 80 ms fallback timer.

**State:** reported by you; already correct in this snapshot.

**Rule:** attach, damage, frame, commit. A fallback timer is a safety net. If it fires in normal use, that is a bug.

## 4. Assuming a commit is already on screen

**Risk, not confirmed:** `draw()` hides the overlay right after the main surface commits its first frame, without waiting for that frame's callback. Separate surfaces can be presented apart, leaving a gap.

**Rule:** remove the old cover only after the new content's frame callback.

## 5. Wrong picture of which code is live

**Mistake:** the notes call the cross-bar overlay unused and the switch instant. `apply_config_with()` still calls `start_preset_overlay()`. The instant swap is only the fallback.

**Related:** `#[allow(dead_code)]` sits on `ctx_for`, `bar_clock_width` and `start_preset_reveal`, which all have callers. It hides what is really unused.

**Rule:** grep for callers before describing or fixing a path. Delete dead code; drop stale `allow` attributes.

## 6. Comments that promise what code does not do

`begin_overlay_layers()` says it hides the old main surface. Without damage, that was not guaranteed.

**Rule:** a comment is not proof. Verify protocol behavior.

## Checklist for any transition change

- [ ] Every attach has damage.
- [ ] Frame request comes before commit.
- [ ] Old cover removed only after new frame is presented.
- [ ] Only one animation starts per switch.
- [ ] Both paths checked: overlay and fallback.
- [ ] All pairs tested in both directions: Classic, Notch, Curved Notch, Bar, Floating Bar.
- [ ] Run with `WAYLAND_DEBUG=1` and read the order of `attach`, `damage_buffer`, `frame`, `commit`.
- [ ] Record the screen and step through frame by frame.

Existing tests draw frames in memory (for example `overlay_handoff_renders_the_settled_target_appearance`). They do not show what the compositor presents, so passing tests do not rule out these bugs.
