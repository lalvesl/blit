#!/usr/bin/env bash
# type-checks blit-desktop for every platform target, no linking and no sdks needed
# run inside `nix develop`, which provides the rust-std of each target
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

for check in "${checks[@]}"; do
    read -r target features <<<"$check"
    echo "== $target ($features)"
    cargo check -p blit-desktop --features "$features" --target "$target"
done
