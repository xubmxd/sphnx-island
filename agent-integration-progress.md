# Agent integration progress

> **FOR EVERY AGENT WORKING ON THIS REPO — READ THIS FIRST.**
>
> This file is the hand-off. The user may run out of usage and hand the repo to another
> agent with no context. Before you start, read `agent-integration-plan.md` and this file.
> **Before starting a phase and immediately after finishing one, update the checklist,
> the "current state" section, and the "next action".** If you leave the tree in a
> non-compiling state, record the exact error, file and line here. Do not delete history;
> append a new session entry at the bottom. Keep it short and factual.

---

## Current state

- **Integration is functionally complete.** All phases below are done; the tree compiles, tests
  pass, release builds.
- Plan: `agent-integration-plan.md` (kept up to date with what was actually built).
- Baseline vs now: `cargo test` -> **29 passed** (22 before + 5 agent protocol/model tests
  + 1 chat-draws-during-morph regression test + 1 approval-status test).
- `cargo build --release` -> **Finished**, no new warnings (only the pre-existing 8:
  `viewport`, `set_anchor_caret`/`anchor`, `OMNI_PAD`, `GAP`, `Icon::Next/Prev`, `linear`,
  `icon_key`, `tH`).
- Python: `/home/xubm/Desktop/personal/projects/custom-agent/{agent.py,agentd.py}`;
  `py_compile` OK, `agentd.py --selftest` OK, a socket round trip against a live daemon was
  verified (`snapshot` + `pong` + `clear` + unknown-type `error`).
- Live shell: the fixed build (PID 59400) was closed by the user around 15:26 (no crash: the only
  coredump after 15:00 is Brave); it is not running now. `~/.cargo/bin/island-shell` (Hyprland
  autostart) carries the same fixed binary.
- The daemon now runs the pinned model (see session 5) and is **not** running: the old 13:05
  process was stopped so the next shell start spawns `agent.py --serve` with the new code. The
  socket at `$XDG_RUNTIME_DIR/island-agent.sock` is recreated on that spawn.
- The reopen crash is fixed and confirmed live: three `closeAgent`/`openAgent` cycles plus a
  final reopen all drew the transcript without aborting (`coredumpctl` shows nothing since
  15:00, no `panicked` lines in `/tmp/island-ipc.log`).
- Live smoke test passed: the 32 px bubble renders on the island's right (blue accent ring + star
  icon); `ipc openAgent` opens the 560x430 chat with header, empty-state hint, input placeholder
  and send button; `ipc closeAgent` returns to idle and leaves the daemon running. No LLM request
  was sent.

## What is left to verify by hand (no code changes expected)

> 2026-12-10: reopening the chat with a transcript crashed the shell. Fixed in
> `agent_ui.rs` (scrollbar thumb / bubble width clamps) and verified live; see session 3/4.
> The pending `run_cmd` approval from that session is gone: the daemon finished the task
> (`status=Done entries=2 approval=0`), so no approval card is expected.

1. [x] Restart the shell with the new binary and confirm the agent bubble appears on the island's
   right — done (see Current state).
2. [x] Done (session 6): `run uptime` typed into the chat with `wtype` produced user / `run_cmd` /
   output / final cards. A task started with the chat open and closed mid-task finished while
   closed; `agentDebug` then showed `unread=true` and opening the chat cleared it.
3. [x] Done (session 6): a `write_file` task rendered the approval card; Approve created the file,
   Reject produced `File write rejected by user.` and no file, Always set `auto=true` for the
   session. Buttons were clicked with a disposable `uinput` virtual mouse (no changes to the tree).
4. [x] Done (session 6): a 5 min timer was started from the timer setup by clicking Start; with the
   agent chat open, clicking at the *shifted* timer-bubble centre (`x + 40`) opened `timer-expanded`,
   proving the 40 px shift. Chat closed and timer cancelled afterwards.
5. Optional, not exercised live: Cancel while an approval card is up (the gate resolves as `no`).
   The same path is covered by the code and by the Reject test.

