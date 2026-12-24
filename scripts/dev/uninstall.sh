#!/usr/bin/env bash
# Remove the installed desktop binary only.
set -euo pipefail

if (( $# )); then
    echo "Usage: $0" >&2
    exit 2
fi
if [[ -n ${NUO_HOME:-} ]]; then
    echo "Unset NUO_HOME to remove the per-user desktop app." >&2
    exit 2
fi

desktop="${PREFIX:-$HOME/.local}/bin/nuo-desktop"
if [[ -L $desktop || ( -e $desktop && ( ! -f $desktop || ! -O $desktop ) ) ]]; then
    echo "Refusing to remove a link or a file outside your ownership: $desktop" >&2
    exit 1
fi

rm -f -- "$desktop"
echo "Desktop uninstalled ($desktop)." >&2
