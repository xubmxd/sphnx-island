# Agent integration plan

Status: **implemented** (phases 0-8 done, `cargo test` 29 passed, release built and live-verified).
Owner: whoever is working on `agent-integration-progress.md`
Source agent: `/home/xubm/Desktop/personal/projects/custom-agent/agent.py`

> **Companion file:** every agent that works on this must read and update
> `agent-integration-progress.md` in this directory. It is the hand-off document.
> See the note at the bottom of this file.

---

## 1. Goal

Put the local Python sysadmin agent into the island the same way the system tray works:

- A **32 px agent bubble** sits next to the island at all times (when enabled).
- Clicking the bubble opens an **agent chat window** (an island state).
- Closing the chat window only closes the UI. The task keeps running in the background.
- Tasks are typed in the chat window; the agent executes them with the existing
  Python logic (LLM + shell/file tools).
- Unsafe commands and file writes ask for approval **inside the chat**, not on a TTY.
- The bubble reports status: idle, working, needs approval, done, error, offline.

Non-goals for the first pass: voice, multiple parallel agents, persistent chat history across
daemon restarts, markdown rendering, token streaming inside the UI.

## 2. Key decisions (locked unless the user says otherwise)

| Decision | Choice | Why |
|---|---|---|
| Where the agent runs | Separate detached Python daemon (`agentd` mode) | Must keep working when the chat closes, and survive an island restart. |
| Wire protocol | newline-delimited JSON over `$XDG_RUNTIME_DIR/island-agent.sock` | Same spirit as the existing IPC socket; no new Rust dependencies. |
| Bubble position | **right** edge of the island (`island.right + 10`), timer bubble shifts 40 px further right | Tray bubbles own the left edge. Right side keeps the agent visually separate. |
| Chat size | 560 x 430, radius 28, centered under the island | Fits the 1000 x 680 surface with room for the transcript and input. |
| Motion | Existing contract: 400 ms `OutQuint` morph, content cross-fade 0.45 -> 1.0 | Do not invent new timings. Bubble entrance 300 ms `OutQuint` like tray. |
| Safety default | auto-approve **off** | Auto-approve can run arbitrary shell commands and overwrite files. |
| Approval semantics | `yes` / `no` / `always` (always = auto for the rest of the session) | Mirrors the CLI's `y/N/a(uto)`. |
| History | In daemon RAM; snapshot on every (re)connect. No disk log in v1. | Simple, private, no secret leakage. Note as a future extension. |
| Daemon lifetime | Spawned on demand, detached with `setsid -f`; island reconnects if it dies | A running task must not die with the UI. |

## 3. Architecture

```
┌──────────────────────────── island-shell (Rust, Wayland) ───────────────────────────┐
│  src/agent.rs      daemon client thread: spawn, connect, JSON lines, reconnect      │
│  src/agent_ui.rs   bubble + chat window drawing, wrapping, hit regions              │
│  src/island.rs     St::AgentChat, Act::Agent*, scroll, bubble rects                 │
│  src/main.rs       AgentModel, key/click/scroll handling, config apply, timers     │
│  src/config.rs     agent_enabled / agent_auto / agent_cmd settings                  │
└──────────────────────────────────────┬─────────────────────────────────────────────┘
                                       │  Unix socket, JSON lines
                                       │  $XDG_RUNTIME_DIR/island-agent.sock
┌──────────────────────────────────────┴─────────────────────────────────────────────┐
│  custom-agent/agent.py  + agentd.py (detached Python process)                       │
│  session worker thread · task queue · transcript · approval gate · auto flag       │
│  reuses query_kilo / extract_action / SystemExecutor / is_safe_command             │
└────────────────────────────────────────────────────────────────────────────────────┘
```

Only one task runs at a time. Messages sent while a task runs are queued. The UI is never
blocked by the agent: all socket work happens on the worker/reader threads and reaches the
UI through a calloop channel, exactly like `tray`, `net`, `lyrics`, `mpris`, `gif`.

## 4. Protocol (v1)

One JSON object per line, UTF-8. Unknown fields are ignored. The daemon must never crash on a
malformed client line; it replies with an `error` event and keeps serving.

### UI -> daemon

