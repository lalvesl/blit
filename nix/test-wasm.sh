echo "== building web/examples/hello"
web/build.sh 2>&1 | tee "$out/build.log" | tail -3
gz="$(gzip -9c web/dist/pkg/hello_bg.wasm | wc -c)"
echo "gzipped wasm: $gz bytes" | tee "$out/size.txt"
echo "== loading it in headless chromium"
python3 -I nix/test-wasm.py "$root/web/dist" "$out" check-colors chromium
