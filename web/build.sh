#!/usr/bin/env bash
# builds an example for the browser into web/dist, run it inside `nix develop`
# usage: build.sh [hello|video], hello is the default, the page is index.html or video.html
# serve with: cd web/dist && python3 -m http.server 8791 --bind 127.0.0.1
set -euo pipefail
cd "$(dirname "$0")"

# the repository builds for the host cpu, a browser needs the generic wasm target
export RUSTFLAGS="${RUSTFLAGS:-}"
# no dwarf in the wasm, it would be most of the file
export CARGO_PROFILE_RELEASE_DEBUG=0
# size over speed by default, OPT_LEVEL=3 draws faster and ships about 20% more
export CARGO_PROFILE_RELEASE_OPT_LEVEL="${OPT_LEVEL:-z}"
export CARGO_PROFILE_RELEASE_LTO=fat
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
export CARGO_PROFILE_RELEASE_PANIC=abort
export CARGO_PROFILE_RELEASE_STRIP=true
example="${1:-hello}"
cargo build --release --target wasm32-unknown-unknown -p blit-web --example "$example"
wasm="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/wasm32-unknown-unknown/release/examples/$example.wasm"

rm -rf dist
mkdir dist
wasm-bindgen --target web --no-typescript --out-dir dist/pkg "$wasm"
cp index.html video.html dist/
raw=$(stat -c %s dist/pkg/${example}_bg.wasm)
if [ "${NO_OPT:-}" != 1 ]; then
    wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext --enable-simd \
        --enable-mutable-globals --enable-reference-types --enable-multivalue \
        dist/pkg/${example}_bg.wasm -o dist/pkg/${example}_bg.wasm
fi
echo "wasm: $raw bytes from wasm-bindgen, $(stat -c %s dist/pkg/${example}_bg.wasm) after wasm-opt, $(gzip -9c dist/pkg/${example}_bg.wasm | wc -c) gzipped"
