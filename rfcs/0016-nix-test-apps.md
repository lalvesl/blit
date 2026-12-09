# RFC 0016 — On-demand integration tests as Nix apps

|                |                                          |
| -------------- | ---------------------------------------- |
| **Status**     | PLANNED                                  |
| **Area**       | `flake.nix`, `nix/`, `examples/android`  |
| **Branch**     | `feat/nix-test-apps`                     |
| **Depends on** | 0004, 0012                               |
| **Created**    | 2026-12-09                               |

## Summary

Flake `apps` that run blit in the places a unit test cannot reach: a headless
browser, an X11 server, a Wayland compositor and the Android emulator. Each
one is a self-contained script (`pkgs.writeShellApplication`, every tool pinned
from nixpkgs), run from the repository root:

```sh
nix run .#test          # clippy -D warnings, cargo test --workspace, wasm32 clippy
nix run .#test-wasm     # web/examples/hello in headless chromium
nix run .#test-x11      # desktop-demo under Xvfb
nix run .#test-wayland  # desktop-demo under a headless sway
nix run .#build-android # APK of examples/android
nix run .#test-android  # that APK in a headless emulator
```

They are expensive (a browser, a compositor, a 3 GB SDK) and are meant to be
run by hand or on a schedule. Nothing here is wired into CI, and there is no
GitHub Actions workflow. macOS, iOS and Windows stay as RFC 0012 left them:
cross-checked by `scripts/check-targets.sh`, nothing more.

## Motivation

RFC 0004 and 0012 landed platforms that are verified by compilation only. The
web host paints through `putImageData`, the desktop backend picks X11 or
Wayland at run time and Android is a `cdylib`; none of that is exercised by
`cargo test`. A blank canvas, a lost surface or a panic on the first frame
would pass every existing check. "Done" is: one command per platform that
starts the real thing, looks at its pixels and fails with a message.

## Design

Layout:

```
flake.nix            `apps.x86_64-linux` (+ shared `runtimeLibs`, `crossTargets`)
nix/apps.nix         the apps, the Android SDK composition
nix/prelude.sh       prepended to every script: repo root, artefact dir, cleanup trap
nix/check-colors.sh  shared assertion, packaged as `check-colors`
nix/test-*.sh        one script per app
nix/test-wasm.py     devtools driver for the browser test
examples/android/    `blit-android-demo`, the app test-android installs
```

**Common contract.** Every app `cd`s to the git root (and refuses to run
elsewhere), writes its artefacts to `target/test-apps/<name>/` and prints
`PASS <name> in <n>s, artefacts in <dir>` or `FAIL ...` plus a non-zero exit.
`prelude.sh` installs an `EXIT/INT/TERM` trap that kills the whole process
tree below the script (Xvfb, sway, chromium, the emulator) and removes a
temporary directory, so a failed run leaves nothing behind. An app that starts
a daemon outside its tree (adb) defines `on_exit` to stop it.

**Colour diversity.** `check-colors <png> [min]` prints the number of unique
colours (`magick identify -format %k`) and fails below the minimum (32 by
default). A blank, single-colour or lost-context canvas has 1 to a handful of
colours; the demo screens have 800 to 4000 because of anti-aliased text and
gradients. The check is one 10-line shell script with a single dependency.

**test-wasm.** Runs `web/build.sh` (wasm-bindgen, wasm-opt, so the shipped
build path is tested), prints the gzipped size, then `nix/test-wasm.py`
serves `web/dist` on `127.0.0.1:<random port>` and starts chromium
(`--headless=new --no-sandbox --disable-gpu`, throwaway profile). The driver
speaks the DevTools protocol over a websocket (`python3` with `websockets`,
nothing else): it polls screenshots until the canvas passes the colour check
(the first frame), clicks the "click me" button with `Input.dispatchMouseEvent`
and asserts the screenshot changed and still passes. Uncaught exceptions and
`console.error` output fail the run.

**test-x11.** Builds `desktop-demo` (CPU backend, release), starts `Xvfb` on a
random display, unsets `WAYLAND_DISPLAY` and sets `WINIT_UNIX_BACKEND=x11`,
waits for the first frame, `magick import -window root`, checks colours, and
checks with `xwininfo -tree` that the blit window exists on that server.

**test-wayland.** Same binary under `sway` with `WLR_BACKENDS=headless
WLR_RENDERER=pixman` in a private `XDG_RUNTIME_DIR`, `DISPLAY` unset and
`WINIT_UNIX_BACKEND=wayland`, screenshot with `grim`. sway was chosen over
weston because weston's headless backend has no screenshot protocol that
`grim` speaks (it needs wlr-screencopy), and over cage because sway lets the
app and the screenshot client be separate processes.

**Android.** `examples/android` is a new workspace crate, `blit-android-demo`:
a `cdylib` exporting `android_main` that calls `run_android` with the CPU
backend and draws six coloured tiles and a title. It is gated by
`#![cfg(target_os = "android")]`, so it is empty on every other target. It is
a separate crate because `examples/desktop.rs` reads fonts from a build-time
Nix store path (`BLIT_TEST_FONT`) and cannot run on a device.

