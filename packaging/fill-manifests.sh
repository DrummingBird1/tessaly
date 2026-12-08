#!/usr/bin/env bash
# Fills the package-manager templates in packaging/ with a release's version
# and checksums, ready to submit (see packaging/README.md).
#
#   packaging/fill-manifests.sh VERSION SHA256SUMS.txt OUT_DIR
#
# SHA256SUMS.txt is the checksum file of the GitHub release, in the format
# of `sha256sum`. OUT_DIR receives winget/, scoop/, homebrew/ and aur/.
# Fails if an archive the templates need is missing from the checksums or
# a placeholder is left over.
set -euo pipefail

if [ $# -ne 3 ]; then
    echo "usage: $0 VERSION SHA256SUMS.txt OUT_DIR" >&2
    exit 2
fi
version=$1
sums=$2
out=$3
root=$(cd "$(dirname "$0")/.." && pwd)

# The checksum of the bundle (the editor, the runtime and the cooker) for
# one platform.
checksum() {
    local file="tessaly-$version-$1"
    local sum
    sum=$(awk -v f="$file" '$2 == f || $2 == "*" f { print $1 }' "$sums")
    if [ -z "$sum" ]; then
        echo "$sums has no checksum for $file" >&2
        exit 1
    fi
    echo "$sum"
}

sha_windows=$(checksum windows-x86_64.zip)
sha_linux=$(checksum linux-x86_64.tar.gz)
sha_macos=$(checksum macos-arm64.tar.gz)
# Arch versions cannot contain hyphens: 1.0.0-rc.1 becomes 1.0.0rc.1, which
# pacman also sorts before 1.0.0.
aur_pkgver=${version//-/}

rm -rf "$out"
mkdir -p "$out"
for dir in winget scoop homebrew aur; do
    cp -R "$root/packaging/$dir" "$out/$dir"
done
find "$out" -type f | while read -r file; do
    sed -i.bak \
        -e "s/@VERSION@/$version/g" \
        -e "s/@AUR_PKGVER@/$aur_pkgver/g" \
        -e "s/@SHA256_WINDOWS_X86_64@/$sha_windows/g" \
        -e "s/@SHA256_LINUX_X86_64@/$sha_linux/g" \
        -e "s/@SHA256_MACOS_ARM64@/$sha_macos/g" \
        -e "/^# Template: packaging\/fill-manifests.sh/d" \
        "$file"
    rm "$file.bak"
done

# winget expects the manifests in manifests/t/Tessaly/Editor/<version>.
mkdir -p "$out/winget/manifests/t/Tessaly/Editor/$version"
mv "$out"/winget/*.yaml "$out/winget/manifests/t/Tessaly/Editor/$version/"

if grep -rn '@[A-Z0-9_]*@' "$out"; then
    echo "placeholders left in $out" >&2
    exit 1
fi
echo "filled the manifests for $version in $out"
