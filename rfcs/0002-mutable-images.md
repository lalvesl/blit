# RFC 0002 — Mutable images

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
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

- Should `ImagePixels::Static` images be updatable, or rejected with an error?

## Done when

- [ ] `update_image` and `update_image_region` on CPU, wgpu and `desktop`.
- [ ] Test: updating a visible image damages exactly its patches (CPU).
- [ ] Test: wgpu image updated in place keeps its handle id and renders the new pixels.
- [ ] An example animates an image by updating it every frame.
