# Settings — Full System Control Center Plan

This document describes the expanded Settings window for the island shell. The goal is a single
in-session control center that covers both **Dynamic Island / shell settings** and **system tweaks**
on this Hyprland + PipeWire + NetworkManager machine, without root privileges and without editing
compositor config files behind the user's back.

The existing Settings window already provides:

- grouped sidebar: `ISLAND` and `SYSTEM`
- 400 ms OutQuint morph + content crossfade
- `RowKind::{Section, Toggle, Choice, Text, Slider, Action}`
- live Wi-Fi / Bluetooth radio toggles and links to the Dashboard management views
- Volume / Brightness sliders and output mute
- Lock screen / Power menu actions
- return-to-origin behavior when a Settings action opens a Dashboard sub-view

## Goals

1. Make the **SYSTEM** group feel like real system settings rather than shortcuts.
2. Add audio device selection, microphone controls, airplane mode, power actions, notification
   controls, system GTK dark style and picker shortcuts.
3. Keep all external commands off the UI thread, with cached state and polling while Settings is
   open.
4. Hide or degrade gracefully when an optional backend is missing.
5. Keep destructive actions safe (two-step confirmation for restart / power off).

## Non-goals

- Root / system-wide configuration, user management, kernel or disk settings.
- Editing `~/.config/hypr` or other files automatically.
- Features whose backends are not installed on this machine (`powerprofilesctl`,
  `hyprsunset`, `wl-gammarelay-rs`), unless a future dependency is explicitly added.

---

## Final sidebar layout

### ISLAND

1. **Islands** — rotation toggles (Omni, Music, Visualizer, Lyrics, Timer)
2. **Notifications** — Do Not Disturb, popup toggle, clear history
3. **Appearance** — appearance preset, pywal colors
4. **Time** — 24-hour clock
5. **System Tray** — tray icons
6. **Agent** — bubble, auto-approve, full access, agent command
7. **Folders** — wallpaper/GIF folders, quick-open actions

### SYSTEM

8. **Network** — airplane mode, Wi-Fi, Wi-Fi networks, disconnect Wi-Fi, Bluetooth, Bluetooth
   devices
9. **Sound & Display** — volume, mute, output device, input device, microphone mute, brightness
10. **Desktop** — runtime Hyprland animations, blur, window gaps, corner rounding, reload
11. **Power** — battery status/health/cycles, power saver, lock screen, suspend, power menu, restart, power off
12. **System** — hostname/kernel/Hyprland/IP/uptime, update check/update/bubble toggle, reset all
    settings, dependency health check

The sidebar fits 12 categories with 29 px rows / 30 px step and 18 px group headings. Settings
has a header search box (global row filtering, grouped by category), Up/Down + Enter keyboard
navigation with a focus ring, and a per-category Reset row on resettable pages.

---

## Detailed categories and rows

### Notifications (new)

| Row | Kind | ID | Behavior |
|---|---|---|---|
| Behavior section | Section | — | — |
| Do not disturb | Toggle | `T_DND` | Suppresses new notification popups while still storing history |
| Notification popups | Toggle | `T_POPUPS` | Shows the notification pill for new notifications |
| Popup timeout | Choice | `C_NOTIF_TIMEOUT` | Notification pill timeout (2.5 / 5 / 8 / 12 s) |
| History section | Section | — | — |
| Clear notification history | Action | `A_CLEAR_NOTIF` | Empties the notification store |

Config fields: `dnd: bool` (default `false`), `notification_popups: bool` (default `true`).

`on_notif` always stores the notification; it only calls `show_pill()` when
`notification_popups && !dnd`. If the notification center is open, it still redraws.

### Network

| Row | Kind | ID | Behavior |
|---|---|---|---|
| Wi-Fi | Toggle | `T_WIFI` | `nmcli radio wifi on/off` |
| Wi-Fi detail | Info | — | Dashboard Network Info shows IP / gateway / DNS from `NetMsg::WifiDetails` |
| Wi-Fi networks | Action | `A_WIFI` | Opens Dashboard Wi-Fi view; back returns to Settings Network |
| Disconnect Wi-Fi | Action | `A_WIFI_DISC` | `nmcli connection down id <current SSID>` |
| Bluetooth | Toggle | `T_BT` | `bluetoothctl power on/off` |
| Bluetooth devices | Action | `A_BT` | Opens the in-Settings Bluetooth manager (scan, pair, connect/disconnect) |
| Airplane mode | Toggle | `T_AIRPLANE` | Turns both radios off together, or both on if both are already off |
| Connection | Info | `I_NETWORK` | Active wired/wireless connection summary from `nmcli device` |

