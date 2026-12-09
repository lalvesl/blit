# RFC 0012 — Platform targets: Android, iOS, X11, WebGPU

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `desktop`, `gui/gpu`, `flake.nix`, CI |
| **Branch**     | `feat/platform-targets` (base `rfc/roadmap`) |
| **Depends on** | 0001 |
| **Created**    | 2026-12-08                               |

## Summary

Extend `desktop` from Linux (Wayland), macOS and Windows to X11, Android
and iOS, and enable the wgpu backends each target needs, including WebGPU and
WebGL2 for the web.

## Motivation

`desktop` describes itself as "desktop backend for blit on linux, macos, and
windows"; `desktop/Cargo.toml` enables wgpu `vulkan` on Linux, `metal` on macOS
and `dx12` on Windows (Windows support landed upstream in `6b0efb2`).
wgpu abstracts every graphics API, but only compiles the backends whose
features are on. On Linux, winit and softbuffer are built with Wayland
features only, so X11 sessions are not supported either.

## Design

| Target   | Window/input | wgpu features             | CPU presentation |
| -------- | ------------ | ------------------------- | ---------------- |
| Linux    | winit (Wayland + X11) | `vulkan` (+ `gles` fallback) | softbuffer |
| macOS    | winit        | `metal`                   | softbuffer       |
| Windows  | winit (done) | `dx12` (done; `vulkan` optional) | softbuffer (done) |
| Android  | winit (`android-activity`) | `vulkan`, `gles` fallback | softbuffer |
| iOS      | winit        | `metal`                   | softbuffer       |
| Web      | `blit-web` (0004) | `webgpu`, `webgl` fallback | `putImageData` |

- **Rename** `desktop` → `native` (keeping a deprecated `blit-desktop`
  re-export for one release), since it will cover phones.
- **Mobile lifecycle.** Handle suspend/resume and surface loss (Android
  destroys the surface on background); recreate graphics on resume — the
  `GraphicsBackend::resume/suspend` hooks already exist.
- **Safe areas** (notches, home indicator) exposed as insets on the root.
- **On-screen keyboard.** Show/hide when a text input gains/loses focus;
  shrink or scroll the layout by the keyboard's inset.
- **CI.** Cross-compile checks for every target; run tests on Linux,
  Windows, macOS.

## Done when

- [ ] Demo runs on X11, Android and iOS (wgpu and CPU).
- [ ] wgpu on the web through `blit-web` with WebGPU and a WebGL2 fallback.
- [ ] Mobile: background/foreground cycle, rotation, safe areas, keyboard inset.

## Implementation notes

What landed on `feat/platform-targets`:

- **X11.** `desktop` builds winit and softbuffer with `x11` (and `x11-dlopen`)
  next to Wayland, so one binary runs in either session. The clipboard is still
  Wayland only (`smithay-clipboard`); on X11 copy/paste are no-ops (documented on `DesktopContext`, and a
  message is printed once at startup). `x11-clipboard` or `arboard` are the
  candidates for a follow-up; neither is in the lockfile yet.
- **GL fallback.** The `gles` feature of `blit-desktop` turns on wgpu's `gles`
  and adds `Backends::GL` next to Vulkan on Linux and Android. Vulkan stays the
  default and the first choice.
- **Android and iOS compile.** Target sections in `desktop/Cargo.toml` enable
  winit `android-native-activity` (no Java needed) and wgpu `vulkan` on
  Android, wgpu `metal` on iOS. Android apps are a `cdylib` exporting
  `android_main` and calling `blit_desktop::run_android`, which hands the
  `AndroidApp` to the event loop. winit has no pumped event loop on iOS, so
  `Session` is unavailable there and `run` starts the loop and creates the
  window on the first `resumed`. Both targets have a no-op clipboard.
- **Lifecycle.** The RFC assumed `GraphicsBackend::suspend/resume` existed; they
  did not. They are now default methods, implemented by the wgpu and CPU
  backends: `suspend` drops the surface, `resume` recreates it and the event loop
  resizes. The event loop calls them from winit `suspended`/`resumed` and skips
  rendering while suspended. Verified by compilation only.
- **Safe areas and keyboard.** `DesktopContext::safe_area` (`Sides<f32>`) and
  `keyboard_inset` are public fields, zero by default. winit 0.30 exposes
  neither safe-area insets nor keyboard height on any platform, so a host that
  can read them (JNI on Android, UIKit on iOS) writes them in. Layout use of the
  insets is not wired. `DesktopContext::set_soft_keyboard(bool)` calls winit
  `set_ime_allowed`, which is what raises and hides the on-screen keyboard on
  Android and iOS. Widgets do not call it yet; text inputs should on focus change.
- **CI script.** `scripts/check-targets.sh` runs `cargo check` of `blit-desktop`
  for Linux, Android, iOS, macOS and Windows (gnu and msvc). It needs no SDK or
  NDK because `check` does not link. The `cross` devshell (`nix develop .#cross`)
  carries the rust-std of each target through fenix; `default` stays host-only.

Verification split: all cross targets were type-checked only. X11 was exercised
by running the CPU demo for a few seconds with `WAYLAND_DISPLAY` unset on this
Wayland machine (Xwayland). No Android, iOS, macOS or Windows binary was run.

### Rename `desktop` to `native` (proposal, not done)

Mobile makes `desktop` a misnomer. Plan for a follow-up branch, kept out of this
one because it touches every crate and example and would conflict with parallel
work:

1. Create the crate `blit-native` (directory `native/`) by `git mv`.
2. Keep `blit-desktop` as a thin crate whose only content is
   `#[deprecated] pub use blit_native::*;` plus the same features forwarded, and
   `DesktopContext` kept as a deprecated alias of `NativeContext`.
3. Publish both for one release, then delete `blit-desktop`.

### Web (belongs to `blit-web`, RFC 0004)

wgpu on the web needs the crate that owns the canvas, not `desktop`:

- wgpu with `webgpu` and `webgl` features on `wasm32-unknown-unknown`; with both
  on, wgpu picks WebGPU when `navigator.gpu` exists and falls back to WebGL2.
- Surface from a `web_sys::HtmlCanvasElement` (`SurfaceTarget::Canvas`), sized
  from the canvas client size times `devicePixelRatio`, resized on a
  `ResizeObserver`.
- Async adapter/device requests (no `pollster::block_on` on wasm).
- A WebGL2-compatible limits set (`Limits::downlevel_webgl2_defaults`) for the
  fallback; check that `blit-wgpu` shaders and its storage buffers fit it.
- CPU path: `putImageData` of the framebuffer to a 2D canvas.

## Remaining

- [ ] Demo on X11 with wgpu (only the CPU demo was run), Android and iOS: no
      devices or SDKs here.
- [ ] Web wgpu: belongs to `blit-web`.
- [ ] Mobile: rotation, real safe-area and keyboard-inset values, and widgets
      driving `set_soft_keyboard` need a host that reads them from the platform.
- [ ] X11 clipboard.
- [ ] The `desktop` to `native` rename.
