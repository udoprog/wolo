#!/bin/sh
# Installs the latest prebuilt wolo into ${WOLO_INSTALL_DIR:-$HOME/.local/bin}.
#
#   curl -fsSL https://udoprog.github.io/wolo/install.sh | sh
#
# WOLO_VERSION pins a release tag (e.g. 0.0.7 or 2026-05-04) instead of the latest.

set -eu

repo="udoprog/wolo"
api="https://api.github.com/repos/$repo/releases"

say() {
    printf '%s\n' "wolo-install: $*"
}

die() {
    printf '%s\n' "wolo-install: error: $*" >&2
    exit 1
}

# Prints the <arch>-<os> pair for this machine, or fails.
detect_platform() {
    os=$(uname -s)
    machine=$(uname -m)

    case "$os" in
    Linux) os=linux ;;
    *) die "no prebuilt wolo for $machine-$os (wolo requires Linux)" ;;
    esac

    case "$machine" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) die "no prebuilt wolo for $machine-$os" ;;
    esac

    # The platforms releases are built for.
    case "$arch-$os" in
    x86_64-linux) ;;
    *) die "no prebuilt wolo for $arch-$os" ;;
    esac

    printf '%s\n' "$arch-$os"
}

# Reads a URL to stdout, or to the file given as the second argument.
fetch() {
    if command -v curl >/dev/null 2>&1; then
        if [ $# -gt 1 ]; then
            curl -fsSL -o "$2" "$1"
        else
            curl -fsSL "$1"
        fi
    elif command -v wget >/dev/null 2>&1; then
        if [ $# -gt 1 ]; then
            wget -q -O "$2" "$1"
        else
            wget -q -O - "$1"
        fi
    else
        die "need curl or wget"
    fi
}

# Picks the download URL ending in -<platform>.tar.gz from release JSON on stdin.
pick_asset() {
    grep -o '"browser_download_url": *"[^"]*"' |
        sed 's/^[^:]*: *"//; s/"$//' |
        grep -e "-$1\\.tar\\.gz\$" |
        head -n 1
}

# main
command -v tar >/dev/null 2>&1 || die "need tar"

platform=$(detect_platform)
dir=${WOLO_INSTALL_DIR:-$HOME/.local/bin}

if [ -n "${WOLO_VERSION:-}" ]; then
    release_url="$api/tags/$WOLO_VERSION"
else
    release_url="$api/latest"
fi

say "looking up release ${WOLO_VERSION:-latest}"
release=$(fetch "$release_url") || die "could not read $release_url"
url=$(printf '%s\n' "$release" | pick_asset "$platform") || true
[ -n "$url" ] || die "no prebuilt wolo for $platform in release ${WOLO_VERSION:-latest}"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

say "downloading $url"
fetch "$url" "$tmp/wolo.tar.gz" || die "download failed"
tar -xzf "$tmp/wolo.tar.gz" -C "$tmp" wolo || die "archive has no wolo binary"

mkdir -p "$dir"
mv "$tmp/wolo" "$dir/wolo"
chmod +x "$dir/wolo"
say "installed $dir/wolo"

case ":$PATH:" in
*":$dir:"*) ;;
*) say "warning: $dir is not on your PATH; add it to your shell profile" ;;
esac