`T_AIRPLANE` is derived state: `!wifi_enabled && !bt_powered`. The toggle knob is animated through
the same shared 150 ms OutCubic micro-interaction tweeper as the other system switches.

### Sound & Display

| Row | Kind | ID | Behavior |
|---|---|---|---|
| Volume | Slider | `S_VOLUME` | Existing PipeWire default-sink volume |
| Mute audio | Toggle | `T_MUTE` | `wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle` |
| Output device | Action | `A_AUDIO_OUT` | Opens in-Settings device list (default sink) |
| Input device | Action | `A_AUDIO_IN` | Opens in-Settings device list (default source) |
| Microphone volume | Slider | `S_MIC_VOLUME` | `wpctl set-volume @DEFAULT_AUDIO_SOURCE@` |
| Mute microphone | Toggle | `T_MIC_MUTE` | `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle` |
| Output profile | Action | `A_AUDIO_PROFILE` | In-Settings card profile picker (`pactl set-card-profile`, available + active profiles) |
| App volumes | Action | `A_APP_VOLUME` | In-Settings per-application volume sliders (`pactl list/set-sink-input-volume`) |
| Brightness | Slider | `S_BRIGHT` | Existing brightnessctl / sysfs path |

Audio state is read from `pactl list sinks` / `pactl list sources` and
`pactl get-default-sink` / `get-default-source`. Monitor sources (`*.monitor`) are excluded from
the input list. Device descriptions are displayed with the raw device name as a secondary line.

#### Audio device list subpage

A generic in-Settings subpage holds a scrollable list of devices:

- current default device: accent-tinted row + check mark
- hover: subtle white wash
- click: set default sink/source via `pactl set-default-sink` / `set-default-source`
- Back / Esc returns to the Sound & Display category
- empty state: “No audio devices found”

### Appearance

Add a system toggle:

| Row | Kind | ID | Behavior |
|---|---|---|---|

Read on entering Settings with `gsettings get`; write optimistically on click and spawn
`gsettings set` detached.

### Folders

Add quick-open actions below the folder text fields:

| Row | Kind | ID | Behavior |
|---|---|---|---|
| Open wallpaper picker | Action | `A_OPEN_WALL` | Opens `St::Wallpaper` |
| Open GIF picker | Action | `A_OPEN_GIF` | Opens `St::GifPicker` |


### Desktop (new)

Runtime-only Hyprland controls on this Hyprland 0.57 (`hyprctl repl 'hl.config({...})'`); they are
not written to disk and reset on logout/reload.

| Row | Kind | ID | Behavior |
|---|---|---|---|
| Animations | Toggle | `T_ANIM` | `animations:enabled` |
| Blur | Toggle | `T_BLUR` | `decoration:blur:enabled` |
| Window gaps | Slider | `S_GAPS` | `general:gaps_out`, 0–40 px |
| Corner rounding | Slider | `S_ROUNDING` | `decoration:rounding`, 0–24 px |
| Border size | Slider | `S_BORDER` | `general:border_size`, 0–8 px |
| Active opacity | Slider | `S_ACTIVE_OPACITY` | `decoration:active_opacity`, 50–100% |
| Inactive opacity | Slider | `S_INACTIVE_OPACITY` | `decoration:inactive_opacity`, 20–100% |
| Pointer sensitivity | Slider | `S_POINTER_SENS` | `input:sensitivity`, -1.0 to +1.0 |
| Natural scrolling | Toggle | `T_NATURAL_SCROLL` | `input:touchpad:natural_scroll` |
| Tap to click | Toggle | `T_TAP_CLICK` | `input:touchpad:tap-to-click` |
| Keyboard repeat rate | Slider | `S_REPEAT_RATE` | `input:repeat_rate`, 10–80 Hz |
| Keyboard repeat delay | Slider | `S_REPEAT_DELAY` | `input:repeat_delay`, 200–800 ms |
| Cursor size | Slider | `S_CURSOR` | 16–48 px via gsettings + `hyprctl setcursor` |
| Cursor theme | Action | `A_CURSOR_THEME` | Opens in-Settings cursor theme list; applies gsettings + `hyprctl setcursor` |
| Icon theme | Action | `A_ICON_THEME` | Opens icon theme list; applies `gsettings icon-theme` |
| GTK theme | Action | `A_GTK_THEME` | Opens GTK theme list; applies `gsettings gtk-theme` |
| GTK dark style | Toggle | `T_GTK` | Sets `org.gnome.desktop.interface color-scheme` to `prefer-dark` / `default` |
| Install theme | Text | `X_THEME_INSTALL` | Local path or http(s) URL to an archive/folder; auto-detects cursor / icon / GTK and applies it |
| Default browser | Action | `A_DEFAULT_BROWSER` | Opens app picker; applies via `xdg-settings` / `xdg-mime` |
| File manager | Action | `A_FILE_MANAGER` | In-Settings picker; applies `xdg-mime default ... inode/directory` |
| Terminal | Action | `A_TERMINAL` | In-Settings picker; sets gsettings terminal exec command |
| Image viewer | Action | `A_IMAGE_VIEWER` | In-Settings picker; applies `xdg-mime default` for common image MIME types |
| Reload Hyprland config | Action | `A_HYPR_RELOAD` | `hyprctl reload` |

