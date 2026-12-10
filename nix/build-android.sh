echo "== building the apk with cargo-apk (aarch64 and x86_64)"
# cargo-apk creates a debug keystore in ~/.android, keep it out of the home directory
cargo_home="${CARGO_HOME:-$HOME/.cargo}"
export CARGO_HOME="$cargo_home" HOME="$work/home"
mkdir -p "$HOME"
# the dev profile is signed with the debug keystore, release needs a real one
export CARGO_PROFILE_DEV_OPT_LEVEL=2 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=symbols
# a stale apk of an earlier run must not pass for this one
rm -rf "$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)/debug/apk"
cargo apk build -p blit-android-demo 2>&1 | tee "$out/build.log" | tail -5
apk="$(cargo metadata --format-version 1 --no-deps | jq -r .target_directory)/debug/apk/blit-android-demo.apk"
[ -f "$apk" ] || apk=""
[ -n "$apk" ] || { echo "error: cargo-apk produced no apk, see $out/build.log" >&2; exit 1; }
cp "$apk" "$out/blit-android-demo.apk"
echo "apk $out/blit-android-demo.apk ($(stat -c %s "$out/blit-android-demo.apk") bytes)"
