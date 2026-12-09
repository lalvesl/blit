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