```json
{"v":1,"type":"task","text":"check disk usage and clean the package cache"}
{"v":1,"type":"approval","id":7,"decision":"yes"}      // yes | no | auto
{"v":1,"type":"cancel"}
{"v":1,"type":"clear"}
{"v":1,"type":"set_auto","on":false}
{"v":1,"type":"ping"}
```

### daemon -> UI

```json
{"v":1,"type":"snapshot","connected":true,"status":"idle","auto":false,
 "approval":null,
 "entries":[{"role":"user","text":"check disk usage","detail":""}]}
```

After the snapshot, live events:

```json
{"v":1,"type":"event","kind":"status","status":"thinking"}
{"v":1,"type":"event","kind":"entry","entry":{"role":"action","text":"run_cmd","detail":"df -h"}}
{"v":1,"type":"event","kind":"entry","entry":{"role":"output","text":"Exit Code: 0\n...","detail":""}}
{"v":1,"type":"event","kind":"entry","entry":{"role":"agent","text":"Final answer in plain text","detail":""}}
{"v":1,"type":"event","kind":"entry","entry":{"role":"note","text":"Task cancelled","detail":""}}
{"v":1,"type":"event","kind":"entry","entry":{"role":"error","text":"All proxies on cooldown","detail":""}}
{"v":1,"type":"event","kind":"approval","id":7,"action":"run_cmd","payload":"rm -rf /tmp/x","prompt":"Execute command?"}
{"v":1,"type":"event","kind":"approval_clear","auto":false}
{"v":1,"type":"event","kind":"status","status":"done"}
{"v":1,"type":"event","kind":"status","status":"idle"}
{"v":1,"type":"event","kind":"auto","on":true}
{"v":1,"type":"event","kind":"clear"}
```

Roles: `user`, `agent`, `action`, `output`, `note`, `error`.
Statuses: `idle`, `thinking`, `running`, `approval`, `done`, `error`.
`detail` is monospace-ish content (command, path, diff preview). `text` is the normal line.
Limits: daemon caps each entry at 8000 chars and the transcript at 200 entries; the Rust model
caps at 240 entries and trims from the front. Output from the executor is already truncated by
`truncate_output()`.

## 5. Python changes

### 5.1 `custom-agent/agent.py` (minimal, backwards compatible)

Keep the CLI byte-for-byte equivalent when no hooks are set.

- `SysadminAgent.__init__(..., sink=None, approve=None, cancelled=None)`.
- `emit(kind, **data)` -> `self.sink.emit(kind, **data)` when a sink is set; no-op otherwise.
- `confirm(prompt)`:
  - if `self.approve` is set: call it and interpret `"y"/"yes"`, `"a"/"auto"`, `"n"/"no"`.
  - `"auto"` flips `self.auto_approve = True` for the session.
  - otherwise keep the current `console.input()` path.
- `execute_action()` emits, in addition to its existing rich output:
  - `action` events (`run_cmd`, `read_file`, `edit_file`, `write_file`) with a display payload,
  - `output` events with the executor result,
  - for `edit_file`, the unified diff before confirmation.
- `run_task()`:
  - emits `status=thinking` before each LLM call, `status=running` before each action,
  - checks `self.cancelled.is_set()` between steps and returns with a `note`,
  - emits `agent` for `final_answer`, `error` on LLM/JSON failure,
  - never raises out; all failures become `error` events.
- `--serve` flag: lazily `from agentd import serve; serve(host=args.host, auto_approve=args.auto)`
  so the CLI stays unchanged and `agentd.py` owns the socket loop.

Do **not** move `query_kilo`, proxy handling, safety checks or the executor logic. Reuse them.

### 5.2 `custom-agent/agentd.py` (new)

- Bind/unlink `$XDG_RUNTIME_DIR/island-agent.sock` (fallback `/run/user/<uid>`).
- One accept loop; one thread per client for reads; a writer lock per client.
- `Session` holds: transcript (bounded), status, pending approval, auto flag, task queue,
  `threading.Condition`, `cancel_event`.
- A single worker thread consumes tasks:
  - sets status `thinking`,
  - creates `SysadminAgent(auto_approve=session.auto, sink=..., approve=...)`,
  - runs `run_task(text)`,
  - sets status `done` then `idle`; errors set `error`.
