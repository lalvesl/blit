echo "== building desktop-demo"
cargo build --release -p blit-demo --example desktop-demo 2>&1 | tail -3
bin="$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)/release/examples/desktop-demo"

echo "== running it under sway (headless wayland)"
runtime="$work/runtime"
mkdir -m 700 "$runtime"
echo "output HEADLESS-1 resolution 1280x900" >"$work/sway.conf"
unset DISPLAY WAYLAND_DISPLAY SWAYSOCK
export XDG_RUNTIME_DIR="$runtime" WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1
sway --config "$work/sway.conf" >"$out/sway.log" 2>&1 &
for _ in $(seq 100); do
    sock="$(find "$runtime" -maxdepth 1 -name 'wayland-*' ! -name '*.lock' | head -1)"
    [ -n "$sock" ] && break
    sleep 0.1
done
[ -n "${sock:-}" ] || { echo "error: sway did not start, see $out/sway.log" >&2; exit 1; }
export WAYLAND_DISPLAY="${sock##*/}"
# no X server is reachable and the backend is forced, so a pass proves wayland
export WINIT_UNIX_BACKEND=wayland RUST_BACKTRACE=1
"$bin" >"$out/app.log" 2>&1 &
app=$!
sleep 1
for _ in $(seq 60); do
    kill -0 "$app" 2>/dev/null || { echo "error: the app exited early" >&2; cat "$out/app.log" >&2; exit 1; }
    grim "$out/screenshot.png" 2>>"$out/grim.log" || true
    if [ -s "$out/screenshot.png" ] && check-colors "$out/screenshot.png" >/dev/null 2>&1; then
        break
    fi
    sleep 0.5
done
check-colors "$out/screenshot.png"
kill -0 "$app" 2>/dev/null || { echo "error: the app died while running" >&2; exit 1; }
# stop the app before its display server so the log has no teardown noise
kill "$app"
wait "$app" || true
echo "screenshot $out/screenshot.png"
