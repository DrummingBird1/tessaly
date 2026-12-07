#!/usr/bin/env bash
# Packages the release binaries of one desktop platform into archives.
#
#   packaging/package.sh VERSION PLATFORM BIN_DIR OUT_DIR
#
# PLATFORM is windows-x86_64, linux-x86_64 or macos-arm64. BIN_DIR holds the
# binaries that `cargo build --release` wrote (target/<triple>/release).
# OUT_DIR receives one archive per product: a .zip on Windows, a .tar.gz
# elsewhere. Each archive has a single top-level folder named like the
# archive, with the program, a README.md, the licenses and, when
# packaging/THIRD-PARTY-LICENSES.html exists, the third-party notices.
#
# The runtime is packaged only when BIN_DIR holds tessaly_runtime; the
# release workflow leaves it out while apps/runtime is a placeholder.
set -euo pipefail

if [ $# -ne 4 ]; then
    echo "usage: $0 VERSION PLATFORM BIN_DIR OUT_DIR" >&2
    exit 2
fi
version=$1
platform=$2
bin_dir=$3
out_dir=$4

root=$(cd "$(dirname "$0")/.." && pwd)
dist="$root/packaging/dist"
mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT

case "$platform" in
    windows-*) exe=.exe ;;
    linux-* | macos-*) exe= ;;
    *)
        echo "unknown platform: $platform" >&2
        exit 2
        ;;
esac

# Copies the files every archive has into the folder $1.
common_files() {
    cp "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$1/"
    if [ -f "$root/packaging/THIRD-PARTY-LICENSES.html" ]; then
        cp "$root/packaging/THIRD-PARTY-LICENSES.html" "$1/"
    fi
}

# Writes the archive of the folder named $1 inside the staging folder.
archive() {
    local name=$1
    case "$platform" in
        windows-*)
            rm -f "$out_dir/$name.zip"
            if command -v 7z > /dev/null; then
                (cd "$staging" && 7z a -tzip -mx=9 "$out_dir/$name.zip" "$name" > /dev/null)
            elif command -v zip > /dev/null; then
                (cd "$staging" && zip -qr9 "$out_dir/$name.zip" "$name")
            else
                # PowerShell 7 writes / in the paths; Windows PowerShell 5 writes \.
                ps=powershell
                command -v pwsh > /dev/null && ps=pwsh
                (cd "$staging" && "$ps" -NoProfile -Command \
                    "Compress-Archive -Path '$name' -DestinationPath '$(cygpath -w "$out_dir/$name.zip")'")
            fi
            echo "$out_dir/$name.zip"
            ;;
        *)
            tar -C "$staging" -czf "$out_dir/$name.tar.gz" "$name"
            echo "$out_dir/$name.tar.gz"
            ;;
    esac
}

# Copies a binary, keeping it executable.
binary() {
    local from="$bin_dir/$1$exe"
    if [ ! -f "$from" ]; then
        echo "missing binary: $from" >&2
        exit 1
    fi
    cp "$from" "$2/"
    chmod +x "$2/$1$exe"
}

# The editor, with the sample project it opens in the guide.
name="tessaly-editor-$version-$platform"
mkdir -p "$staging/$name"
binary tessaly_editor "$staging/$name"
cp -R "$root/apps/editor/demo" "$staging/$name/demo"
cp "$dist/README-editor.md" "$staging/$name/README.md"
common_files "$staging/$name"
archive "$name"

# Beacons, the demo game, with its assets and a launcher that points the
# game at them (the game looks for its assets in its source folder unless
# it is given --assets).
name="beacons-$version-$platform"
mkdir -p "$staging/$name"
binary tessaly_demo "$staging/$name"
cp -R "$root/apps/demo/assets" "$staging/$name/assets"
if [ -n "$exe" ]; then
    cp "$dist/beacons.cmd" "$staging/$name/beacons.cmd"
else
    cp "$dist/beacons.sh" "$staging/$name/beacons"
    chmod +x "$staging/$name/beacons"
fi
cp "$dist/README-beacons.md" "$staging/$name/README.md"
common_files "$staging/$name"
archive "$name"

# The cooker. Its binary is called tessaly-cook.
name="tessaly-cook-$version-$platform"
mkdir -p "$staging/$name"
binary tessaly-cook "$staging/$name"
cp "$dist/README-cook.md" "$staging/$name/README.md"
common_files "$staging/$name"
archive "$name"

# The runtime, once it exists.
if [ -f "$bin_dir/tessaly_runtime$exe" ]; then
    name="tessaly-runtime-$version-$platform"
    mkdir -p "$staging/$name"
    binary tessaly_runtime "$staging/$name"
    cp "$dist/README-runtime.md" "$staging/$name/README.md"
    common_files "$staging/$name"
    archive "$name"
else
    echo "no tessaly_runtime in $bin_dir: the runtime is not packaged" >&2
fi