## Phase checklist

- [x] Phase 0 — read both codebases, baseline `cargo test`, write the plan.
- [x] Phase 1 — Python: hooks in `agent.py`, new `agentd.py`, selftest, README.
- [x] Phase 2 — Rust: `src/agent.rs` client/model + parser tests.
- [x] Phase 3 — Rust: `src/config.rs` settings + `src/editor.rs` placeholder param.
- [x] Phase 4 — Rust: `src/agent_ui.rs` bubble + chat rendering.
- [x] Phase 5 — Rust: `src/island.rs` state/actions/rects/scroll.
- [x] Phase 6 — Rust: `src/main.rs` wiring (events, keys, clicks, wheel, input, damage,
      timers, IPC).
- [x] Phase 7 — build/test/lint, fix warnings.
- [x] Phase 8 — docs: `CLAUDE.md`, `custom-agent/README-agentd.md`, plan/progress refresh.

## Next action

Nothing is required. All manual checks (items 2-4) are done and the approval-status bug found
during them is fixed (see session 6). The running shell (PID 961, started 17:35) is the pre-fix
binary; `~/.cargo/bin/island-shell` was re-installed at 17:59 with the defensive model change, so
the next shell start has it. No restart is needed for the daemon fix: the live daemon was restarted
with the updated `agentd.py` and already shows `status=Approval`.

Keep `cargo test` (29) + `cargo build --release` green. If behavior changes, re-install with
`cargo install --force --path .`; Hyprland autostarts `~/.cargo/bin/island-shell`.


---

## Session log

### 2026-12-10 — session 3 (crash on reopening the chat)

- **Symptom:** sent a test task, closed the chat, reopening it aborted the shell
  (three SIGABRTs at 14:44 in `coredumpctl`). Core dump PID 53606 held the panic payload:
  `panicked at library/core/src/num/f32.rs:1605:9: min > max ... min = 24.0, max = 0.0`.
- **Cause:** `agent_ui::draw_chat` is laid out in the *animating* island rect. When the chat
  reopens with a transcript, the very first frames have `view_h == 0` (and tiny `iw`), yet
  the scrollbar thumb did `(…).clamp(24.0, view_h)`. `f32::clamp` panics when min > max.
  The bubble width `.clamp(36.0, tw * 0.72)` had the same flaw once `tw * 0.72 < 36`.
- **Fix:** draw the scrollbar only when `view_h > 0.0` and use
  `.clamp(24.0f32.min(view_h), view_h)`; bubble width uses `maxw = (tw * 0.72).max(1.0)` and
  `clamp(36.0f32.min(maxw), maxw)`. Verified the repro first: the new regression test
  `agent_ui::tests::draws_while_the_island_morphs` (entries + approval, growing rects from
  40x40 to 560x430) panics with the exact core-dump message on the old code and passes now.
- `cargo test` -> **28 passed** (27 + the new morph-drawing test); `cargo build --release` ->
  Finished, only the 8 pre-existing warnings. `cargo install --force --path .` so the
  Hyprland autostart binary has the fix. The shell was not running at the time (it had
  aborted), so nothing was killed; it was not restarted from here.
- **Next:** start `island-shell`, open the agent chat; the pending approval from the crash
  session should render (Approve / Reject / Always).

### 2026-12-10 — session 1 (planning)

- Read `dynamic-island/rev/src/{island,main,tray,tray_ui,config,editor,ui,gfx,theme,sys}.rs`
  and `custom-agent/agent.py`.
- Confirmed the tray/lyrics/net threads all use worker thread -> calloop channel, so the agent
  client will follow the same pattern.
- Confirmed the renderer has no clipping; the chat transcript must only draw fully visible
  rows (same rule as the calendar note editor).