- Approval:
  - the sink creates an id, stores a `PendingApproval` with a `threading.Event`,
  - broadcasts the `approval` event, sets `status=approval`,
  - `run_task`'s worker blocks on the event (no timeout; cancellation also releases it),
  - `approval` client message resolves it; `auto` sets session auto and releases with yes.
- `clear` empties the transcript and broadcasts `clear`; it does not kill a running task.
- `cancel` sets the event, resolves a waiting approval as `no`, broadcasts a note.
- On client connect, send a full snapshot. Multiple clients are supported (broadcast).
- Append diagnostics to `/tmp/island-agent.log`; truncate it when > 256 KB.
- `--selftest` mode: bind a temporary socket, connect, exercise `ping`/`snapshot`/`clear`,
  exit non-zero on failure. No network calls.

### 5.3 `custom-agent/README-agentd.md` (new, short)

How to run it by hand, the socket path, the log file, and the protocol. Also state that the
island spawns it automatically.

## 6. Rust changes

### 6.1 `src/agent.rs` (new)

Types:

```rust
pub enum Role { User, Agent, Action, Output, Note, Error }
pub struct Entry { pub role: Role, pub text: String, pub detail: String }
pub enum Status { Offline, Idle, Thinking, Running, Approval, Done, Error }
pub struct Approval { pub id: u64, pub action: String, pub payload: String, pub prompt: String }
pub struct AgentModel { entries, status, approval, auto, connected, unread, changed }
```

- `AgentModel::apply(msg)` mirrors snapshot/event messages; bumps `changed`; trims entries.
- `agent::spawn(tx: calloop::channel::Sender<AgentMsg>, rx: Receiver<AgentCmd>, initial_enabled, cmd: String)`:
  - manager thread: waits for `SetEnabled`, connects to the socket, spawns the daemon when
    `setsid -f <agent_cmd>` if the socket is absent (rate-limited to one spawn / 5 s),
  - a reader thread per connection parses lines and forwards `AgentMsg`,
  - the manager writes commands and reconnects with a 200 ms backoff,
  - while disconnected, the last `Send` is queued and delivered after reconnect.
- `AgentCmd`: `SetEnabled(bool)`, `SetAuto(bool)`, `Send(String)`, `Approve{id, decision}`,
  `Cancel`, `Clear`, `Reconnect`.
- Log failures with the existing `/tmp/island-ipc.log` helper (`pub(crate) fn ipc_log`).
- Unit tests for the snapshot/event parser and entry trimming.

### 6.2 `src/agent_ui.rs` (new)

Constants and drawing:

- `BUBBLE = 32`, `GAP = 8`, `CHAT_W = 560`, `CHAT_H = 430`, `CHAT_R = 28`.
- `draw_bubble(pm, cx, x, y, scale, hits)`:
  - fill `theme.c[0]`, 2.5 px ring by status (`c4` idle, `c6` working, `c1` approval,
    `c2` done, `c9` error, `c8` offline),
  - a rotating arc while thinking/running, 4.5 px badge dot for approval/unread,
  - a 4-point sparkle icon (vector) in the center,
  - entrance scale 0.5 -> 1.0 (300 ms `OutQuint`, owned by the island),
  - hit `Act::AgentBubble`.
- `draw_chat(pm, cx, ix, iy, iw, ih, a, scroll, hits) -> AgentUiOut`:
  - header: `AGENT`, status label, connection dot, `Clear` and `×` (`Act::AgentClear`,
    `Act::AgentClose`),
  - transcript viewport: entries wrapped to their bubble width; user bubbles right-aligned,
    agent bubbles left-aligned, action/output blocks full width with a code wash; only fully
    visible rows are drawn (the renderer has no clipping),
  - approval card above the input when `cx.agent.approval` is set: payload preview and
    `Approve` / `Reject` / `Always` buttons,
  - input box: `editor::Editor` drawn with a placeholder, caret, send button
    (`Act::AgentSend`) and a stop button while a task is busy (`Act::AgentCancel`),
  - thin scrollbar on the right,
  - returns `max_scroll`, `view_h`, `input_rect`, `transcript_rect` for hit-testing.
