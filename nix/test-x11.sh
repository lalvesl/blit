echo "== building desktop-demo"
cargo build --release -p blit-demo --example desktop-demo 2>&1 | tail -3
bin="$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)/release/examples/desktop-demo"

echo "== running it under Xvfb"
display=":$((RANDOM % 1000 + 100))"
Xvfb "$display" -screen 0 1280x900x24 -nolisten tcp >"$out/xvfb.log" 2>&1 &
for _ in $(seq 100); do
    [ -e "/tmp/.X11-unix/X${display#:}" ] && break
    sleep 0.1
done
[ -e "/tmp/.X11-unix/X${display#:}" ] || { echo "error: Xvfb did not start, see $out/xvfb.log" >&2; exit 1; }
# winit prefers wayland when it sees a wayland session, so make sure it cannot
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export DISPLAY="$display" WINIT_UNIX_BACKEND=x11 RUST_BACKTRACE=1
"$bin" >"$out/app.log" 2>&1 &
app=$!
sleep 1
for _ in $(seq 60); do
    kill -0 "$app" 2>/dev/null || { echo "error: the app exited early" >&2; cat "$out/app.log" >&2; exit 1; }
    magick import -window root "$out/screenshot.png" 2>>"$out/import.log"
    if check-colors "$out/screenshot.png" >/dev/null 2>&1; then
        break
    fi
    sleep 0.5
done
check-colors "$out/screenshot.png"
if [ "$(xwininfo -root -tree | grep -c 'blit')" -lt 1 ]; then
    echo "error: no blit window on the X server, winit did not use X11" >&2
    exit 1
fi
kill -0 "$app" 2>/dev/null || { echo "error: the app died while running" >&2; exit 1; }
# stop the app before its display server so the log has no teardown noise
kill "$app"
wait "$app" || true
echo "screenshot $out/screenshot.png"