Read via `hyprctl getoption` over the Hyprland socket (handles `int:`, `bool:`, and 0.57's
`css gap data:` for `gaps_out`). Changes are applied optimistically through a short-lived
`hyprctl repl` thread; Settings refreshes the cached values while open.

### System Tray

- `X_TRAY_HIDDEN` text row edits the comma-separated hidden StatusNotifier item IDs
  (`config.tray_hidden`); applying it re-filters the tray immediately.

### Power

`T_POWER_SAVER` snapshots the current brightness, animation and blur state on enable, then lowers
screen brightness (at most 30%, half of the saved level, floor 18%) and turns off Hyprland
animations + blur. It also edits `~/.config/foot/foot.ini` `[colors-dark]` to `alpha=0.95` and
`blur=no` (backup kept in `foot.ini.island-powersaver.bak`) so transparent foot terminals stay
readable without blur; disabling restores the original file. Existing foot processes pick up the
new alpha on their next start. The battery info row shows an estimated time left from sysfs
`energy_now / power_now` while discharging.

| Row | Kind | ID | Behavior |
|---|---|---|---|
| Battery | Info | `I_BATTERY` | Read-only percentage, charging state or estimated time left / “No battery” |
| Battery health | Info | `I_BATTERY_HEALTH` | Health % and full / design capacity in Wh |
| Charge cycles | Info | `I_BATTERY_CYCLES` | Sysfs `cycle_count` |
| Power saver | Toggle | `T_POWER_SAVER` | Lower brightness to ≤30% and disable Hyprland animations + blur; restores previous values when off |
| Lock screen | Action | `A_LOCK` | `hyprlock` |
| Suspend | Action | `A_SUSPEND` | `systemctl suspend` |
| Power menu | Action | `A_POWER` | Opens the existing Power overlay |
| Restart | Action | `A_REBOOT` | Two-step confirm, then `systemctl reboot` |
| Power off | Action | `A_POWEROFF` | Two-step confirm, then `systemctl poweroff` |

Armed destructive rows show a red `Click again to confirm` value and red-tinted card. Arming
clears when changing category, opening a subpage, leaving Settings or pressing another action.

---

## Backend architecture

### `src/audio.rs`

New worker-backed module mirroring `net.rs`:

- `AudioDevice { name, desc }`
- `AudioState { sinks, sources, default_sink, default_source, mic_muted, available }`
- `parse_pactl_list()` (pure parser, unit-tested)
- `poll(tx)` reads full state and sends `AudioMsg::State`
- `set_default_sink(tx, name)` / `set_default_source(tx, name)`
- `toggle_mic_mute(tx)`
- each command runs in a short-lived thread and sends refreshed state back through calloop

All audio state lives in `Dash` so the Settings renderer reads it through `Ctx.dash`.

### `src/sys.rs`

Add small helpers for GTK color scheme:

- `read_gtk_dark() -> Option<bool>` using `gsettings get`
- `set_gtk_dark(bool)` using detached `gsettings set`

### App wiring

- add `AudioMsg` channel in `main` and handle `on_audio` (updates `dash.audio`, redraws while
  Settings is open)
- entering Settings: reset page/arming, read GTK state, poll audio, net status and BT, restart
  the 2 s `DashPoll` timer
