# RFC 0003 — Image loading: PNG, JPEG and SVG

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `gui`, new loader crates, `web` (0004) |
| **Branch**     | `feat/image-loader` (base `feat/image-mutable`) |
| **Depends on** | 0002 |
| **Created**    | 2026-12-08                               |

## Summary

Add an `ImageLoader` trait, shaped like `TextSystem`, that turns encoded
bytes (PNG, JPEG, SVG) into `ImageData`. Native implementations decode in
Rust; the web implementation uses the browser, so no decoder ships in the
wasm. Icons are handled at build time by converting SVG to blit paths.

## Motivation

The `Image` widget (`gui/src/image.rs`) already draws with fit, nine-slice,
tiling and colorize, but only from raw pixels. Every app has to bring its own
decoder, and on the web a decoder is pure dead weight: the browser already
has one.

## Design

```rust
pub trait ImageLoader {
    /// starts decoding; the handle is valid immediately and shows nothing
    /// (or a placeholder) until the pixels arrive
    fn load(&mut self, source: ImageSource, hint: SizeHint) -> ImageHandle;
    /// called once per frame by the host to deliver finished decodes
    fn poll(&mut self, renderer: &mut dyn ImageSink);
}

pub enum ImageSource { Bytes(Rc<[u8]>), Url(String) }
pub struct SizeHint { pub physical: Option<Size<u32>> } // SVG raster size
```

Loading is asynchronous on every platform because it is on the web; the
handle is created up front and filled through `update_image` (0002).

**Implementations**

| Crate                  | PNG / JPEG                         | SVG                                         |
| ---------------------- | ---------------------------------- | ------------------------------------------- |
| `blit-image-native`    | `zune-png`, `zune-jpeg` (features) | `resvg`, behind a feature                   |
| `blit-web` (0004)      | `createImageBitmap` → `OffscreenCanvas` → `getImageData` (`Rgba8`, not premultiplied) | `<img src=svg>` → `createImageBitmap` at the hinted size |

**SVG raster cache.** SVG is rasterised at physical size; the loader keys
results by `(source, size)` and re-rasterises when the scale factor changes
(zoom, 0011), the same way text keys glyphs by physical size.

**Icons at build time.** A small build helper converts simple SVG icons to
`gui::path` commands. Icons then scale perfectly, cost no runtime decoding
and need no loader at all. Recommended for UI icon sets.

## Platform notes

- Web readback (`getImageData`) passes through anti-fingerprinting in some
  browsers (Brave Shields adds faint noise). Invisible on photos, possibly
  visible on pixel-art icons — another reason to prefer build-time paths for
  icons. With the wgpu backend on the web, `copyExternalImageToTexture`
  avoids readback entirely.

## Alternatives considered

- **The `image` crate.** Larger and pulls in formats we do not need; `zune-*`
  with only PNG and JPEG is smaller.
- **Synchronous `load`.** Impossible on the web without blocking.

## Done when

- [ ] `ImageLoader` trait in `gui`, native implementation crate.
- [ ] Web implementation in `blit-web` (lands with or after 0004).
- [ ] SVG → path build helper with a test icon set.
- [ ] Example: PNG, JPEG, an SVG at two zoom levels, and a path icon.
- [ ] wasm size of the example measured with and without the native decoders.
