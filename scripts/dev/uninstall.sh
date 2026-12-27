#!/usr/bin/env bash
# Keep desktop data, user-installed plugins and any separately managed server.
set -euo pipefail

# Shared with build-and-install.sh. Publishing and removal both require the
# previous private bundle to match the exact files installed by this script.
check_desktop_target() {
    local dst=$1/bin/nuo-desktop
    if [[ -L $1/bin || -L $dst || ( -e $dst && ( ! -f $dst || ! -O $dst ) ) ]]; then
        echo "Refusing to modify a link or a file outside your ownership: $dst" >&2
        return 1
    fi
}

desktop_bundle_manifest() (
    cd -- "$1" || exit 1
    export LC_ALL=C
    shopt -s dotglob nullglob
    catalog=share/nuo-desktop/discover
    files=(libexec/nuo-desktop/nuo-server)
    # A host-only receipt has exactly one file. Missing or newly added
    # catalog files must still fail comparison with the original receipt.
    if [[ -e $catalog || -L $catalog ]]; then
        [[ -d $catalog && ! -L $catalog && -d $catalog/objects && ! -L $catalog/objects ]] || exit 1
        for path in "$catalog"/*; do
            [[ $path == "$catalog/catalog.json" || $path == "$catalog/objects" ]] || exit 1
        done
        files+=("$catalog/catalog.json" "$catalog"/objects/*)
    fi
    for path in "${files[@]}"; do
        [[ -f $path && -O $path && ! -L $path ]] || exit 1
    done
    sha256sum "${files[@]}"
)

check_desktop_bundle() {
    local root=$1 path
    local receipt="$root/libexec/nuo-desktop/.bundle.sha256"
    for path in libexec libexec/nuo-desktop share share/nuo-desktop \
        share/nuo-desktop/discover share/nuo-desktop/discover/objects; do
        if [[ -L $root/$path || ( -e $root/$path && ! -d $root/$path ) ]]; then
            echo "Unsafe plugin installation directory: $root/$path" >&2
            return 1
        fi
    done
    if [[ ! -e $receipt && ! -L $receipt && ! -e $root/libexec/nuo-desktop/nuo-server &&
          ! -L $root/libexec/nuo-desktop/nuo-server && ! -e $root/share/nuo-desktop/discover ]]; then
        return 0
    fi
    if [[ -L $receipt || ! -f $receipt || ! -O $receipt ]] ||
        ! desktop_bundle_manifest "$root" | cmp -s -- "$receipt" -; then
        echo "Refusing to modify an unmanaged or changed Desktop plugin bundle." >&2
        return 1
    fi
}

if [[ ${BASH_SOURCE[0]} != "$0" ]]; then
    return
fi
if (( $# )); then
    echo "Usage: $0" >&2
    exit 2
fi
if [[ -n ${NUO_HOME:-} ]]; then
    echo "Unset NUO_HOME to remove the per-user desktop app." >&2
    exit 2
fi

prefix="${PREFIX:-$HOME/.local}"
runtime="$prefix/libexec/nuo-desktop"
catalog="$prefix/share/nuo-desktop/discover"
check_desktop_target "$prefix"
if [[ -e $runtime/.bundle.sha256 || -L $runtime/.bundle.sha256 ]]; then
    check_desktop_bundle "$prefix"
    if [[ -d $catalog ]]; then
        rm -f -- "$catalog/catalog.json" "$catalog"/objects/*
        rmdir -- "$catalog/objects" "$catalog"
        rmdir -- "$prefix/share/nuo-desktop" 2>/dev/null || true
    fi
    rm -f -- "$runtime/nuo-server" "$runtime/.bundle.sha256"
    rmdir -- "$runtime" 2>/dev/null || true
fi
rm -f -- "$prefix/bin/nuo-desktop"
echo "Desktop uninstalled ($prefix/bin/nuo-desktop)." >&2
