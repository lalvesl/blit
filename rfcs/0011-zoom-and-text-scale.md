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

- [ ] `Scales` exposed on all hosts, with keyboard bindings for zoom. (desktop done, web host not in this branch)
- [ ] Text scale applied through `TextSystem`, demo audited at 1.5 and 2.0. (applied and tested on a representative tree, the demo itself is not audited)
- [ ] Image/SVG re-rasterisation on zoom works with 0003. (0003 is not in this branch)

## Implementation notes

- `blit_gui::scale::Scales { zoom, text }` is shared by all hosts. `physical(os)`
  is `os * zoom`; `sanitized(min, max)` replaces non finite or non positive
  values with 1 and clamps. Hosts accept 0.25 to 8.
- **Text scale lives in `TextSystem`** (`set_text_scale` / `text_scale`) and is
  multiplied into font sizes and absolute line heights when a run is registered
  (`rich_text`), including per span overrides. Alternatives: scaling in the
  `Text` widget would miss `RichText`, `TextInput` and custom `FrameText`
  producers, and scaling the physical scale would grow everything. Because the
  scaled size is part of the source cache key, measurement, wrapping, carets,
  hit testing and `GlyphKey.size` all agree with no further plumbing, and a
  change never serves stale layouts. Runs registered before a change keep their
  old size, so a host applies a new text scale between frames and requests one.
  Relative line heights and `OpticalSize::Fixed` are not scaled.
- Ctrl+`0` reset is new behaviour; the zoom keys are still forwarded to the app.
  Inputs queued before a zoom key in the same batch keep coordinates computed at
  the old scale for one frame.
- **Desktop.** `DesktopContext` has `scales: Scales` and
  `zoom_controls: ZoomControls { enabled, step, min, max }`. The app may write
  `scales` at any time (also before the first frame); the runner applies it at
  the start of the next frame (`GraphicsBackend::set_scale(os * zoom)` and
  `set_text_scale`) and requests a redraw. Defaults: Ctrl+`=`/`+` in, Ctrl+`-`
  out (step 0.25, 0.5 to 4), Ctrl+`0` resets zoom; set `enabled = false` to
  handle the keys in the app. The key is still delivered to the app. Pointer,
  touch and frame size conversions use `os * zoom`, so input stays correct.
  The text scale never changes input coordinates.
- Tests: `text_scale_reflows_widgets_without_clipping_text` (cpu) renders a
  flex tree of headings, a wrapped paragraph, a row and multiline text at
  1.0, 1.5 and 2.0, asserts each node box holds the measured text, that every
  inked pixel lies inside a node box and that heights and line counts grow;
  `text_scale_multiplies_sizes_before_shaping` (text-parley); zoom key and
  pointer conversion tests in `desktop`.
- **Web host (RFC 0004).** It should keep `Scales` on its context and apply
  `physical = devicePixelRatio * zoom` to the canvas backing size, `set_scale`
  and pointer conversion (`offsetX * dpr / physical`, that is css pixels
  divided by `zoom`), call `text().set_text_scale(text)`, and not bind
  Ctrl+`=`/`-`/`0` by default because the browser owns them (zoom through the
  browser changes `devicePixelRatio`, which already works). Expose the same
  `ZoomControls` for apps that want in-page zoom.
- **System preferences (RFC 0013)** provide the initial `text` (and `zoom`)
  value and updates; hosts should write them into `Scales` at startup and on
  change. This RFC only defines where they land.

## Remaining

- Web host `Scales` support (needs RFC 0004).
- Audit the demo at 1.5 and 2.0; only a representative tree is tested here.
  Widgets with fixed pixel heights around text are not in this crate set.
- Image/SVG re-rasterisation on zoom with RFC 0003 (renderers already
  invalidate everything when the scale changes).
- Pinch-zoom is not implemented: winit's `PinchGesture` is touchpad-only on
  macOS and touch pinch needs two-finger tracking in the runner.
- A host and the app may both write `scales`; there is no change notification
  for scales changed by the zoom keys other than reading `DesktopContext::scales`
  each frame.