The APK is built with `cargo-apk` 0.10 from nixpkgs. Alternatives: `xbuild`
(heavier, wants Flutter-style project files), and a hand-rolled NDK linker +
`aapt2` + `zipalign` + `apksigner` pipeline (fully controllable but about 100
lines of fragile shell that cargo-apk already is). cargo-apk reads
`[package.metadata.android]` from the Cargo manifest, finds the NDK linker
itself and signs with a debug keystore (created under a temporary `HOME`, not
the user's). The dev profile is used with `opt-level = 2` because the release
profile needs a real keystore.

The SDK comes from `androidenv.composeAndroidPackages` (platform 34,
build-tools 34.0.0, NDK, emulator, `google_apis` x86_64 system image, about
2.7 GiB of downloads). The licence is accepted
(`config.android_sdk.accept_license = true`, plus `allowUnfree`) in a second
`import nixpkgs` instance used only by these apps; the dev shells and every
other output keep the default config.

`test-android` builds the APK, creates an AVD in a temporary
`ANDROID_AVD_HOME`, boots it with `-no-window -no-audio -gpu
swiftshader_indirect` (`-accel on` when `/dev/kvm` is writable, otherwise `off`
with a warning), uses private adb/console ports so it cannot touch an adb
server or emulator the user has running, installs the APK, starts the
`NativeActivity`, and waits until `dumpsys` shows it as the resumed activity
before taking `adb exec-out screencap -p`. The activity check is needed because
the launcher is colourful too. It also fails on `FATAL EXCEPTION`/`Fatal
signal` in logcat. The emulator is shut down with `adb emu kill`, and by the
process-tree trap if that fails.

**test.** The cheap gate for a future CI job: `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace`, and clippy of
`blit-web` for `wasm32-unknown-unknown`.

## Platform notes

- Apps exist for `x86_64-linux` only. The Android emulator image is x86_64,
  and aarch64-linux hosts would need a different image and KVM setup.
- macOS, iOS and Windows have no apps: no sandboxed way to run them from Nix.
- The wasm app uses the software canvas path of chromium (`--disable-gpu`), so
  it needs no GPU and works in a sandbox.
- The X11 and Wayland apps use the CPU backend, so no GPU is needed either.
  The wgpu backend is not covered.

## Alternatives considered

- `chromium --headless --screenshot`: no way to wait for the first frame or to
  send input; a fixed `--virtual-time-budget` is fragile.
- `chromiumoxide`/`headless_chrome` driver written in Rust:
  a new crate with a large dependency tree, for ~100 lines of
  protocol that Python covers.
- `xvfb-run`: hides the display number and the server's lifetime; the script
  needs both to check the window and to clean up.
- A pixel-exact golden screenshot: breaks on every font or style change; the
  colour count catches the failures that matter (blank, lost context, crash).
- `nix flake check` checks for the cheap gate: the sandbox has no network for
  cargo; an app runs with the user's registry cache.

## Open questions

- Should `test-android` also run `aarch64` APKs under qemu-user? Not without a
  need.
- A GPU path (wgpu on lavapipe in Xvfb) would cover the wgpu backend.

## Done when

- [x] `nix run .#test-wasm` passes: first frame, click changes the canvas, size printed.
- [x] `nix run .#test-x11` passes under Xvfb with winit on X11.
- [x] `nix run .#test-wayland` passes under headless sway with winit on Wayland.
- [x] `nix run .#build-android` produces an APK.
- [x] `nix run .#test-android` passes in the emulator (x86_64, API 34, KVM).
- [x] No leftover processes after pass or failure.
- [x] `nix run .#test` passes.
- [ ] The wgpu backend is exercised by an app (needs lavapipe or a GPU).
- [ ] `examples/android` is linted for the android target by `nix run .#test`.

## Implementation notes

Measured on the development machine (8 cores, KVM, warm cargo and nix caches
unless noted), `CARGO_BUILD_JOBS=6`:

| app             | result | time |
| --------------- | ------ | ---- |
| `test`          | pass   | 96 s |
| `test-wasm`     | pass   | 4 s after the 42 s wasm build; 840 colours first frame, 839 after the click; wasm 458581 B, 430595 B after wasm-opt, 185724 B gzipped |
| `test-x11`      | pass   | 4 s after the 65 s release build; 3857 colours |
| `test-wayland`  | pass   | 3 s; 4085 colours |
| `build-android` | pass   | 86 s; APK 9.0 MB (aarch64 + x86_64) |
| `test-android`  | pass   | 53 s with the SDK in the store; the first run downloaded about 2.7 GiB and took 13 min to realise the SDK |

- **The Android test found a bug in the RFC 0012 glue.** `Session` pumped the
  event loop once with a zero timeout and expected the first `resumed`
  event inside that pump. On Android the native window, and so `resumed`,
  arrives later: the app panicked with "event loop did not resume" and the
  activity closed. `Session::with_builder` now keeps pumping (50 ms) until the
  runner exists. On the desktop targets the first pump already creates it, so
  the loop body never runs. This is the only change to library code.
- A passing colour count is not enough on Android: the first screenshots of a
  started activity are a half-drawn splash with 10 colours. The test waits
  for the tile colours of `examples/android`, and fails if they never show.
- The demo draws under the status bar on Android: the safe area is not applied
  by the app, see the "Safe areas" remaining item of RFC 0012.
- The wayland run prints no clipboard message and the X11 run prints
  "clipboard is unavailable, only wayland sessions have one", which confirms
  the backend winit picked in each.
- `cargo-apk` copies an `-unaligned.apk` next to the signed one; the script
  takes the exact `blit-android-demo.apk` (an earlier version copied the
  unaligned one and the device rejected it as unsigned).

## Remaining

- The wgpu backend is not exercised by any app (needs lavapipe or a GPU).
- No apps for aarch64-linux hosts, macOS, iOS, Windows.
- `examples/android` is not linted by `nix run .#test` (clippy for the
  android target needs the cross toolchain).