- `DashPoll` while Settings is open: refresh audio + network every 5 ticks (10 s)
- `St::Settings` back handling:
  1. cancel text edit if active
  2. close audio device subpage if open
  3. return to Dashboard
- `Esc` follows the same order

## UI state additions (`Dash`)

```rust
pub enum SetPage { AudioOut, AudioIn }

pub struct Dash {
    // ...
    pub audio: crate::audio::AudioState,
    pub set_page: Option<SetPage>,
    pub set_armed: Option<u8>,
    pub gtk_dark: Option<bool>,
}
```

## Motion / appearance constraints

- Keep the existing 400 ms OutQuint state morph and dashboard pulse.
- Keep the 150 ms OutCubic micro-interaction tween on switches and sliders.
- No new timings are introduced.
- Text rows keep the existing clipped-to-viewport hit behavior; scrolling rows never cover the
  header.
- Subpage header reuses the same content header cover so scrolled device rows slide under it.

## Verification checklist

- `cargo test`
- `cargo build --release`
- unit tests:
  - config toggle round-trip includes DND / popup flags
  - audio parsers handle normal sinks/sources, descriptions and monitor filtering
  - settings map includes all 10 categories and new system rows
- visual render check of Notifications, Network, Sound & Display, audio device subpage and Power
  pages (no clipping / overlap).

---

## Implementation status

Implemented: Notifications page (DND, popup toggle, clear history), Network airplane mode +
disconnect Wi-Fi, Sound & Display audio device subpage + microphone mute, GTK dark style toggle,
Folders quick-open actions, Desktop runtime Hyprland controls, Power battery info + suspend /
system update checking/upgrading and left-side update bubble, restart / power off, microphone
volume, active connection summary, audio card profiles, per-app
volume sliders, in-Settings Bluetooth device manager, Wi-Fi detail IP/gateway/DNS, file manager /
terminal / image viewer defaults, timezone info + NTP toggle, clock seconds, clock date,
timer presets, music hover toggle, notification timeout, default browser picker, cursor size,
battery health/cycles, system info and dependency health page, global settings search, keyboard
navigation, per-page/all reset, additional Hyprland border/opacity/input controls,
cursor/icon/GTK theme pickers and theme installer, hidden tray app IDs, the `audio.rs` PipeWire
worker/polling backend, the smooth content-pane transition, and the floating rounded notch sidebar
rail.

## Theme installer

## Update authentication & live progress

Update auth is handled inside the island (`St::Updates`): the panel shows a masked password field
(typing/paste, Enter submits, Esc cancels) and feeds the password to `sudo -S -p '' pacman -Syu --noconfirm`
over stdin. This works without a running polkit agent (pkexec previously fell back to a terminal
prompt and failed). The worker streams stdout/stderr lines through `UpdateMsg::Progress`; the panel
and the Settings `Updates` info row display the latest line live. Pacman runs with
`--disable-download-timeout`, and download/network failures automatically retry up to three times
(resuming from the package cache); persistent failures show the actual pacman error instead of a
generic message. Auth failures re-open the
password prompt with an error; passwords are cleared immediately and never logged or stored.

The **Install theme** field accepts a local archive/folder path or an `http(s)` archive URL. The
background worker (`themes.rs`) downloads with `curl` (fallback `wget`), extracts with `tar` or
`unzip`, finds the extracted theme root (a folder with `cursors/`, `gtk-2.0/3.0/4.0/` or
`index.theme`) and auto-detects its type:

- cursor theme (`cursors/`) -> `~/.local/share/icons/<theme>`, applied via `gsettings` + `hyprctl setcursor`
- icon theme (`index.theme` + icon folders) -> `~/.local/share/icons/<theme>`, applied via `gsettings icon-theme`
- GTK theme (`gtk-3.0/` or `gtk-4.0/`) -> `~/.local/share/themes/<theme>`, applied via `gsettings gtk-theme`

Symlinks are preserved and the existing installed copy is replaced. Success refreshes the matching
picker and applies the theme live; failures are shown in the field.

## Navigation transition

Settings keeps the sidebar and panel background fully opaque while the content pane transitions:
the outgoing page clears quickly, then the incoming page fades and slides ~14 px in the
navigation direction using the existing 230 ms OutCubic `pulse`. Category order sets the
direction; opening an audio device subpage slides forward and closing it slides back.
