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

- [x] `blit-web` crate builds for `wasm32-unknown-unknown` in the flake.
- [ ] An example runs in Chromium, Firefox and Safari: text, scrolling, a
      text field with IME and on-screen keyboard (Android Chrome, iOS Safari).
      Only desktop Chromium was available: text, scrolling, typing, a
      composition commit and paste work there, see Remaining.
- [x] Gzipped size of a text example reported in the PR (target ≲ 200 KB):
      185 KB, see Implementation notes.
- [x] DPR change without resize is handled.

## Implementation notes

What was built (`web/`, package `blit-web`):

- `run(canvas, WebConfig, app) -> Result<(), JsValue>` where `app` is
  `FnMut(Ui<'_, WebContext>)`. The `Application` trait and typestates of the
  older API are gone, so the closure replaces `Application::build`.
  `WebConfig` also carries the CPU `RendererConfig`; `fonts` are `FontSource`s
  (family, bytes, `font-weight` descriptor, italic) registered through
  `FontFace`, backing `FontId(n)` by index. A font that finishes loading
  re-measures and redraws the text.
- `WebContext` is the counterpart of `DesktopContext<cpu::Backend>`: CPU
  renderer on a `VecBuffer`, `blit_widget::Clipboard`, `create_image`.
- Frames: `requestAnimationFrame` while something is pending, a `setTimeout`
  for the next blit timer, nothing when idle (0 frames in 1 s measured in
  Chromium). Pointer down and up build their frame inside the event, which is
  what lets a browser open the on-screen keyboard.
- Text input is not discoverable from the widgets today, so the focused field is
  reported by the app with `WebContext::text_field(TextField { area, caret,
  mode, enter })` and drives the hidden `<textarea>` (position at the caret,
  `inputmode`, `enterkeyhint`). The example computes the caret with the text
  system's `caret_rect`. RFC 0008 should replace this with a hook the widget
  calls itself.
- Edits arrive through `beforeinput`: text is pushed as `Input::Text`, and a
  soft keyboard's backspace, delete and enter, which report no usable
  `keydown`, become key presses. Composition is committed at `compositionend`.
- Apple platforms: command acts as control, because the shared keymap binds
  shortcuts to control (`cfg!(target_os = "macos")` is false on wasm).
- The canvas text system lays out whitespace-separated words, preserving runs of
  spaces and `\n` so carets and selections in text fields are right, and
  supports word and character wrap. Rasterisation unit is the word, as
  designed. Run ids are content hashes so display-list comparison between
  frames stays stable, and runs unused for a frame are dropped like in the
  parley backend. The line layout is browser-independent and unit tested.
  Limits: no shaping across words, rich-text spans only recolor, ellipsis
  clips. Carets and selections come from prefix measurements at the logical
  size while words rasterize at size times scale, so a fractional scale can
  drift them by about a pixel.
- The device pixel ratio is read every frame, observed through
  `ResizeObserver` (`device-pixel-content-box` where present, otherwise css
  size times ratio) and a one-shot `matchMedia("(resolution: …dppx)")` listener
  that re-arms itself.

Size of the example (`web/build.sh`, release with `lto=fat`, `panic=abort`,
`codegen-units=1`, `wasm-opt -Oz`; it has a scroll area, two text inputs and
buttons, so it is larger than the "hello" of RFC 0001):

| `opt-level`                 | wasm-opt | gzip   |
| --------------------------- | -------: | -----: |
| `z` (default of the script) | 430 KB   | 185 KB |
| `s`                         | 480 KB   | 203 KB |
| `3`                         | 568 KB   | 228 KB |

Deviations and surprises:

- `flake.lock`: nixpkgs was updated. The pinned one shipped `wasm-bindgen-cli`
  0.2.121, but wgpu 30 forces the `wasm-bindgen` crate to at least 0.2.127 and
  the CLI must match the crate exactly. `blit-web` pins `=0.2.130`, the
  version in the new nixpkgs; `Cargo.lock` moved `wasm-bindgen`, `web-sys`,
  `js-sys` and `wasm-bindgen-futures` along with it.
- `.cargo/config.toml` sets `-C target-cpu=native` for every target; the wasm
  build ignores it with a flood of LLVM warnings. `web/build.sh` overrides
  `RUSTFLAGS`; add `-C target-feature=+simd128` there for the faster SIMD paths.
- `navigator.clipboard` is behind web-sys' unstable cfg, so it is reached through
  `js_sys::Reflect`.
- On non-wasm targets `blit-web` compiles only its browser independent modules
  (layout, key mapping, context types) so the workspace gate stays green.

Verified in headless Chromium with a script driving the page and the DevTools
protocol: click, typing through `char`/`insertText` events, an IME composition
commit, paste, wheel scrolling, zero idle frames, canvas resize on a DPR change.
The DPR check used a stubbed `matchMedia`, because DevTools device emulation
changes `devicePixelRatio` without firing media query events.

## Remaining

- Firefox and Safari, and Android Chrome and iOS Safari with real on-screen
  keyboards, were not available. Composition has no preedit display (needs RFC
  0008) and Gboard-style per-word composition therefore commits late. Safari
  can report a composition's text twice, which is untested.
- A text widget cannot report itself to the host yet, see above.
- Listeners are never removed (`Closure::forget`), so a canvas cannot be torn down, and
  there is one canvas per page.
- `beforeinput` types that are swallowed without effect: `historyUndo`/`historyRedo`,
  `insertFromPaste` (the `paste` event handles it), `deleteSoftLine*`, `deleteHardLine*`,
  `deleteByCut`, `deleteByDrag`. Word deletes map to ctrl and backspace or delete.
- The CPU renderer's glyph cache is a byte-weighted `DeferredCache` that evicts by capacity.
  Word ids are never reused, so a dead id only costs cache space until evicted.
- Password fields, multiple canvases per page, a parley `TextBackend` and a
  fallback copy path without `navigator.clipboard` are not done.