- Decision: agent bubble on the **right** of the island; timer bubble shifts 40 px right.
- Decision: detached Python daemon + Unix socket JSON lines; no new Rust/Python deps.
- Wrote `agent-integration-plan.md`.
- Baseline `cargo test`: 22 passed.
- **Phase 1 complete:**
  - `custom-agent/agent.py`: optional `sink` / `approve` / `cancelled` hooks, `emit()`,
    `run_task()` now returns bool and emits status/action/output/agent/note events,
    `--serve` flag. CLI path unchanged when no hooks are set.
  - `custom-agent/agentd.py`: socket server, session, task worker, approval gate,
    bounded transcript, snapshot on connect, `--selftest`.
  - `custom-agent/README-agentd.md`: run/protocol/safety notes.
  - Verified: `python3 -m py_compile agent.py agentd.py` OK;
    `python3 agentd.py --selftest` -> `agentd selftest ok`.
- **Next:** Phase 2 (Rust `src/agent.rs`).

### 2026-12-10 — session 1 (implementation, phases 2-8)

- **Phase 2** `src/agent.rs`: `Role`, `Entry`, `Status`, `Approval`, `AgentEvent`, `AgentMsg`,
  `Decision`, `AgentCmd`, `AgentModel` (apply/trim 240 entries/last error dedupe), wire parser,
  manager thread (spawn via `setsid -f`, 5 s spawn rate limit, reconnect backoff, queued send),
  reader thread. `AgentMsg::Offline` distinct from `Failed`. 5 tests.
- **Phase 3** `src/config.rs`: `agent_enabled` (true), `agent_auto` (false), `agent_cmd`;
  `T_AGENT=7`, `T_AGENT_AUTO=8`, `X_AGENT_CMD=12`, `TOGGLES=9`, 19 `ROWS` with an AGENT section.
  `src/editor.rs`: `Editor::draw()` gained a `placeholder: &str` param.
- **Phase 4** `src/agent_ui.rs`: bubble (status ring, rotating busy arc, approval/unread dot) and
  chat (header + AUTO badge + Clear/×, role bubbles, approval card, editor input, send/cancel,
  scrollbar). Rows are only drawn when fully inside the transcript viewport.
- **Phase 5** `src/island.rs`: `St::AgentChat`, `Act::Agent*`, `Ctx.agent/agent_input/agent_caret`,
  `agent_appear` 300 ms OutQuint, `agent_scroll/follow/max_scroll`, `agent_bubble` +
  `timer_bubble` rects, timer bubble shifted 40 px, `z_rank 11`, `base_scale` default.
- **Phase 6** `src/main.rs`: calloop channel + mpsc sender, blur/anim/caret timers, key handling
  (Esc/Enter/Shift+Enter/PgUp/PgDn/editing/clipboard), click handling for every `Agent*` action,
  input-drag selection, wheel scroll clamped to `agent_max_scroll`, Text cursor over the input,
  input region and damage use both bubble rects, `toggleAgent`/`openAgent`/`closeAgent`/
  `agentDebug` IPC, `apply_config` pushes `SetEnabled`/`SetAuto`/`SetCmd`.
- **Phase 7**: `cargo test` 27 passed; `cargo build --release` Finished; only the 8 pre-existing
  warnings remain. Visual check by temporary `render_agent_frames` test (idle bubble, chat,
  approval card) then removed.
- **Phase 8**: `CLAUDE.md` stage 16 section, `custom-agent/README-agentd.md`, this file.
- Live daemon round trip verified (`snapshot`, `pong`, `clear`, unknown-type `error`); the test
  daemon was stopped afterwards, no socket left behind.

### 2026-12-10 — session 1 (review pass)

