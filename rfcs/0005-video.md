# RFC 0005 — Video

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | IMPLEMENTED                              |
| **Area**       | `gui`, `web`, `desktop`                  |
| **Branch**     | `feat/video` (base `feat/image-mutable`) |
| **Depends on** | 0002, 0004                               |
| **Created**    | 2026-12-08                               |

## Summary

A `Video` widget that reserves an area and shows frames from a source the
host provides. On the web, by default, a real `<video>` element is
positioned over the area; frames can alternatively be copied into an image.
On native, the app feeds decoded frames through `update_image` (0002); blit
does not decode video.

## Motivation

No video support exists. Decoding video in wasm is out of the question for
size, and copying a 1080p RGBA frame (≈8 MB) from JS into wasm and through the
CPU compositor every frame is too expensive at 60 fps.

## Design

```rust
pub struct Video { source: VideoHandle, fit: ImageFit, mode: VideoMode }

pub enum VideoMode {
    /// web: a DOM <video> placed over the widget's area, hardware decoded
    Overlay,
    /// frames are copied into an image and composited like any other
    Composited,
}
```

- **Overlay (web default).** blit reports the widget's final rect and clip to
  the host each frame; `blit-web` positions the `<video>` with CSS. Cheap and
  hardware-decoded. Limitation: blit cannot paint over the video and the clip
  is a rectangle only (rounded corners via CSS `border-radius`).
- **Composited.** `requestVideoFrameCallback` → `drawImage` → `getImageData` →
  `update_image`. Correct layering and clipping; fine for small videos.
- **wgpu on the web (later).** `importExternalTexture` gives zero-copy frames
  with correct layering.
- **Native.** `VideoHandle` wraps an `ImageHandle`; the app decodes (ffmpeg,
  GStreamer, platform APIs) and calls `update_image`.

Playback controls are ordinary widgets calling methods on `VideoHandle`
(play, pause, seek, mute) that the host forwards to the element.

## Open questions

- Overlay mode needs the host to know z-order. Allow a transparent second
  canvas above the video for overlaid controls?

## Done when

- [x] Web example with Overlay and Composited modes side by side (`web/examples/video.rs`, page `web/video.html`).
- [x] Native example feeding generated frames (`examples/video.rs`).
- [x] Measured CPU cost of Composited mode at 480p and 1080p, see Implementation notes.

## Implementation notes

- **Widget.** `blit_gui::video::{Video, VideoHandle, VideoMode}`. `Video` is sized like an `Image` of the
  handle's frame size and defaults to `ImageFit::Contain` and `VideoMode::Overlay`. Its paint callback asks
  the context through a new provided method, `blit_gui::Context::place_video(video, area, fit, mode) -> bool`.
  A host that shows the video itself returns true and nothing is painted; the default returns false and the
  widget paints the handle's image like an `Image`. Hence native (CPU, wgpu, desktop) needs no code and
  Overlay falls back to Composited there. A new paint command was rejected: every backend, including the
  `desktop` forwarding impls, would have had to implement it, and the web context's blanket `Paint<T>`
  forwarding could not override it.
- **Handle.** `VideoHandle` wraps the `ImageHandle` and shared state (`Rc` of cells, `no_std`). The app calls
  `play`, `pause`, `seek`, `set_muted`, `set_volume`, `set_looping`; the host applies them (a revision
  counter tells it that something changed, `take_seek` hands over the pending seek) and reports back with
  `report(position, duration, ended)`, read through `position`, `duration`, `is_ended`. Controls do not wake
  the host: from outside a build, request a frame. Playing an ended video seeks to 0 first.
- **Native.** The app decodes and calls `update_image` on `handle.image()`, as `examples/video.rs` does with a
  generated pattern at 30 frames per second and a clock it advances itself. Compiled for the CPU and wgpu
  features and run for 10 seconds on this machine without a crash, but not inspected visually.
- **Web, Overlay.** `WebContext::create_video(HtmlVideoElement, Size<u32>)` registers an element the page
  already configured (`src`, `srcObject`, ...); the size is the frame size and natural size. After painting
  each frame the host sets the element's CSS: `position: absolute` (inside a positioned parent of the canvas, so it scrolls with it) or `fixed` (otherwise) at the
  widget's area (content box of the canvas plus logical-to-css scale), `object-fit` from the fit, `pointer-events: none` so blit keeps the input, and a
  `clip-path: inset(... round ...)` for the intersection of all clips in force at paint time. The host tracks
  that stack itself (`web/src/video.rs`, unit tested), a corner is rounded by the clips whose own corner is the visible one (both edges coincide), the
  largest radius wins, otherwise it is square. Elements of widgets that were not painted are hidden with `visibility`, and
  an element whose handle was dropped is paused, emptied of its source and listeners and removed from the page.
  CSS transforms on the canvas or its ancestors are not followed.
- **Web, Composited.** For a video painted in Composited mode the host arms `requestVideoFrameCallback`
  (`requestAnimationFrame` where it is missing), draws the element into an `OffscreenCanvas` of the frame
  size (`willReadFrequently`), reads it with `getImageData` into a reused buffer (straight alpha, `Rgba8`) and calls `update_image_region`, then wakes the frame
  loop. It rearms until a frame paints the video in another mode or not at all, and copies once when it
  starts, since a paused video presents no new frame. Frames are stretched to the declared size, which cannot follow `videoWidth`/`videoHeight` because an image cannot be resized, so the size should have the video's aspect ratio. Where `requestVideoFrameCallback` is missing a frame is copied only when `currentTime` moved.
- **Controls.** Forwarded to the element when their revision changes: play (a rejected promise is ignored),
  pause, seek, muted, volume, loop. Position and duration are read back every frame, and `loadedmetadata`,
  `durationchange`, `timeupdate`, `play`, `pause`, `ended`, `seeked`, `volumechange` and `error` wake the frame
  loop, so a player shows the time at about 4 Hz while idle.
- **Example.** `web/video.html` builds a moving 30 fps source with a canvas and `captureStream`, so no media is
  committed; a file input or `?src=` replaces it. `web/build.sh video` builds it. Verified with headless
  Chromium 152 and a screenshot: both modes show the stream, the Overlay is clipped by the rounded stage, the
  label painted by blit shows over the composited video only.
- **Measured** (headless Chromium 152 without a GPU, 30 fps source scaled into the frame size, two videos on
  screen, 10 s per run, two runs each, time taken inside the `requestVideoFrameCallback` callbacks, which
  hold the draw, `getImageData` and `update_image`):

  | composited frame | per frame | share of one core at 30 fps |
  | ---------------- | --------- | --------------------------- |
  | 854 x 480        | 6.5 ms    | 19 %                        |
  | 1920 x 1080      | 21.5 ms   | 65 %                        |

  The full blit frame (build, CPU render, upload; 49 to 59 per second) cost 2.5 to 3 ms each. Figures were re-measured after the buffer reuse change (first run: 6.3 ms and 23 ms). At
  60 fps the copy cost doubles, and 1080p composited is not viable on this software path. With GPU canvases
  `getImageData` stalls on a readback, so a real device can differ in either direction. The Overlay costs blit
  nothing per frame.

## Open questions / future work

- Open question unanswered: a transparent second canvas above the video for controls over an Overlay video.
- wgpu on the web with `importExternalTexture` does not exist yet, and `desktop` has no overlay.
