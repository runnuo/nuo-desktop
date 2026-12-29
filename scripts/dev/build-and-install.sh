#!/usr/bin/env bash
# Install a per-user desktop build. The optional private plugin host never
# replaces a server on PATH, installs service units or starts a daemon.
set -euo pipefail

if [[ -n ${NUO_HOME:-} ]]; then
    echo "Unset NUO_HOME to manage the per-user desktop app." >&2
    exit 2
fi

profile=dev_fast
no_build=0
required=0
online_only=0
for arg in "$@"; do
    case "$arg" in
        --release) profile=release ;;
        --debug) profile=dev ;;
        --no-build) no_build=1 ;;
        --with-plugins) required=1 ;;
        --online-only) online_only=1 ;;
        *)
            echo "Usage: $0 [--release|--debug] [--no-build] [--with-plugins|--online-only]" >&2
            exit 2
            ;;
    esac
done
if (( online_only )); then
    if (( required )); then
        echo "Choose either --with-plugins or --online-only." >&2
        exit 2
    fi
    # Online installs still require a private host matching this Desktop build.
    required=1
fi

repo="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd -P)"
# shellcheck source=scripts/dev/uninstall.sh
source "$repo/scripts/dev/uninstall.sh"
prefix="${PREFIX:-$HOME/.local}"
server_repo="${repo%/*}/nuo-server"
if [[ ${repo##*/} == nuo-desktop-local ]]; then
    server_repo+=-local
fi
target="${CARGO_TARGET_DIR:-target}"
server_target=$target
[[ $target == /* ]] || target="$repo/$target"
[[ $server_target == /* ]] || server_target="$server_repo/$server_target"
artifact_dir=$profile
if [[ $profile == dev ]]; then
    artifact_dir=debug
fi
built="$target/$artifact_dir/nuo-desktop"
server="$server_target/$artifact_dir/nuo-server"
runtime="$prefix/libexec/nuo-desktop"

check_desktop_target "$prefix"
if (( ! no_build )); then
    (cd "$repo" && cargo build --locked --profile "$profile" --bin nuo-desktop)
    if (( required )); then
        (cd "$server_repo" && cargo build --locked --profile "$profile" --bin nuo-server)
    fi
fi
[[ -x $built && -f $built ]] || { echo "missing $profile binary: $built" >&2; exit 1; }

mkdir -p -- "$prefix/bin"
work="$(mktemp -d "$prefix/.nuo-desktop-install.XXXXXX")"
saved=()
published=()

# Keep the previous runtime, receipt and optional catalog until Desktop
# itself is in place. Switching to online mode only backs up the catalog.
replace_bundle_path() {
    local rel=$1 dst="$prefix/$1" backup="$work/previous/$1"
    if [[ -e $dst ]]; then
        mkdir -p -- "${backup%/*}"
        mv -- "$dst" "$backup"
        saved+=("$rel")
    fi
    if [[ -e $work/$rel ]]; then
        mv -- "$work/$rel" "$dst"
        published+=("$rel")
    fi
}

restore_previous_bundle() {
    local rel
    for rel in "${published[@]}"; do
        mv -- "$prefix/$rel" "$work/$rel" || return 1
    done
    for rel in "${saved[@]}"; do
        mv -- "$work/previous/$rel" "$prefix/$rel" || return 1
    done
}

finish_install() {
    local status=$?
    if (( status )) && ! restore_previous_bundle; then
        echo "Could not fully restore the previous plugin bundle. Kept recovery files in $work." >&2
        return 1
    fi
    rm -rf -- "$work"
}
trap finish_install EXIT
install -m 755 "$built" "$work/nuo-desktop"

stage_desktop_bundle() {
    local host="$work/libexec/nuo-desktop/nuo-server" version build
    local -a isolated=(env -i HOME="$work" NUO_HOME="$work")
    [[ -x $server && -f $server && ! -L $server ]] || {
        echo "Missing matching $profile plugin runtime: $server" >&2
        return 1
    }
    mkdir -p -- "$work/libexec/nuo-desktop" || return 1
    install -m 755 "$server" "$host" || return 1
    version="$("${isolated[@]}" "$work/nuo-desktop" --version)" || return 1
    build="$("${isolated[@]}" "$host" --version)" || return 1
    if [[ $version != "nuo-desktop "* || "$build " != "nuo-server ${version#nuo-desktop } "* ||
        $("${isolated[@]}" "$host" --print-protocol-version) != 54 ]]; then
        echo "Expected matching Desktop and plugin runtime versions with Wire 54." >&2
        return 1
    fi
    if (( ! online_only )); then
        python3 -IB "$repo/scripts/build_catalog.py" --require-pin --server "$host" \
            --out "$work/share/nuo-desktop/discover" || return 1
        [[ -f $work/share/nuo-desktop/discover/catalog.json ]] || return 1
    fi
    desktop_bundle_manifest "$work" > "$work/libexec/nuo-desktop/.bundle.sha256"
}

bundle_notice=
if (( required )) || [[ -x $server ]]; then
    if stage_desktop_bundle; then
        check_desktop_bundle "$prefix"
        mkdir -p -- "$runtime"
        if (( ! online_only )); then
            mkdir -p -- "$prefix/share/nuo-desktop"
        fi
        replace_bundle_path share/nuo-desktop/discover
        replace_bundle_path libexec/nuo-desktop/nuo-server
        replace_bundle_path libexec/nuo-desktop/.bundle.sha256
        if (( online_only )); then
            bundle_notice="Installed private plugin runtime for online discovery."
        else
            bundle_notice="Installed private plugin runtime and reviewed catalog."
        fi
    elif (( required )); then
        exit 1
    else
        echo "Plugin bundle unavailable. Installing only Desktop." >&2
    fi
fi
check_desktop_target "$prefix"
mv -f -- "$work/nuo-desktop" "$prefix/bin/nuo-desktop"
trap - EXIT
rm -rf -- "$work"
if [[ -n $bundle_notice ]]; then
    echo "$bundle_notice" >&2
fi
echo "Installed nuo-desktop ($profile) -> $prefix/bin/nuo-desktop" >&2
