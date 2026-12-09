# RFC 0005 — Video

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `gui`, `web`, `desktop` |
| **Branch**     | `feat/video` (base `feat/image-mutable`) |
| **Depends on** | 0002, 0004 |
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

- [ ] Web example with Overlay and Composited modes side by side.
- [ ] Native example feeding generated frames.
- [ ] Measured CPU cost of Composited mode at 480p and 1080p in the PR.