- Text styles: `AGENT_TITLE 14 DemiBold`, `AGENT_BODY 13 Regular`, `AGENT_SMALL 11`,
  `AGENT_CODE 12 Regular`. Use `ui::draw` / `ui::width` so spacing and drawing agree.
- No markdown: final answers are shown as plain wrapped text.

### 6.3 `src/island.rs`

- `St::AgentChat`, `St::name() = "agent-chat"`.
- `Act::AgentBubble`, `AgentClose`, `AgentSend`, `AgentCancel`, `AgentApprove`, `AgentReject`,
  `AgentAuto`, `AgentClear`, `AgentInput`.
- `Ctx`: `agent: &AgentModel`, `agent_input: &Editor`, `agent_caret: bool`.
- `Island` fields:
  - `agent_scroll: f32`, `agent_max_scroll: f32`, `agent_follow: bool` (public so main can set),
  - `agent_appear: Tween` (300 ms `OutQuint`),
  - `agent_bubble: Option<(f32, f32, f32, f32)>` (public, for the input region / damage),
  - `agent_input_rect`, `agent_transcript_rect` (public, for click/wheel hit-testing),
  - `timer_bubble: Option<(f32, f32, f32, f32)>` (public; replaces duplicated timer math).
- `targets`: `AgentChat => (560, 430, 28)`.
- `z_rank`: `AgentChat => 11`.
- `base_scale`: default 0.45 (no special case).
- `retarget`: set `agent_appear` to 1.0 when enabled; keep the scroll clamped.
- `step`: step `agent_appear`; nothing else (scroll is immediate).
- `animating`: include `agent_appear`. Do **not** include the working spinner here; the
  spinner is driven by `TimerEv::AgentAnim` in main.
- `render`:
  - after the island mask, draw the agent bubble at `(ax + aw + 10, ay + ah/2 - 16)`,
  - draw the timer bubble 40 px further right when the agent bubble is visible; store both
    rects in the new fields,
  - make the timer bubble hit use `timer_bubble`,
  - **never** draw the bubble inside the mask (it must not be clipped).
- `draw_state`: `St::AgentChat => agent_ui::draw(...)`, update scroll/max/follow and the
  stored rects from the returned `AgentUiOut`.
- Keep the bubble in `render` after `reset_content_scale()` so it is never scaled.

### 6.4 `src/main.rs`

- `mod agent; mod agent_ui;`
- Channels: `(atx, arx) = calloop::channel::<AgentMsg>()`, `(agent_cmd_tx, agent_cmd_rx) =
  std::sync::mpsc::channel::<AgentCmd>()`; insert `arx` -> `App::on_agent`, call `agent::spawn`
  after config load.
- `App` fields: `agent: AgentModel`, `agent_tx: Sender<AgentCmd>`, `agent_input: Editor`,
  `agent_caret_on: bool`, `agent_blink_gen: u64`, `agent_drag: bool`,
  `agent_anim_scheduled: bool`.
- `App::on_agent(msg)`:
  - snapshot replaces state; event applies,
  - on agent/error/approval entries, set `unread` when `state != St::AgentChat`,
  - set `island.agent_follow = true`; reset `agent_anim_scheduled`; `redraw()`.
- `go`:
  - entering `St::AgentChat`: `agent.unread = false`, `island.agent_follow = true`,
    `agent_start_blink()`, `apply_kb_focus()`,
  - leaving: bump the blink gen, `agent_drag = false`, `apply_kb_focus()`.
- `apply_kb_focus`: include `St::AgentChat`.
- `apply_config`:
  - `agent_cmd_tx.send(SetEnabled(c.agent_enabled))`, `Send(SetAuto(c.agent_auto))`,
  - if the command changed, the thread will spawn the new command on the next connect.
  - disabling hides the bubble; the client drops the socket but the daemon keeps running.
- `key`: `St::AgentChat => self.agent_key(ev)`.
- `agent_key`:
  - Escape closes the chat,
  - Enter sends (Shift+Enter inserts a newline),
  - PgUp/PgDn scroll the transcript,
  - arrows/Home/End/Backspace/Delete/Ctrl+A/C/X/V/Z/Y edit the input exactly like `cal_key`,
  - typing inserts; after any change reset the caret blink and redraw.
