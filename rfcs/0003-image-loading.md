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

- [x] `ImageLoader` trait in `gui`, native implementation crate.
- [ ] Web implementation in `blit-web` (lands with or after 0004; not part of this branch).
- [x] SVG → path build helper with a test icon set.
- [x] Example: PNG, JPEG, an SVG at two zoom levels, and a path icon.
- [ ] wasm size of the example measured with and without the native decoders (skipped: the native crate is for desktop; the web build uses the browser decoder, so there is nothing to compare until 0004).

## Implementation notes

- **The design block above changed.** `load` returns an `ImageTicket`, not an
  `ImageHandle`, and `poll` takes `&mut dyn ImageSink`. Reason: an
  `ImageHandle` has a fixed size and 0002 makes a size change a new handle, not
  an update. A decode only knows its size when it finishes, so a placeholder
  handle could never be updated into the real image (`ImageError::Mismatch`),
  and guessing a size from a hint is wrong for PNG and JPEG. Rejected:
  placeholder handle with a mutable size (breaks 0002's rule that the handle
  owns the texture size and the renderer's damage and atlas logic), and making
  `ImageHandle` itself an indirection (every `Image` hash and patch would
  have to resolve it each frame). The ticket is the indirection instead: a
  shared cell, `Pending` then `Ready(ImageHandle)` or `Failed(LoadError)`.
  Apps draw nothing (or their own placeholder) until `ticket.handle()` is
  `Some`. Consequently the sink only needs `create_image`; `update_image` is
  not used by the loader. It stays useful for animated sources later.
- **Sink.** `blit_gui::loader::ImageSink` is implemented by the CPU and wgpu
  `Renderer`s and, because the orphan rule forbids a blanket impl, by the
  `blit_desktop::GraphicsSink` adapter around any `GraphicsBackend`. `no_std`
  is kept: `gui` only gained the traits and `ImageTicket` (`Rc<RefCell<_>>`).
- **Native loader** (`gui/image-native`, package `blit-image-native`): a fixed
  pool of `min(available_parallelism, 4)` workers over a shared job queue,
  results over an `mpsc` channel, `poll` creates the images on the caller's
  thread. A panicking decoder is caught and fails the ticket with
  `LoadError::Invalid`; decoded images above 2^26 pixels fail with
  `LoadError::TooLarge` (checked from the header, before allocating). PNG decodes to `Luma8`, `Rgb8` or `Rgba8`
  (straight alpha; gray+alpha is expanded, 16-bit is cut to 8); JPEG to `Rgb8`;
  SVG to `Rgba8Premultiplied`. `ImageSource::Url` is a file path here. Features:
  `png`, `jpeg` (default), `svg` (off by default; the workspace example enables
  it so the tests cover it). Format is detected by content, not extension.
- **SVG** is scaled to fit inside `SizeHint::physical`, keeping aspect ratio
  (no hint: natural size), capped at 8192 px on the long side. The hint is
  rounded up to a multiple of 16 physical pixels per side before rasterising,
  so continuous zoom does not rasterise at every step. No fonts are
  loaded, so `<text>` is not drawn. Re-rasterise on a zoom or scale change by
  loading again with the new physical size.
- **Cache** keys `(source, size)`. Byte sources hit by `Rc::ptr_eq` first (no
  hashing); otherwise a hash plus a full byte comparison, so there are no
  collisions. The size is part of the key only for SVG (bytes sniffed, urls by
  extension, case-insensitive, ignoring `?` and `#`), so a PNG loaded with any
  hint returns the same ticket. Entries live until `Loader::trim()` drops those
  no `ImageTicket` clone refers to; call it once per frame or after a zoom
  change. Failed loads are retried by the next `load`.
- **`ImageSource::Bytes` stays `Rc<[u8]>`** (the trait is `no_std` and the web
  loader has no threads); the native loader copies the bytes once per cache
  miss to hand them to a worker, small next to decoding. `Arc` would remove
  the copy but force atomics on every `no_std` user.
- **Waking.** `Loader::new(waker)` takes a `Fn() + Send + Sync` called from a
  worker whenever a result is queued; `Loader::default()` has none and the host
  must poll. The example passes `proxy.send_event(())`, which makes the desktop
  loop run `input` and build a frame, and that frame polls. The web loader needs
  the same: its `createImageBitmap` promise callback should request an
  animation frame.
- **Build-time paths** (`gui/svg-path`, package `blit-svg-path`, plain `std`,
  no dependencies): `generate(name, svg)` returns Rust source with
  `NAME_VERBS`, `NAME_POINTS` and `NAME_VIEW_BOX`, meant for `build.rs` plus
  `include!`. Supports `M L H V C S Q T Z` absolute and relative, implicit
  repeats and compact numbers. Arcs, other shapes, transforms and styling are
  not supported; see the crate docs. Points stay in view box units; the
  example maps them to the paint area. wgpu does not draw paths yet, so the
  example paints the icon on the CPU backend only.
- **Web** is not implemented here. 0004's crate should implement `ImageLoader`
  with `createImageBitmap` and resolve tickets from its own `poll`; the trait
  and ticket are `no_std` and carry no thread assumptions. wgpu on the web can
  create the image straight from a bitmap through its own sink.
- `tiny-skia` appears twice in `Cargo.lock` (0.11 and 0.12) only through
  `resvg` behind the `svg` feature.
- Example: `cargo run -p blit-demo --example loader-demo` (also with
  `--no-default-features --features wgpu`); compiled and clippy-clean, not run
  (no display).

## Remaining

- Web loader (0004).
- wasm size comparison.
- **Test images are generated, not committed.** `gui/image-native/tests/support`
  builds pixels from a seeded splitmix64 generator and encodes them at test
  time with the dev-dependencies `png` and `jpeg-encoder` (the `zune-*`
  crates only decode). PNG tests compare the decoded pixels with the generated
  ones exactly; JPEG tests compare with a mean and worst-case tolerance. The
  file path test writes the bytes to a temp file that is removed afterwards.
  Heavy cases decode generated 3840x2160 PNG and JPEG images, and the size
  guard is exercised by patching the dimensions in a tiny generated PNG (with
  a recomputed header checksum) and JPEG, so nothing large is allocated. The
  encoders and decoders are built with `opt-level = 3` through
  `[profile.dev.package.*]` in the workspace manifest, which brings the 4K
  tests from about 8 s to about 2 s each in a debug build. Only `icon.svg`
  (text) remains under `tests/fixtures`. The loader example
  encodes its PNG and JPEG at startup with the same two crates (dev-dependencies of the examples package).
