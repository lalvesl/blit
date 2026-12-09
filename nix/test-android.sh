package=dev.blit.demo
activity=android.app.NativeActivity

export HOME="$work/home" ANDROID_USER_HOME="$work/android" ANDROID_AVD_HOME="$work/android/avd"
mkdir -p "$ANDROID_AVD_HOME"
# private ports so a running adb server or emulator of the user is left alone
console=$((RANDOM % 500 * 2 + 5554))
export ANDROID_ADB_SERVER_PORT=$((console + 2000))
serial="emulator-$console"
on_exit() {
    adb -s "$serial" emu kill >/dev/null 2>&1 || true
    adb kill-server >/dev/null 2>&1 || true
}

unset LD_LIBRARY_PATH VK_ADD_DRIVER_FILES
echo "== creating the avd"
echo no | avdmanager create avd --name blit --force --device pixel_5 \
    --package "system-images;android-34;google_apis;x86_64" >"$out/avd.log" 2>&1

if [ -w /dev/kvm ]; then
    accel=on
else
    echo "warning: /dev/kvm is not writable, the emulator will be very slow" >&2
    accel=off
fi
echo "== starting the emulator headless (accel $accel)"
emulator -avd blit -port "$console" -no-window -no-audio -no-boot-anim -no-snapshot -no-metrics \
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

for _ in $(seq 40); do
    adb -s "$serial" exec-out screencap -p >"$out/screenshot.png" || true
    # the launcher is colourful too: the colours only count while our activity is on top
    if adb -s "$serial" shell dumpsys activity activities | grep -q "ResumedActivity.*$package" \
        && [ -s "$out/screenshot.png" ] && check-colors "$out/screenshot.png" 8 >/dev/null 2>&1; then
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
echo "screenshot $out/screenshot.png"
