# RFC 0004 — Web platform crate

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | new `web` crate (`blit-web`) |
| **Branch**     | `feat/web-platform` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Add `blit-web`: the browser host for blit, the counterpart of `desktop`. It
owns the canvas, the frame loop, input, device pixel ratio, presentation, and
the browser-backed `TextSystem`. It starts from the proven pieces of the
`blit-demo` wasm port and the canvas text experiment.

## Motivation

There is no web backend. A port of `blit-demo` to wasm showed every piece is
feasible on the CPU renderer, but it lives in an app, not in blit, and uses
parley (≈2 MB of the wasm). A `TextSystem` built on canvas 2D brought a text
UI to ~160 KB gzipped.

## Design

```rust
pub fn run(canvas: HtmlCanvasElement, config: WebConfig, app: impl FnMut(Ui<'_, WebContext>));

pub struct WebConfig {
    pub text: TextBackend,          // Canvas (default) or Custom(Box<dyn TextSystem>)
    pub fonts: Vec<FontSource>,     // registered with `FontFace` for canvas text
    pub background: Color,
}
```

**Frame loop.** `requestAnimationFrame` while animating or dirty;
`setTimeout` for blit timers; idle otherwise.

**Presentation (CPU).** Render into the CPU surface and `putImageData` only
the union of damaged rects.

**Scale.** `devicePixelRatio`, re-read on `resize` and through
`ResizeObserver` (`device-pixel-content-box` where supported), and on a
`matchMedia("(resolution: …dppx)")` change so a DPR change without a resize
(moving between monitors, browser zoom) is caught.

**Input.** Pointer events (mouse, touch, pen unified, with pointer capture),
wheel with line/page delta modes, keyboard. Text and IME go through a
**hidden `<textarea>`** that holds focus whenever a blit text input is
focused: this is what opens the on-screen keyboard on phones and lets IMEs,
autocorrect and dictation work. `inputmode` and `enterkeyhint` follow the
focused field (numeric keypad for number fields). It is positioned at the
caret so IME candidate windows appear in the right place.

**Clipboard.** `navigator.clipboard` for write; paste from the `paste` event
(reading needs a user gesture).

**Canvas `TextSystem`.** `measureText` for layout, `OffscreenCanvas` +
`getImageData` → `Alpha8` for rasterisation, cached per word and physical size
(`GlyphKey.glyph` = word id, `GlyphKey.size` = physical size).

**Time.** `web-time` replaces `std::time` behind `cfg(target_arch = "wasm32")`.

## Alternatives considered

- **Splitting text into a second wasm module.** Does not reduce what is
  downloaded; rejected.
- **Static SDF/MSDF atlas.** Kept as an option for embedded and native, not
  needed on the web where canvas text is free.

## Open questions

- Ship parley as an optional `TextBackend` for pixel-identical text across
  platforms, at ~2 MB?
- Multiple canvases per page: one `run` each, or one host?

## Done when

- [ ] `blit-web` crate builds for `wasm32-unknown-unknown` in the flake.
- [ ] An example runs in Chromium, Firefox and Safari: text, scrolling, a
      text field with IME and on-screen keyboard (Android Chrome, iOS Safari).
- [ ] Gzipped size of a text example reported in the PR (target ≲ 200 KB).
- [ ] DPR change without resize is handled.
