# RFC 0002 — Mutable images

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | IMPLEMENTED                                |
| **Area**       | `gui`, `gui/cpu`, `gui/gpu`, `desktop` |
| **Branch**     | `feat/image-mutable` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Let an existing `ImageHandle` receive new pixels — whole or a sub-rectangle —
without creating a new image. This is the base for images that arrive after
first paint (0003), video frames (0005) and SVG re-rasterised at a new scale.

## Motivation

`create_image(ImageData) -> ImageHandle` exists in the CPU renderer
(`gui/cpu/src/lib.rs`, `gui/cpu/src/render.rs`), the wgpu renderer
(`gui/gpu/src/lib.rs`) and `desktop` (`GraphicsBackend::create_image`).
Release is already handled: handles are `Rc`-counted and a dropped image stays
valid until the frame ends (`dropped_image_remains_valid_until_frame_end`).
What is missing is in-place update. Today a changing image means a new handle
every frame, a new texture allocation on wgpu, and a damage region the CPU
renderer cannot narrow.

## Design

```rust
impl Renderer {
    /// replaces all pixels; size and format must match the original
    pub fn update_image(&mut self, image: &ImageHandle, data: ImageData) -> Result<(), ImageError>;

    /// replaces the pixels inside `region` (source pixel coordinates)
    pub fn update_image_region(
        &mut self,
        image: &ImageHandle,
        region: Rect<u32>,
        pixels: &[u8],
        stride_bytes: usize,
    ) -> Result<(), ImageError>;
}
```

- Same methods on the CPU and wgpu renderers and on `desktop`'s
  `GraphicsBackend`; the web host (0004) forwards to the CPU renderer.
- The handle keeps its id, so `Image` widgets that already hold it repaint
  without being rebuilt. An update bumps a per-image generation; display-list
  comparison includes it, so the area showing the image is marked damaged.
- CPU: copy into the stored buffer; damage = union of on-screen patches.
- wgpu: `queue.write_texture` on the existing texture/atlas region.
- Resizing an image is not an update: create a new handle.

## Alternatives considered

- **Make `ImageHandle` hold `RefCell` pixels the widget can mutate.** Rejected:
  the renderer owns GPU resources, so the write has to go through it.
- **Explicit `remove_image`.** Not needed; dropping the last handle already
  releases it.

## Open questions

None.

## Done when

- [x] `update_image` and `update_image_region` on CPU, wgpu and `desktop`.
- [x] Test: updating a visible image damages exactly its patches (CPU).
- [x] Test: wgpu image updated in place keeps its handle id and renders the new pixels.
- [x] An example animates an image by updating it every frame.

## Implementation notes

- **Static pixels** are updatable. `update_image` takes the new `ImageData` as is.
  `update_image_region` copies a `Static` buffer to owned storage on the first
  write (CPU only; wgpu keeps no CPU copy).
- **Errors** are `ImageError`: `Unknown` (no such live image), `Unsupported` (the shared empty
  texture used for images larger than the device limit), `Mismatch` (size, format
  or texture rectangle differ), `OutOfBounds`, `InvalidData` (geometry, stride or slice too
  small; full updates use `ImageData::try_validate` and never panic). `ImageLayout` in `blit-gui` holds the shared checks.
- **Generation.** The shared `ImageHandle` counts updates, but a shared counter
  cannot tell the previous display list from the current one, so each renderer
  copies it into `Image::generation` (an opaque `ImageGeneration`, set through the
  hidden `Image::recorded`) when painting. It is part of `Hash` and
  `PartialEq`, which makes both damage trackers see the change. Consequence: call
  an update before painting the frame. An update after paint but before render
  is drawn in that frame but damaged one frame late: the recorded generation is
  stale, so the area is not marked until the next frame.
- **CPU damage** is exactly the on-screen patches of the image (tested with
  tile size 1 and the command tracker). Updating re-scans the whole image for
  alpha spans and opacity, even for a region update: the spans are per row, but
  the opaque flags are image-wide and a fully opaque image stores no rows, so a
  partial rescan would need extra bookkeeping. Cost is O(image) per update.
- Handles are arena indices; a handle from another renderer is not detected.
- `blit-gui::Image` has a new `generation` field of the opaque type `ImageGeneration`; its builder setter exists but users cannot construct a meaningful value.
- Region updates on images whose texture rectangle does not start at (0, 0) are tested on CPU and wgpu.
- The web host (0004) does not exist yet; it forwards to the CPU renderer.
- wgpu in-place update is verified by `gui/gpu/tests/image_update.rs`, which
  renders and reads back. It runs on a Vulkan adapter when one exists (it did on
  the development machine) and returns early otherwise; the validation test in
  `gui/gpu/src/test.rs` uses the noop device and always runs.
- Example: `examples/image.rs` (`cargo run -p blit-demo --example image-demo`,
  also with `--no-default-features --features wgpu`); only compiled, not run.