- `click`: handle `AgentBubble` (toggle chat), `AgentClose`, `AgentSend`, `AgentCancel`,
  `AgentApprove/Reject/Auto`, `AgentClear`, `AgentInput` (place the caret with
  `editor.layout` + `index_at`).
- Pointer press: start an agent input drag when over `AgentInput`; motion updates the
  selection; release clears the drag. Do not let a drag turn into a swipe.
- `pointer_frame` Axis: when `St::AgentChat`, add the wheel delta to
  `island.agent_scroll`, clamp to `agent_max_scroll`, set `agent_follow` false unless at the
  bottom, redraw.
- `cursor_target`: `AgentInput => Text`, other `Agent* => Pointer`, bubble => Pointer.
- `draw_inner`:
  - build `Ctx` with `agent`, `agent_input`, `agent_caret`,
  - input region: add `island.agent_bubble` and `island.timer_bubble` (replaces the old timer
    arithmetic),
  - after drawing: `ensure_agent_anim()` (schedule 33 ms redraws while status is
    thinking/running/approval).
- `damage_x`: use `island.agent_bubble` and `island.timer_bubble` instead of hard-coded
  offsets.
- `TimerEv::AgentAnim` + `TimerEv::AgentCaret(u64)`; implement in `on_timer`.
- `agent_send()` helper: take the editor text, clear it, `AgentCmd::Send`, follow = true.
- IPC (optional but useful): `toggleAgent`, `openAgent`, `closeAgent`, `agentDebug`
  (status, entries, connected, approval id). Add to `ipc()` like the other toggles.
- `main()`: construct the new App fields, insert the agent channel, spawn the client after
  `apply_config`, and keep the daemon detached (no child to kill on exit).

### 6.5 `src/config.rs`

- New fields with defaults:
  - `agent_enabled: bool = true`
  - `agent_auto: bool = false`
  - `agent_cmd: String = "python3 ~/Desktop/personal/projects/custom-agent/agent.py --serve"`
- New settings rows (after the system-tray section):
  - `SECTION "AGENT"`
  - `Toggle "Show agent bubble"` (`T_AGENT`)
  - `Toggle "Auto-approve actions"` (`T_AGENT_AUTO`)
  - `Text "Agent command"` (`X_AGENT_CMD`)
- Bump `TOGGLES` 7 -> 9 and `ROWS` 15 -> 19. Update getters/setters and the default test.

### 6.6 `src/editor.rs`

- Add a `placeholder: &str` parameter to `draw()` so the chat input can say
  "Tell the agent what to do…" instead of "Write anything…". Update the one `cal_ui.rs`
  call site. No model changes.

### 6.7 `CLAUDE.md`

Add a short "Agent bubble (stage 16)" section once implemented: daemon/socket, the safety
default, the bubble side, the timer offset, and the rule that the bubble is drawn after the
mask. This keeps future agents from re-deriving it.

## 7. Motion contract compliance

- Chat open/close uses the existing `set_state` cross-fade (400 ms `OutQuint`, content scale
  0.45 -> 1.0 about the island center). No new timing.
- Bubble entrance: 300 ms `OutQuint` scale 0.5 -> 1.0 + fade, mirroring `tray_appear`.
- Working spinner is a continuous rotation, not a tween. It is redrawn by `AgentAnim` only
  while the agent is busy, so an idle island still sleeps.
- New values are retargeted in `retarget()`, stepped in `step()`, and (for the bubble
  entrance) included in `animating()`. The chat scroll is immediate, like list scrolling.
- The chat content is laid out in the animating island rect (the existing `draw_state`
  contract), never the destination rect.
- The bubble is drawn **after** `reset_content_scale()` and outside the mask.

## 8. Settings and security

- `Show agent bubble` hides the bubble and chat entry point; the daemon keeps running and
  pending tasks continue. Re-enabling restores the transcript from the snapshot.
- `Auto-approve actions` is off by default. When on, the Python agent executes **all**
  commands and file writes without asking. The settings row must say so; the chat header
  shows an `AUTO` badge when the session is auto.
- `Agent command` is a shell command string, `~`-expanded by `sh -c` inside `setsid -f`.
  It must end in `--serve` for the current `agent.py`.
