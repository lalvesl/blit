# RFC 0001 — Roadmap: web, platforms and accessibility

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | DRAFT                                    |
| **Area**       | whole workspace                          |
| **Branch**     | `rfc/roadmap`                            |
| **Depends on** | none                                     |
| **Created**    | 2026-12-08                               |

## Summary

Take blit from "Linux, macOS and Windows desktop plus terminal" to a GUI toolkit that
runs on the web (wasm), Windows, macOS, Linux, Android and iOS, with the input
and accessibility features users expect from a mainstream immediate-mode
toolkit: text, number and password fields that work with on-screen keyboards
and IMEs, keyboard navigation, screen readers and zoom. It also adds images,
SVG and video. This RFC orders the work into fourteen smaller RFCs, one branch
and one PR each.

## Motivation

### Why blit for the web

An experiment built the same "hello" UI four ways and measured the wasm after
`wasm-opt -Oz` (release profile: `opt-level=3`, `lto=fat`, `codegen-units=1`,
`panic=abort`, `strip`):

| Variant                                         | wasm-opt  | gzip    |
| ----------------------------------------------- | --------: | ------: |
| egui + glow                                     | 3.09 MB   | 1.18 MB |
| blit + CPU renderer + `blit-text-parley`        | 2.41 MB   | 954 KB  |
| blit + CPU renderer, no text                    | 362 KB    | 143 KB  |
| blit + CPU renderer + `TextSystem` over canvas 2D | 403 KB  | 161 KB  |

Text shaping and rasterisation (harfrust, skrifa, read-fonts, parley, swash)
plus the embedded font are ~85% of the binary. Delegating text to the
browser's canvas through blit's own `TextSystem` trait (`gui/src/text.rs`)
brings the whole UI to ~160 KB gzipped, about 7× smaller than egui. The
`blit-demo` dashboard was also ported to wasm on the CPU renderer as a
feasibility check (2.58 MB / 1.02 MB gzip with parley).

The guiding idea for the web follows from this: **let the browser do the heavy
lifting** — text, image decoding, SVG rasterisation, video decoding, input
methods, password managers, screen readers — and keep the wasm a layout,
interaction and compositing engine.

### What is missing today

Verified against upstream `0e2b4d8`:

| Area                      | State                                                                  |
| ------------------------- | ---------------------------------------------------------------------- |
| Web backend               | none; `desktop` covers Linux, macOS and Windows                         |
| Android, iOS, X11         | none; `desktop/Cargo.toml` enables wgpu `vulkan` (Linux), `metal` (macOS) and `dx12` (Windows), and Linux windowing is Wayland-only |
| Images                    | `Image` widget and `create_image` exist; no in-place update, no decoders |
| SVG, video                | none (a vector `path` primitive exists in `gui/src/path.rs`)          |
| Focus                     | focus on press/tap (`widget/src/interact/focus.rs`); `Key::Tab` is delivered but nothing moves focus |
| Text input                | caret, selection, clipboard on desktop; no password mode            |
| IME                       | `Ime::Commit` only (`desktop/src/event_loop.rs`); no preedit           |
| Selection outside inputs  | none                                                                   |
| Screen readers            | none                                                                   |
| Zoom / text scale         | scale factor follows the OS (`set_scale`); no user zoom, no text-only scale |
| Font fallback             | glyphs missing from registered fonts render as tofu (e.g. `●` on wasm) |
| System preferences        | none (reduced motion, contrast, colour scheme)                         |
| Embedding (e.g. Bevy)     | `blit-wgpu` takes an external device/queue, but owns its command encoder and requires a linear target |

## Design principles

1. **The core stays `no_std` and dependency-free.** New cross-platform
   concepts (semantics, focus order, text scale) are plain data in `blit`,
   `gui` or `widget`. Platform glue lives in platform crates.
2. **One platform crate per host.** `desktop` grows into the native host for
   all five OSes (RFC 0012 decides whether to rename it); a new `web` crate
   (`blit-web`) holds everything browser-specific.
3. **On the web, delegate to the browser** behind blit's existing traits
   (`TextSystem`, and the new image loader), so the same widgets run unchanged.
4. **Everything works on the CPU renderer.** wgpu is an optional accelerator,
   never a requirement — that is what keeps embedded and small-wasm targets
   viable.
5. **Every feature ships with tests** in the style already used
   (`blit/tests`, `gui/cpu/src/test.rs`, `widget` unit tests).

## The items

| RFC  | Title                         | Branch                     | Base branch            | Also needs |
| ---- | ----------------------------- | -------------------------- | ---------------------- | ---------- |
| 0002 | Mutable images                | `feat/image-mutable`       | `rfc/roadmap`          | —          |
| 0003 | Image loading (PNG/JPEG/SVG)  | `feat/image-loader`        | `feat/image-mutable`   | —          |
| 0004 | Web platform crate            | `feat/web-platform`        | `rfc/roadmap`          | —          |
| 0005 | Video                         | `feat/video`               | `feat/image-mutable`   | 0004       |
| 0006 | Semantic tree                 | `feat/semantics`           | `rfc/roadmap`          | —          |
| 0007 | Keyboard navigation           | `feat/focus-navigation`    | `feat/semantics`       | —          |
| 0008 | Text editing                  | `feat/text-editing`        | `rfc/roadmap`          | —          |
| 0009 | AccessKit on native           | `feat/accesskit`           | `feat/semantics`       | —          |
| 0010 | Web accessibility             | `feat/web-a11y`            | `feat/web-platform`    | 0006       |
| 0011 | Zoom and text scale           | `feat/zoom`                | `rfc/roadmap`          | —          |
| 0012 | Platform targets              | `feat/platform-targets`    | `rfc/roadmap`          | —          |
| 0013 | System preferences            | `feat/system-preferences`  | `rfc/roadmap`          | —          |
| 0014 | Font fallback                 | `feat/font-fallback`       | `rfc/roadmap`          | —          |
| 0015 | wgpu `render_into`            | `feat/wgpu-render-into`    | `rfc/roadmap`          | —          |

