# island-shell

A dynamic island and Waybar-inspired top bar for Hyprland, written in pure Rust.

One immediate-mode renderer paints the whole shell with `tiny-skia` into a single
Wayland layer surface: animated pill, dropdowns, notifications, a full control
center, calendar and notes, media player, lyrics, spectrum visualizer, timers,
app launcher, wallpaper picker, tray, update bubble, and a configurable
multi-preset appearance.

![Floating Bar](docs/screenshots/floating-bar.png)

## Appearance presets

| Preset | Preview | Description |
|---|---|---|
| **Classic** | ![Classic](docs/screenshots/classic-resting.png) | A floating, centered pill with the QML-style 400 ms OutQuint morph. |
| **Classic calendar** | ![Calendar](docs/screenshots/classic-calendar.png) | Calendar, notes and upcoming events. |
| **Classic dashboard** | ![Dashboard](docs/screenshots/classic-dashboard.png) | Wi-Fi, Bluetooth, brightness and volume control center. |
| **Notch / Curved Notch** | ![Curved Notch](docs/screenshots/curved-notch-dashboard.png) | A macOS-style notch attached to the top edge, with flared shoulders. |
| **Top Bar** | ![Top Bar](docs/screenshots/bar-resting.png) | A full-width Waybar-inspired strip with modules and attached dropdowns. |
| **Floating Bar** | ![Floating Bar](docs/screenshots/floating-bar.png) | A translucent floating capsule with a center clock tab. |

Switch presets live with the Settings UI or IPC:

```sh
island-shell ipc nextAppearance
island-shell ipc setAppearance classic|notch|curved-notch|bar|floating-bar
```

## Features

- **Dynamic island states**: clock, compact/expanded media, lyrics pill, real
  audio spectrum visualizer (`cava`), timers and the omni media strip.
- **Dashboard**: Wi-Fi, Bluetooth, brightness and volume controls with live
  sliders and per-app audio devices.
- **Notifications**: D-Bus notification server, toast pills and a scrolling
  notification center with DND and popup toggles.
- **Calendar and notes**: month view, upcoming events and a local note editor.
- **Media**: MPRIS control, album art, liked tracks, timeline scrubbing,
  synced lyrics via `lyricsmpris`, and `cava` spectrum bars.
- **Settings**: a full in-island control center for appearance, system,
  network, audio, desktop, Hyprland keybinds, themes and updates.
- **Top Bar modules**: workspaces, media/lyrics pills, centered clock, volume,
  brightness, battery, notifications, timer, updates and tray.
- **App launcher**: searchable app grid for the Top Bar and a horizontal
  carousel for Classic/Notch.
- **Wallpaper & GIF pickers**: cover-flow browser with low-memory thumbnails.
- **System tray**: StatusNotifier host with menus, tooltips and scroll.
- **Updates**: update counter bubble and a password-prompted `pacman -Syu`.
- **Animations**: interruptible 400 ms OutQuint morphs, content cross-fades,
  critically damped shell springs, and slow-motion debugging via
  `ISLAND_ANIM_SPEED=0.2`.

## Build

```sh
cargo build --release
```

The binary is `target/release/island-shell`.

### Requirements

- Hyprland (Wayland layer-shell)
- Inter font (fallback to DejaVu / Liberation / Noto)
- Runtime tools as needed: `cava`, `lyricsmpris`, `nmcli`, `bluetoothctl`,
  `wpctl`, `pactl`, `brightnessctl`, `wl-copy`/`wl-paste`, `curl` or `wget`
- `libxkbcommon` at build time

## Run

```sh
./target/release/island-shell
```

Add it to Hyprland:

```ini
exec-once = /path/to/island-shell
bind = SUPER, C, exec, /path/to/island-shell ipc toggleOmniCalendar
```

The layer rule `custom-island` should set `blur = false` and `no_anim = true`
(see `CLAUDE.md` for details).

## IPC

Send commands to the running shell:

```sh
island-shell ipc <command>
```

Common commands:

| Command | Action |
|---|---|
| `toggleOmniCalendar`, `openOmniCalendar`, `closeOmniCalendar` | Open or close calendar |
| `toggleDashboard`, `openDashboard`, `closeDashboard` | Control center |
| `toggleMusic`, `openMusic`, `closeMusic` | Media player |
| `toggleVisualizer`, `openVisualizer`, `closeVisualizer` | Spectrum pill |
| `toggleTimerSetup`, `toggleTimer`, `cancelTimer` | Timer |
| `toggleAppLauncher`, `openAppLauncher`, `closeAppLauncher` | Launcher |
| `toggleNotifications`, `openNotifications`, `closeNotifications` | Notification center |
| `nextAppearance`, `setAppearance <preset>`, `appearance` | Appearance |
| `toggleLike`, `isLiked` | Liked tracks |
| `close` | Return to the resting island |

## Configuration

Settings are stored in `~/.config/island-shell/config.json` and reload within
two seconds when edited externally. Favorites are kept in
`~/.config/island-shell/favorites.json`.

## Architecture

- `src/main.rs` — Wayland client, surfaces, frame loop, IPC, app state
- `src/island.rs` — immediate-mode island drawing and motion
- `src/appearance.rs` — presets, shell shapes and morph geometry
- `src/motion.rs` — Tween/Spring primitives and easing curves
- `src/gfx.rs` — tiny-skia drawing, text shaping and transforms
- `src/bar_ui.rs`, `src/start_ui.rs`, `src/cal_ui.rs`, `src/settings_ui.rs` —
  specialized views
- `src/mpris.rs`, `lyrics.rs`, `vis.rs`, `tray.rs`, `wallpaper.rs`,
  `gifpicker.rs`, `updates.rs` — system integrations

## Notes

See `CLAUDE.md` for the detailed motion contract, performance notes and every
stage of the implementation.
