#!/usr/bin/env bash
# Build this checkout and launch the desktop host.
set -euo pipefail
repo="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)"
target="${CARGO_TARGET_DIR:-target}"
[[ $target == /* ]] || target="$repo/$target"
if [[ ${1:-} == --no-build ]]; then
    shift
else
    (cd "$repo" && cargo build --locked --release --bin nuo-desktop)
fi
built="$target/release/nuo-desktop"
[[ -x $built ]] || { echo "missing release binary: $built" >&2; exit 1; }
exec "$built" "$@"