- Re-checked the whole flow after the first green build and fixed four issues:
  - **Duplicate spinner timers**: `on_agent` reset `agent_anim_scheduled` before re-scheduling, so
    every message added another 33 ms `AgentAnim` timer. The flag now only clears when the timer
    fires (`ensure_agent_anim` is idempotent).
  - **Scroll yanking**: appending an entry force-set `agent_follow`. Now new content only scrolls
    when the user is already at the bottom (matches wheel/PgUp/PgDn behaviour); `follow` is passed
    into `draw_chat` so opening the chat starts at the newest block without a one-frame flash.
  - **Multiline output was reflowed**: `gfx::wrap()` collapses `\n`, which mangled command output
    and file diffs. New `agent_ui::code_lines()` keeps line breaks and indentation for `action` /
    `output` rows.
  - **Unread dot on every start / invisible long answers**: snapshots only count as unread when
    they add entries, and long prose is split into `Block`s of at most 9 wrapped lines
    (`blocks_for`), so no block is taller than the transcript viewport (the renderer cannot clip).
    The input box is 54 px (two visible lines, `agent_ui::INPUT_TEXT_H`) and PgUp/PgDn page by the
    real transcript height. Scroll offsets are quantized to block starts (`AgentUiOut::pos`), so a
    block is never cut in half at the top and the scrollbar never disagrees with the rows.
- Removed the unused `AgentModel::changed` counter.
- `agent.py --serve` (the exact default `agent_cmd`) was spawned detached with its own
  `XDG_RUNTIME_DIR`; `snapshot`/`pong`/`set_auto` round-tripped, then the daemon was killed and the
  socket path cleaned up.
- `cargo test` -> 27 passed; `cargo build --release` -> Finished; the pre-existing 8 warnings are
  unchanged. The temporary frame-rendering test was removed after the visual check.

### 2026-12-10 — session 2 (live verification)

- User approved restarting the live shell. Stopped PID 1183 (old `~/.cargo/bin/island-shell`),
  started `target/release/island-shell` (PID 49790). `ipc agentDebug` first returned
  `connected=true status=Idle entries=0`, and the shell spawned
  `python3 .../custom-agent/agent.py --serve` (socket at `/run/user/1000/island-agent.sock`).
- Screenshot check (workspace switch was needed because a fullscreen window covers top layers;
  Hyprland 0.57 uses Lua dispatchers, `hyprctl dispatch 'hl.dsp.focus({workspace=2})'`): the
  agent bubble is drawn on the island's right edge at the idle clock — 32 px circle, accent-blue
  ring, star icon.
- `ipc openAgent` -> 560x430 chat renders correctly (AGENT/Ready header, Clear + close, centered
  empty-state hint, placeholder input, send button); `ipc closeAgent` -> back to idle, bubble
  remains, daemon keeps running. No task was sent (would spend API budget), so approvals, the
  working ring and the unread dot are still unverified live.
- Installed the new build with `cargo install --force --path .` so the Hyprland autostart
  (`~/.cargo/bin/island-shell`) uses the integration. Running process was not touched by the
  install; release binary timestamp is 2026-12-10 13:12.
- `cargo test` 27 passed; no new warnings; shell log empty.

### 2026-12-10 — session 4 (live check of the reopen fix)

- The user restarted the shell themselves: PID 59400, `./target/release/island-shell`, started
  15:08 from the fixed binary (target built 14:58). Nothing was killed from here.
- Reopen path exercised live over IPC: `openAgent` / `closeAgent` three times (1 s apart, so the
  400 ms morph finished each way), then a final `openAgent` held open. The process stayed alive
  the whole time and `agentDebug` reported `state=agent-chat`.
- Evidence that the panic is gone: `coredumpctl list --since "2026-12-10 15:00"` -> no coredumps,
  `/tmp/island-ipc.log` has 0 `panicked` lines, and every IPC call after the cycles returned `ok`.
- The pending `run_cmd` approval from session 3 no longer exists: the daemon finished on its own
  (`connected=true status=Done entries=2 approval=0`), so the chat opens on the transcript instead
  of an approval card. Items 2-4 of the manual checklist still need a real task (API budget).

### 2026-12-10 — session 5 (agent latency: pinned model)

- **Report:** the agent took ~40 s+ per step; a two-step task felt minutes long.
- **Measured, not assumed:** `kilo-auto/free` (the old router) sent most requests to
  `nvidia/nemotron-3-ultra-550b-a55b:free`, an 8-token test prompt had **33.7 s to first byte**
  direct and **40.0 s** via a pool proxy. `kilo-auto/efficient` is paid-only (HTTP 401).
  `nemotron-3.5-lightning` answers in <1 s but spent every budget on `reasoning` and returned
  **zero `content`**, and `agent.py` only accumulates `delta.content` — so fast models were
  silently unusable and the router landed on the slow one.
