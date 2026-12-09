package=dev.blit.demo
activity=android.app.NativeActivity

export HOME="$work/home" ANDROID_USER_HOME="$work/android" ANDROID_AVD_HOME="$work/android/avd"
mkdir -p "$ANDROID_AVD_HOME"
# adb only finds emulators on console ports 5554 to 5584, take a free even one
console=
for port in $(shuf -i 2777-2792 -n 16 | awk '{print $1 * 2}'); do
    if ! (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; then
        console=$port
        break
    fi
done
[ -n "$console" ] || { echo "error: no free emulator console port" >&2; exit 1; }
# a private adb server, so one the user runs is left alone
export ANDROID_ADB_SERVER_PORT=$((console + 2000))
serial="emulator-$console"
# a wedged emulator must not hang the script or its cleanup
adb() { timeout 30 "$(type -P adb)" "$@"; }
on_exit() {
    adb -s "$serial" emu kill >/dev/null 2>&1 || true
    # the emulator restarts the adb server while it shuts down, so stop it last
    for _ in $(seq 30); do
        kill -0 "${emu:-0}" 2>/dev/null || break
        sleep 1
    done
    adb kill-server >/dev/null 2>&1 || true
}

unset LD_LIBRARY_PATH VK_ADD_DRIVER_FILES
echo "== creating the avd"
echo no | avdmanager create avd --name "blit-$console" --force --device pixel_5 \
    --package "system-images;android-34;google_apis;x86_64" >"$out/avd.log" 2>&1

if [ -w /dev/kvm ]; then
    accel=on
else
    echo "warning: /dev/kvm is not writable, the emulator will be very slow" >&2
    accel=off
fi
echo "== starting the emulator headless (accel $accel)"
emulator -avd "blit-$console" -port "$console" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics \
    -gpu swiftshader_indirect -accel "$accel" >"$out/emulator.log" 2>&1 &
emu=$!
adb start-server >/dev/null
for _ in $(seq 120); do
    [ "$(adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ] && break
    kill -0 "$emu" 2>/dev/null || { echo "error: the emulator exited, see $out/emulator.log" >&2; exit 1; }
    sleep 5
done
[ "$(adb -s "$serial" shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ] \
    || { echo "error: the emulator did not boot within 10 minutes" >&2; exit 1; }
echo "booted after $((SECONDS - start))s"

echo "== installing and starting the app"
adb -s "$serial" shell input keyevent KEYCODE_WAKEUP
adb -s "$serial" shell wm dismiss-keyguard || true
adb -s "$serial" logcat -c
adb -s "$serial" install -r "$out/blit-android-demo.apk" | tee "$out/install.log"
adb -s "$serial" shell am start -W -n "$package/$activity" | tee "$out/start.log"

# the app draws six flat tiles, their colours (examples/android/src/lib.rs) must be on screen
has_tiles() {
    local found
    found="$(magick "$1" -unique-colors txt:- | grep -ci "#4682F5\|#EB5A5A\|#5AC878\|#F0BE46")"
    [ "$found" -ge 3 ]
}
for _ in $(seq 60); do
    adb -s "$serial" exec-out screencap -p >"$out/screenshot.png" || true
    # the launcher is colourful too: the colours only count while our activity is on top
    if adb -s "$serial" shell dumpsys activity activities | grep -q "ResumedActivity.*$package" \
        && [ -s "$out/screenshot.png" ] && has_tiles "$out/screenshot.png"; then
        break
    fi
    sleep 2
done
adb -s "$serial" logcat -d >"$out/logcat.txt" || true
adb -s "$serial" shell dumpsys activity activities | grep -q "ResumedActivity.*$package" \
    || { echo "error: $package is not the resumed activity, see $out/logcat.txt" >&2; exit 1; }
if grep -q "FATAL EXCEPTION\|Fatal signal" "$out/logcat.txt"; then
    echo "error: the app crashed, see $out/logcat.txt" >&2
    exit 1
fi
check-colors "$out/screenshot.png" 8
has_tiles "$out/screenshot.png" || { echo "error: the coloured tiles of the app are not on screen" >&2; exit 1; }
echo "screenshot $out/screenshot.png"
