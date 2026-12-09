# RFC 0011 — Zoom and text scale

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `blit`, `gui`, `desktop`, `web` |
| **Branch**     | `feat/zoom` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Two independent scales: **zoom**, which enlarges everything, and **text
scale**, which enlarges only text and lets layout reflow. Both follow the
operating system and can be set by the app.

## Motivation

The scale factor follows the OS (`GraphicsBackend::set_scale` in `desktop`),
and since layout is in logical units and text is rasterised at physical size
(`GlyphKey.size`), the engine already supports arbitrary scales. What is
missing is a user-facing control and a separate text scale, which is what
"larger text" accessibility settings (Windows text size, macOS, Android font
scale, iOS Dynamic Type) require.

## Design

```rust
pub struct Scales {
    pub zoom: f32,       // app/user zoom, multiplied with the OS scale factor
    pub text: f32,       // multiplied into every font size before shaping
}
```

- **Zoom.** Physical scale = OS scale × zoom. Hosts bind Ctrl+= / Ctrl+- /
  Ctrl+0 by default (configurable). On the web, browser zoom already changes
  `devicePixelRatio` and is handled by 0004; app zoom stacks on top.
- **Text scale.** Applied in the text path so measurements grow and layouts
  reflow. Widgets must not hard-code heights that clip text: built-in widgets
  are audited, and a test renders the demo at text scale 2.0 and checks that
  no text is clipped.
- **Initial values** come from the OS where available (0013).
- Pinch-zoom on touch is a gesture that drives `zoom`, off by default.

## Done when

- [ ] `Scales` exposed on all hosts, with keyboard bindings for zoom.
- [ ] Text scale applied through `TextSystem`, demo audited at 1.5 and 2.0.
- [ ] Image/SVG re-rasterisation on zoom works with 0003.
