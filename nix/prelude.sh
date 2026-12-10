# shared by every test app: run from the repository root, collect artefacts in
# target/test-apps/<name>, and kill everything started on any exit path
cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
if [ ! -f Cargo.toml ] || [ ! -d blit ]; then
    echo "error: run this from the blit repository root" >&2
    exit 1
fi
root="$PWD"
out="$root/target/test-apps/$APP_NAME"
rm -rf "$out"
mkdir -p "$out"
work="$(mktemp -d)"
start="$SECONDS"
killtree() {
    local child
    for child in $(pgrep -P "$1" 2>/dev/null || true); do
        killtree "$child" "$2"
    done
    if [ "$1" != "$$" ]; then
        kill "-$2" "$1" 2>/dev/null || true
    fi
}
cleanup() {
    status=$?
    trap - EXIT INT TERM
    # a failed run leaves nothing behind: kill the whole process tree of every child
    # a script can define on_exit for daemons that detach from the process tree
    if declare -F on_exit >/dev/null; then on_exit || true; fi
    killtree $$ TERM
    sleep 0.5
    killtree $$ KILL
    rm -rf "$work"
    if [ "$status" -eq 0 ]; then
        echo "PASS $APP_NAME in $((SECONDS - start))s, artefacts in $out"
    else
        echo "FAIL $APP_NAME (exit $status) after $((SECONDS - start))s, artefacts in $out" >&2
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
