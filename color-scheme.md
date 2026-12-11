# Color Scheme — Tide Island Fallback

A static fallback palette for the Dynamic Island when **Pywal colors are disabled**.

The palette is based on the shared `StyleTokens` used by [Tide Island](https://github.com/enhaoswen/Tide-island), specifically `backend/StyleTokensBackend.cpp`. The goal is to reproduce its restrained dark-glass appearance: charcoal surfaces, soft white text, fine translucent borders, and a small amount of blue for interactive emphasis.

> **Implementation note:** these are Tide Island's source-defined color tokens. The final appearance of its panels also depends on configured background opacity, compositor blur, and the content behind the surface. Do not treat every translucent token as an opaque RGB color.

## 1. Core palette

### Surfaces

| Token | Hex | Intended use |
|---|---:|---|
| `panel` | `#202125` | Main island / expanded panel background. Apply your configured island opacity separately. |
| `surfaceBorder` | `#26FFFFFF` | Thin, subtle outer border around glass surfaces (about 15% white alpha). |
| `surfaceHighlight` | `#0CFFFFFF` | Very faint inner/top highlight (about 5% white alpha). |
| `module` | `#303136` | Standard inner module, tile, or grouped content surface. |
| `moduleHover` | `#3A3B40` | Hovered module surface. |
| `track` | `#242529` | Progress track, slider background, or low-emphasis rail. |
| `cardFillActive` | `#26272B` | Selected/active card fill. |
| `cardFillHover` | `#222327` | Hovered card fill. |
| `connectivityCard` | `#343437` | Connectivity/control-center card. |
| `connectivityCardHover` | `#3A3A3D` | Hovered connectivity card. |
| `prompt` | `#323236` | Prompt, popover, or confirmation surface. |
| `input` | `#212226` | Text field or editable input background. |
| `inputBorder` | `#3F4046` | Input outline. |
| `secondaryButton` | `#4A4B50` | Secondary button background. |

### Text

| Token | Hex | Intended use |
|---|---:|---|
| `textPrimary` | `#F5F5F7` | Default readable text, labels, icons, and values. |
| `textPrimaryBright` | `#F7F8FB` | High-emphasis headings or the most important value. |
| `textSecondary` | `#B6B6BF` | Supporting text and secondary labels. |
| `textMuted` | `#ACADB6` | Muted descriptions and metadata. |
| `textSoft` | `#9DA0A8` | Low-emphasis supporting text. |
| `textTertiary` | `#7F828A` | Tertiary labels and less prominent metadata. |
| `textDisabled` | `#878A92` | Disabled text. |
| `textSubtle` | `#8F9198` | Subtle hints and captions. |
| `textDim` | `#B5B7BF` | Dimmed-but-readable text. |

### Accent and status

| Token | Hex | Intended use |
|---|---:|---|
| `accent` | `#0A84FF` | Primary interactive accent: selected state, active indicator, progress, and key action. |
| `accentPressed` | `#0066D6` | Pressed/active accent state. |
| `accentSoft` | `#6EA8FF` | Softer blue accent for secondary emphasis. |
| `success` | `#34C759` | Successful state / positive status. |
| `warning` | `#FFCC00` | Warning state. |
| `danger` | `#FF3B30` | Destructive action or critical state. |
| `error` | `#FF7C72` | Error feedback and validation message. |

### Controls and buttons

| Token | Hex | Intended use |
|---|---:|---|
| `disabledControl` | `#868991` | Disabled control glyphs or outlines. |
| `switchOff` | `#63656C` | Off-state switch track. |
| `buttonFill` | `#F5F5F7` | High-emphasis/light button fill. |
| `buttonFillHover` | `#FFFFFF` | Hover state for a light button. |
| `buttonFillPressed` | `#E9E9EC` | Pressed state for a light button. |
| `black` | `#000000` | Black foreground/background utility color where explicitly needed. |
| `white` | `#FFFFFF` | White foreground utility color. |
| `clearBlack` | `#00000000` | Fully transparent black overlay. |
| `transparent` | `transparent` | Fully transparent surface. |

### Workspace overview

These tokens are useful if your island has a large workspace/overview panel or layered cards.

| Token | Hex | Intended use |
|---|---:|---|
| `overviewCard` | `#EE17181B` | Nearly opaque dark overview card (ARGB). |
| `overviewBorder` | `#33FFFFFF` | Outer overview-card border (about 20% white alpha). |
| `overviewInnerBorder` | `#12FFFFFF` | Inner hairline (about 7% white alpha). |
| `workspaceCell` | `#FF202226` | Default workspace tile (opaque ARGB). |
| `workspaceCellHover` | `#FF2B2D34` | Hovered workspace tile (opaque ARGB). |
| `workspaceCellBorder` | `#1EFFFFFF` | Default workspace-tile border (about 12% white alpha). |
| `workspaceCellBorderHover` | `#66D9F6FF` | Highlighted workspace-tile border (about 40% alpha). |
| `workspaceOverlay` | `#42070B10` | Dark overlay over workspace previews (about 26% alpha). |
| `workspaceOverlayHover` | `#280D131A` | Hover overlay (about 16% alpha). |
| `workspaceActiveBorder` | `#73D4FF` | Active workspace outline / indicator. |

## 2. Recommended visual hierarchy

Use the palette in layers rather than applying the same dark color to every element:

1. **Island shell:** `panel` (`#202125`) with a thin `surfaceBorder` outline. Keep the shell translucent when your compositor blur is enabled.
2. **Inner modules:** use `module` for regular content blocks. Reserve `moduleHover` for pointer hover; use `cardFillActive` for selected items.
3. **Nested cards:** use `connectivityCard` for control/setting cards and `prompt` for dialogs or prompts. Use `input` plus `inputBorder` for editable fields.
4. **Typography:** use `textPrimary` for the main content, `textSecondary` for supporting content, and `textTertiary` / `textSubtle` for quiet metadata. Keep disabled text distinct with `textDisabled`.
5. **Accent:** use `accent` sparingly. It should identify an action, active state, progress, or selection—not become the background color of every icon or label.
6. **Status:** use the semantic `success`, `warning`, `danger`, and `error` colors only when the UI is communicating those states.

## 3. Surface and transparency behaviour

- The panel token is a dark charcoal (`#202125`), not pure black. Keep that slight warmth/neutrality; avoid replacing it with `#000000`.
- Use `surfaceBorder` as a subtle light outline. Avoid a bright, high-contrast border around the entire capsule.
- Use `surfaceHighlight` as a faint sheen, not a second visible border.
- Preserve the alpha channel in tokens such as `#26FFFFFF`, `#EE17181B`, and `#73D4FF`. They are intentionally translucent.
- In Tide Island's main capsule, the panel RGB is combined with the configured island background opacity. For your implementation, keep the base panel color and user opacity as separate values rather than permanently baking the opacity into the hex code.
- Blur is a visual enhancement, not a dependency: without compositor blur, the dark tinted surfaces and subtle outlines should still look intentional.

**Hex format:** Tide Island's C++ source passes these values to `QColor`. For 8-digit Qt hex values, the format is `#AARRGGBB` (alpha first), not CSS `#RRGGBBAA`. Keep this convention if you copy the values into Qt/QML code.

## 4. Suggested fallback token object

Keep one centralized palette object and have UI components read from it. The naming below is a suggested app-side mapping; it is not a file copied from Tide Island.

```js
const tidePalette = {
  // Main surfaces
  background: "#202125",
  surfaceBorder: "#26FFFFFF",
  surfaceHighlight: "#0CFFFFFF",
  module: "#303136",
  moduleHover: "#3A3B40",
  track: "#242529",
  card: "#26272B",
  cardHover: "#222327",
  prompt: "#323236",
  input: "#212226",
  inputBorder: "#3F4046",
  secondaryButton: "#4A4B50",

  // Text
  text: "#F5F5F7",
  textBright: "#F7F8FB",
  textSecondary: "#B6B6BF",
  textMuted: "#ACADB6",
  textSoft: "#9DA0A8",
  textTertiary: "#7F828A",
  textDisabled: "#878A92",
  textSubtle: "#8F9198",
  textDim: "#B5B7BF",

  // Accent and status
  accent: "#0A84FF",
  accentPressed: "#0066D6",
  accentSoft: "#6EA8FF",
  success: "#34C759",
  warning: "#FFCC00",
  danger: "#FF3B30",
  error: "#FF7C72",

  // Controls
  disabledControl: "#868991",
  switchOff: "#63656C",
  buttonFill: "#F5F5F7",
  buttonFillHover: "#FFFFFF",
  buttonFillPressed: "#E9E9EC",
};
```

The workspace-overview tokens are listed in the table above and can be added to this object only if your Dynamic Island needs that view.

## 5. Pywal toggle integration

Treat Pywal and Tide as two palette providers feeding the same semantic token names:

```js
function resolvePalette(pywalEnabled, pywalPalette) {
  return pywalEnabled ? pywalPalette : tidePalette;
}
```

Recommended behaviour:

- **Pywal enabled:** resolve semantic colors from the currently generated Pywal palette.
- **Pywal disabled:** use the fixed Tide palette in this document.
- **Toggle changed:** update the active palette as one operation so the capsule, expanded panel, modules, text, controls, and badges change together.
- **Persistence:** persist only the preference (for example, `usePywalColors`). The fallback palette should remain a constant, not be regenerated from the wallpaper.
- **Avoid mixed themes:** do not let individual components independently decide whether Pywal is enabled. Resolve the palette once, then pass or expose those semantic tokens everywhere.

The resolver is illustrative pseudocode; adapt it to the state/configuration pattern already used in your project.

## 6. Source references

- [Tide Island repository](https://github.com/enhaoswen/Tide-island)
- [StyleTokensBackend.cpp — source of the exact color values](https://github.com/enhaoswen/Tide-island/blob/main/backend/StyleTokensBackend.cpp)
- [StyleTokensBackend.h — exposed token names](https://github.com/enhaoswen/Tide-island/blob/main/backend/StyleTokensBackend.h)
- [DynamicIslandWindow.qml — panel opacity, border, and surface usage](https://github.com/enhaoswen/Tide-island/blob/main/DynamicIslandWindow.qml)

The linked repository's README notes that development has moved to a newer Tide Island repository. This document intentionally follows the older Quickshell/QML repository URL you supplied.
