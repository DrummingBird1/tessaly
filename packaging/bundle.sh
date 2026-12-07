#!/usr/bin/env bash
# Combines the editor, the runtime and the cooker of each desktop platform
# into one archive, the download to start with.
#
#   packaging/bundle.sh VERSION DIST_DIR
#
# DIST_DIR holds the archives that package.sh wrote. For every platform
# that has an editor archive there, it writes tessaly-VERSION-PLATFORM
# (.zip on Windows, .tar.gz elsewhere) into DIST_DIR: one folder with the
# three programs, the editor's sample project (demo), a README and the
# licenses. It fails if the runtime or the cooker of that platform is
# missing. The bundle is made from the archives, not from the binaries, so
# it can be added to a published release without building again.
set -euo pipefail

if [ $# -ne 2 ]; then
    echo "usage: $0 VERSION DIST_DIR" >&2
    exit 2
fi
version=$1
dist_dir=$(cd "$2" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT

# Extracts the archive of product $1 for platform $2 into the staging
# folder and prints the folder it contains.
extract() {
    local name="$1-$version-$2"
    case "$2" in
        windows-*) unzip -q "$dist_dir/$name.zip" -d "$staging/in" ;;
        *) mkdir -p "$staging/in" && tar -C "$staging/in" -xzf "$dist_dir/$name.tar.gz" ;;
    esac
    if [ ! -d "$staging/in/$name" ]; then
        echo "$name has no top-level folder $name" >&2
        exit 1
    fi
    echo "$staging/in/$name"
}

# Writes the archive of the folder named $1 inside the staging folder.
archive() {
    local name=$1 platform=$2
    case "$platform" in
        windows-*)
            rm -f "$dist_dir/$name.zip"
            if command -v 7z > /dev/null; then
                (cd "$staging" && 7z a -tzip -mx=9 "$dist_dir/$name.zip" "$name" > /dev/null)
            elif command -v zip > /dev/null; then
                (cd "$staging" && zip -qr9 "$dist_dir/$name.zip" "$name")
            else
                # PowerShell 7 writes / in the paths; Windows PowerShell 5 writes \.
                ps=powershell
                command -v pwsh > /dev/null && ps=pwsh
                (cd "$staging" && "$ps" -NoProfile -Command \
                    "Compress-Archive -Path '$name' -DestinationPath '$(cygpath -w "$dist_dir/$name.zip")'")
            fi
            echo "$dist_dir/$name.zip"
            ;;
        *)
            tar -C "$staging" -czf "$dist_dir/$name.tar.gz" "$name"
            echo "$dist_dir/$name.tar.gz"
            ;;
    esac
}

found=false
for platform in windows-x86_64 linux-x86_64 macos-arm64; do
    case "$platform" in
        windows-*) ext=zip exe=.exe ;;
        *) ext=tar.gz exe= ;;
    esac
    [ -f "$dist_dir/tessaly-editor-$version-$platform.$ext" ] || continue
    found=true
    rm -rf "$staging/in"
    editor=$(extract tessaly-editor "$platform")
    runtime=$(extract tessaly-runtime "$platform")
    cook=$(extract tessaly-cook "$platform")

    name="tessaly-$version-$platform"
    out="$staging/$name"
    rm -rf "$out"
    mkdir -p "$out"
    # The editor's folder brings the sample project and the licenses.
    cp -Rp "$editor/." "$out/"
    cp -p "$runtime/tessaly_runtime$exe" "$cook/tessaly-cook$exe" "$out/"
    chmod +x "$out/tessaly_editor$exe" "$out/tessaly_runtime$exe" "$out/tessaly-cook$exe"
    cp "$root/packaging/dist/README-sdk.md" "$out/README.md"
    archive "$name" "$platform"
done

if [ "$found" != true ]; then
    echo "no tessaly-editor-$version-* archive in $dist_dir" >&2
    exit 1
fi
