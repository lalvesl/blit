#!/usr/bin/env bash
# type-checks blit-desktop for every platform target, no linking and no sdks needed
# run inside `nix develop .#cross`, which provides the rust-std of each target
set -euo pipefail

cd "$(dirname "$0")/.."

checks=(
    "x86_64-unknown-linux-gnu cpu,wgpu,gles"
    "aarch64-linux-android cpu,wgpu,gles"
    "aarch64-apple-ios cpu,wgpu"
    "aarch64-apple-darwin cpu,wgpu"
    "x86_64-pc-windows-gnu cpu,wgpu"
    "x86_64-pc-windows-msvc cpu,wgpu"
)

libdir="$(rustc --print target-libdir)"
for check in "${checks[@]}"; do
    read -r target _ <<<"$check"
    if [ ! -d "${libdir%/*/lib}/$target/lib" ]; then
        echo "error: rust-std for $target is missing, run inside \`nix develop .#cross\`" >&2
        exit 1
    fi
done

for check in "${checks[@]}"; do
    read -r target features <<<"$check"
    echo "== $target ($features)"
    cargo check -p blit-desktop --features "$features" --target "$target" --message-format short
done
