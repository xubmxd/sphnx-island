# island-shell (stage 6)

Pure Wayland client: smithay-client-toolkit + tiny-skia + ab_glyph.

Build: `cargo build --release`  -> `target/release/island-shell`
Run:   `./island-shell`
IPC:   `island-shell ipc toggleOmniCalendar` (nextIsland, previousIsland, openOmniCalendar, closeOmniCalendar, close, omniDebug)
       Appearance: `island-shell ipc nextAppearance`, `setAppearance <classic|notch|curved-notch|bar|floating-bar>`,
       `appearance` (prints the current preset slug)

Hyprland:
  exec-once = /path/to/island-shell
  bind = SUPER, C, exec, /path/to/island-shell ipc toggleOmniCalendar

Needs font file: Inter (Inter-Regular.ttf / Inter-Bold.ttf) or DejaVu/Liberation fallback.

Stage 2: notifications (D-Bus server, pill, expanded, center).
Stop mako/dunst first (only one daemon can own org.freedesktop.Notifications).
IPC adds: expandNotification, dismissNotification, openNotifications, closeNotifications,
          toggleNotifications, clearNotifications.

Stage 3: MPRIS (polling thread), omni media strip, omni-expanded, music-compact/expanded
(hover expands), album art (file:// directly, http(s) via external `curl`).
IPC adds: toggleMusic, openMusic, closeMusic, openOmniMedia, closeOmniMedia, toggleOmniMedia.
Visualizer pill (`Sel::Visualizer`): a visualizer only - 18 bars of the real audio spectrum, no
artwork or text - in the swipe / nextIsland rotation while a track plays. The bars come from an
external `cava` process (a runtime dependency) that only runs while the pill is on screen.
Toggle it in Settings (`islands.visualizer`).
IPC adds: toggleVisualizer, openVisualizer, closeVisualizer.

Stage 4: volume/brightness OSD (pactl subscribe + wpctl, sysfs backlight), keyboard input,
power menu (hyprlock / systemctl), app launcher (favorites in ~/.cache/quickshell_favorites.txt,
Ctrl+F stars, right-click stars; PNG icons only).
Needs: libxkbcommon at build time, wpctl, pactl. IPC adds: togglePower/openPower/closePower,
toggleAppLauncher/openAppLauncher/closeAppLauncher.

Stage 5: timer (setup with keyboard fields, compact pill, expanded view, floating ring bubble).
IPC adds: toggleTimerSetup, openTimerSetup, toggleTimer, cancelTimer.
Text tuning: ISLAND_TEXT_GAMMA=0.55 ./island-shell

Stage 6: dashboard (click idle/omni island, or `ipc toggleDashboard`):
  Wi-Fi (nmcli), Bluetooth (bluetoothctl), brightness (brightnessctl) and volume sliders.
Needs at runtime: nmcli, bluetoothctl, brightnessctl, wpctl.

Settings (gear at the dashboard's top right): islands (omni/music/visualizer/lyrics/timer), pywal colours
(on = `~/.cache/wal/colors.json`, off = the Tide Island fallback palette), 24-hour clock, tray icons,
wallpaper and GIF folders. Changes apply live and are saved to
`~/.config/island-shell/config.json`; editing that file by hand reloads within 2 seconds.
The clock island / dashboard clock follow the 24-hour flag immediately.

Wallpaper thumbnails are decoded at thumbnail size (JPEG DCT scaling, streamed PNG) to keep
RSS low while browsing; see CLAUDE.md.