- The daemon binds only a Unix socket in the user's runtime dir (no TCP).
- The daemon logs only protocol/diagnostic lines to `/tmp/island-agent.log`; command output
  lives in the in-RAM transcript. Do not log secrets.

## 9. Edge cases to handle

- Daemon not installed / Python command wrong: bubble shows offline (grey), chat opens with
  a clear error note, retries every few seconds without spawning a storm.
- Island restart while a task runs: the detached daemon survives; the new client sends
  `task` only from the UI, so no duplicate task. Snapshot restores the transcript.
- Chat closed during approval: the task stays blocked; the bubble shows a red dot; opening
  the chat shows the approval card.
- Cancel during approval: resolves the gate as `no`, cancels the task.
- Very long command output: daemon truncates; UI also caps rendered lines per entry.
- Long unbroken tokens (URLs, hashes): wrap by character, not only by spaces.
- Rapid open/close, state cross-fades: the bubble/chat must follow the animating rect; no
  layout in the destination rect.
- Timer + agent bubble: both visible, no overlap, both in the input region and damage.
- Config toggled while the chat is open: closing the chat returns to the resting island.
- `agent.py` exit while the UI is connected: reader gets EOF, client reconnects and respawns.

## 10. Test plan

Rust:

1. `cargo test` (existing 22 tests + new protocol tests).
2. `cargo build --release` with no new warnings.
3. Manual/visual (only if a display is available and the user agrees to restart the shell):
   open the bubble, send a harmless task (`uptime`), watch the action/output cards, close
   the chat mid-task, confirm the bubble keeps the working state and the result is unread,
   reopen and see the transcript. Test approval with a write to `/tmp`.
4. Do **not** kill the running `island-shell` (PID 1183 at planning time) without asking.

Python:

1. `python3 -m py_compile agent.py agentd.py`.
2. `python3 agentd.py --selftest` (socket round trip, no network).
3. Optional live check: `python3 agent.py --serve` + a small socket client sending
   `{"type":"task","text":"run uptime"}` (requires network/proxies, so the user should run
   this if they want to spend the API budget).

## 11. Work phases

- [x] Phase 0: read both codebases, baseline `cargo test`, write this plan.
- [x] Phase 1: Python hooks in `agent.py` + `agentd.py` + selftest.
- [x] Phase 2: `src/agent.rs` client/model + protocol tests.
- [x] Phase 3: `src/config.rs` settings + `src/editor.rs` placeholder.
- [x] Phase 4: `src/agent_ui.rs` bubble/chat rendering.
- [x] Phase 5: `src/island.rs` state/actions/rects/scroll.
- [x] Phase 6: `src/main.rs` wiring: events, keys, clicks, wheel, input region, damage,
      timers, IPC.
- [x] Phase 7: build/test/lint, fix warnings.
- [x] Phase 8: update `CLAUDE.md`, `README-agentd.md`, this plan, and the progress file.

As built (small deltas from the draft above):

- The client reports an unreachable daemon as `AgentMsg::Offline` (grey ring, one error entry)
  while a protocol error stays `Failed`; both dedupe by message text.
- The snapshot is not a `connected` flag on the wire; the daemon answers every connect with
  `{"type":"snapshot", ...}` and the Rust side marks the connection live on receipt.
- Settings rows are `Show agent bubble`, `Auto-approve actions`, `Agent command` (applied live
  through `SetCmd`; changing the command restarts the client thread's spawn state).
- The chat uses `St::AgentChat` with the standard 400 ms morph; the bubble entrance is the only
  new timing (300 ms OutQuint), matching the tray bubbles.
- The daemon broadcasts `status` events around the approval gate (`approval` with the card,
  `running` after the decision). Sending only the card left the header/ring on "Running"; the
  Rust model now also derives `Approval` from the card for older daemons.

## 12. Note for the next agent

`agent-integration-progress.md` is mandatory. Update it **before** starting a phase and
**after** finishing one. Record:

- the phase and what changed (file paths),
- commands run and their result,
- known failures / partial work,
- the exact next action.

If you run out of budget mid-phase, leave the tree compiling if at all possible. If it does
not compile, write the error and the file/line in the progress file. Never delete a phase
without replacing it with the next concrete step. The user may hand this repo to another
agent with no context.
