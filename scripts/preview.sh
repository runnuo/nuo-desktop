#!/usr/bin/env bash
# Render the native workbench with synthetic history and no live backend.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-docs/dev/screenshots}
mkdir -p "$out"
command -v magick >/dev/null
export NUO_PREVIEW_DIR
NUO_PREVIEW_DIR=$(mktemp -d)
trap 'rm -rf "$NUO_PREVIEW_DIR"' EXIT
cargo test --locked --bin nuo-desktop ui::preview::capture_workbench -- --ignored --exact
for frame in "$NUO_PREVIEW_DIR"/*.rgba; do
    base=$(basename "$frame" .rgba)
    magick -size "${base##*-}" -depth 8 "$frame" -alpha off -strip "$out/${base%-*}.png"
done