- **Fix in `agent.py`:** `MODEL` pinned to `meta/muse-ember-1.1:free` (override with
  `ISLAND_AGENT_MODEL`) — a lightweight execution model with no reasoning phase that answered
  with valid JSON in every test (2-16 s per step; one 45 s outlier). Added
  `MAX_COMPLETION_TOKENS = 1024` to the payload, a guard that treats an empty reply as a bad
  provider (rotate proxy instead of re-asking the same dead end), a clearer exhausted-pool error
  naming the model, and a per-step line `step N: <model> in <s>s via <proxy>` in the daemon log.
- **Verified:** `agent.py`/`agentd.py` `py_compile` OK, `agentd.py --selftest` ok. Real tasks on an
  isolated daemon socket: "run uptime" -> **11.2 s total** (2 steps: 3.5 s + 7.7 s) after the fix,
  versus 60.5 s + 55.2 s for the same task during an upstream spike. The empty-reply guard was
  exercised with `ISLAND_AGENT_MODEL=nvidia/nemotron-3.5-lightning:free` and returned
  `Exhausted all proxies in the pool (model nvidia/nemotron-3.5-lightning:free)` in 12.5 s.
- **Noise that is not ours:** the same pinned model and prompt measured 1.3-2.8 s direct and via
  proxy in quiet periods. Remaining latency is the free tier's queue, not the island, the socket or
  the proxy path. `README-agentd.md` now documents the model, the cap and the step log.

### 2026-12-10 — session 6 (live verification of items 2-4 + approval status fix)

- Verified the remaining manual checklist with real tasks on the live daemon (restarted first, so
  the new `agentd.py` was loaded; model `meta/muse-ember-1.1:free`):
  - typed `run uptime` into the open chat with `wtype` (real keyboard path): entries user ->
    `run_cmd uptime` -> output -> agent answer, `status=Done`.
  - started a second task, closed the chat while it was `thinking`; it finished while closed and
    `agentDebug` reported `unread=true`; reopening cleared the flag and the transcript was intact.
  - `write_file` tasks showed the approval card. Approve created `/tmp/island-agent-approval-a.txt`,
    Reject left `-b` absent, added `File write rejected by user.` and the agent reported the
    rejection; Always set `auto=true`. Clicks came from a throwaway `/dev/uinput` mouse (created
    and destroyed per click, nothing added to the tree); the session was put back to `auto=false`.
  - timer bubble shift: started a 5 min timer (timer setup -> Start), opened the agent chat, then
    clicked the timer bubble at its *shifted* centre (layer `x 268` + island `220` + `560` + `50`,
    `y 220`). The island switched to `timer-expanded`; the unshifted position is 40 px away.
- **Bug found and fixed:** the UI never showed `Approval`. `agentd.py` set `session.status` but
  only sent the `approval` event, and `AgentModel` did not derive the status from the card, so the
  header/ring stayed on `Running` while a decision was pending (seen three times live).
  - `custom-agent/agentd.py`: `request_approval` now broadcasts `status=approval` with the card and
    `status=running` when the gate resolves. The daemon was restarted (kill 996); the island
    respawned it and a new pending card reports `status=Approval` in `agentDebug`.
  - `src/agent.rs`: an `Approval` event also sets `Status::Approval` and `ApprovalClear` falls back
    to `Running` (defensive for older daemons); new test `approval_card_sets_status`.
- `cargo test` -> 29 passed; `cargo build --release` -> Finished (8 pre-existing warnings);
  `py_compile` + `agentd.py --selftest` ok; `cargo install --force --path .` (binary 17:59).
- Cleanup: chat closed, timer cancelled, temporary `/tmp` test scripts/files removed.
