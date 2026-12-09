echo "== cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings
echo "== cargo test --workspace"
cargo test --workspace
echo "== cargo clippy -p blit-web --target wasm32-unknown-unknown --all-targets -- -D warnings"
cargo clippy -p blit-web --target wasm32-unknown-unknown --all-targets -- -D warnings
