# RFC 0015 — wgpu render_into for embedding (e.g. Bevy)

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | IMPLEMENTED                              |
| **Area**       | `gui/gpu` (`blit-wgpu`) |
| **Branch**     | `feat/wgpu-render-into` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Let `blit-wgpu` record into a caller-owned command encoder and texture view,
so an engine (Bevy, or any wgpu app) can run blit as one pass of its own
frame — UI over a game, or UI drawn onto a texture inside a 3D scene.

## Motivation

`Renderer::new(device, queue, format, text, config)` already takes an
external device and queue, and `render(&wgpu::Texture)` draws into any
texture — the right shape for embedding. Two things stand in the way:

- `render` creates its own `CommandEncoder` and calls `queue.submit` itself
  (`gui/gpu/src/lib.rs`), so it cannot be a node in an engine's render graph.
- `Renderer::new` asserts a linear (non-sRGB) target format, while engines
  usually present to sRGB surfaces.

## Design

```rust
impl Renderer {
    /// records this frame's passes into `encoder`, drawing into `view`;
    /// the caller submits
    pub fn render_into(&mut self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, size: Size<u32>);
}
```

- `render` becomes a thin wrapper: create encoder, `render_into`, submit.
- Uploads that today go through `queue.write_*` stay on the queue (they are
  ordered before the caller's submit).
- Document the linear-target requirement and the recommended pattern:
  render into an `Rgba8Unorm` texture, then let the engine composite it as an
  image or UI node — which also covers UI on 3D surfaces.
- Input translation and the Bevy plugin itself are **out of scope**; they
  belong in a separate crate (`bevy_blit`), which must pin the same wgpu
  major version as Bevy.

## Done when

- [x] `render_into` with a test rendering through a caller encoder.
- [x] An example drawing blit into a texture then compositing it in a
      plain-wgpu scene.

## Implementation notes

- `render_into(encoder, view, size)` records every pass (output pass, effect
  snapshot copies, present pass) into the caller's encoder. Only a view is
  needed: effect copies read renderer-owned textures, never the target.
  `view.texture().format()` is asserted equal to the renderer format.
- `render` and `render_profiled` share a private wrapper that creates the
  encoder, calls the same recording path, resolves timestamps and submits.
- Timestamps: `render_into` does not record GPU pass timestamps. Resolving
  them needs the caller's submit to be observed, which the renderer cannot
  see, so profiling stays on `render_profiled`.
- Uploads stay on `queue.write_*`; wgpu applies them before the next submit,
  so the caller's submit sees them. The encoder must be submitted before the
  next `render_into` (frame buffers are rewritten).
- Compositing: the format must be linear. The example
  (`examples/wgpu_embed.rs`, feature `wgpu`) renders into an `Rgba8Unorm`
  texture and composites it with a premultiplied-alpha pass onto an sRGB
  surface through a linear view (`view_formats`), so pixels are copied
  without a second gamma encode.
- Tested by `render_into_matches_render` in `gui/gpu/tests/native.rs`
  (pixel-identical readback against `render`, run on a real Vulkan adapter).
  The example is compile-checked only, not run (no window).