"Also needs" marks a second parent that git cannot express: the branch is
based on one parent and rebased onto `master` once the other has merged.

```mermaid
graph TD
    R[0001 roadmap] --> IM[0002 mutable images]
    IM --> IL[0003 image loading]
    IM --> V[0005 video]
    R --> W[0004 web platform]
    W -.-> V
    W --> WA[0010 web a11y]
    R --> S[0006 semantic tree]
    S --> K[0007 keyboard navigation]
    S --> AK[0009 AccessKit native]
    S -.-> WA
    R --> TE[0008 text editing]
    R --> Z[0011 zoom & text scale]
    R --> PT[0012 platform targets]
    R --> SP[0013 system preferences]
    R --> FF[0014 font fallback]
    R --> RI[0015 wgpu render_into]
```

### Suggested order

- **Wave 0:** 0001.
- **Wave 1, in parallel:** 0006 semantic tree first (it shapes how every
  widget is written, so the earlier it lands the fewer widgets are revisited),
  then 0002, 0004, 0008, 0011, 0014; 0012, 0013 and 0015 whenever there is
  capacity.
- **Wave 2:** 0003, 0007, 0009.
- **Wave 3:** 0005, 0010.

## Workflow: stacked PRs

1. Each branch's **first commit is its RFC**. The PR opens as a design review;
   implementation commits follow on the same branch.
2. A PR targets its **base branch** from the table, so its diff shows only its
   own work.
3. When a base merges, retarget the child PR to `master` (GitHub does this
   automatically if the merged branch is deleted) and rebase:
   `git rebase --onto master <old-base> <branch>`.
4. The RFC index in `rfcs/README.md` already lists every RFC, so sibling
   branches never touch the same lines; a PR only flips its own status.

## Out of scope

- **Bevy integration itself.** 0015 only adds the hook a Bevy render node
  needs. Note that a Bevy web build is already many megabytes, so the size
  argument above does not apply there.
- **Terminal backend** (`tui`): unchanged, but core changes must keep it
  compiling and its tests green.

## Known issues, not scheduled

**Horizontal 1 px settle jitter.** On the CPU renderer, an element that moves
a long way can visibly hop by one pixel horizontally while settling. It
persists with a critically damped spring and a large rest distance, so it is
not spring overshoot. Leads:

- `Rect::to_physical` (`blit/src/geometry.rs`) floors `x`/`y` and ceils
  `right`/`bottom`, so a fractional origin can change the width by one pixel.
- Straight edges of rectangles (rounded ones included) and clips
  (`gui/cpu/src/strategy/clip.rs`) have no fractional coverage; only corner
  arcs are anti-aliased (`gui/cpu/src/raster/rectangle.rs`).
- Text quantises x to ¼ px with `round` and y to whole pixels
  (`gui/text-parley/src/lib.rs`), so text and its box snap at different
  thresholds.

A future RFC should pick one snapping rule (snap the origin, keep the width)
and apply it to boxes, clips and text together.

## Done when

- [ ] Every RFC in the table is `IMPLEMENTED` or explicitly `REJECTED`.
- [ ] A single example runs on web, Windows, macOS, Linux, Android and iOS.
- [ ] That example is usable with keyboard only and with a screen reader on
      at least one native OS and the web.

## Integration status

`integration/all` merges every roadmap branch (0002 to 0016) and wires the pieces that were written against each other's
interfaces before they existed.

Done:

- 0008 text editing and 0004 web: the web host drives its hidden text field from `Tree::text_input()` (inputmode, caret,
  value and selection), a password uses an `<input type=password>` that never receives its text, and the 0010 rule that a
  mirror input owns focus stays. `WebContext::text_field`, `TextField`, `InputMode` and `EnterKey` of the web crate are
  gone. Input method preedit reaches the widget as `Input::Composition`.
- 0008 password and 0006 semantics: a password `TextInput` sets `SemanticState::PASSWORD` and no value, so 0009 and 0010
  announce a password field and never read the secret.
- 0011 zoom and 0004 web: `CanvasText` honours `set_text_scale`, and the web host keeps `Scales` on `WebContext`
  (`physical = devicePixelRatio * zoom`, text scale to the text system, pointer conversion divides by it).
- 0013 preferences and 0004 web: reduced motion, color scheme and contrast come from `matchMedia`, sent as
  `Input::Preferences` at startup and from the change listeners of the queries.
- 0003 image loading and 0004 web: `WebContext::load_image` decodes with `createImageBitmap`, `OffscreenCanvas` and
  `getImageData` behind `ImageLoader`, and a finished decode wakes the frame loop. Verified in headless chromium by the
  `hello` example, which loads a 2x2 bmp from a data url.

Not done:

- Web: ctrl and plus, minus, zero zoom controls and pinch zoom (0011), and text scale from the preference (the web
  preference is always `1.0`).
- Web: an app hook to override the preferences, like `Application::preferences` on the desktop.
- Web image loader: svg (a blob without a size does not decode in browsers), the size hint, a cache with `trim`, and
  `copyExternalImageToTexture` for wgpu.
- Web: a password manager or screen reader test of the password field, and Firefox, Safari and mobile browsers.
- 0014 canvas fallback fonts through `FontFace` (`CanvasText` still uses one css font stack).
- The android, x11 and wayland apps of 0016 were not run on the integrated tree.
