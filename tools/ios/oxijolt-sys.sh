#!/bin/sh
# Prints the path of a copy of oxijolt-sys that builds for iOS.
#
# oxijolt-sys 1.6, the Jolt Physics binding under tessaly_physics, refuses
# every target it has not registered, and iOS is not registered. This script
# copies the oxijolt-sys that Cargo.lock names from Cargo's registry into
# target/oxijolt-sys-ios/ and applies oxijolt-sys-ios.patch next to it, which
# registers the iOS targets and tells CMake the iOS architecture and SDK.
# bundle.sh builds with the copy as a path override, so Cargo.lock does not
# change:
#
#   cargo build --config "paths=[\"$(tools/ios/oxijolt-sys.sh)\"]" ...
#
# The copy is made again when the patch or the locked version changes.
# Remove this script and its use in bundle.sh once an oxijolt-sys release
# builds for iOS; the patch's header has the change proposed upstream.
#
# usage: tools/ios/oxijolt-sys.sh
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
patch_file="$root/tools/ios/oxijolt-sys-ios.patch"

# The package's manifest in Cargo's registry; `cargo metadata` downloads it
# if needed.
manifest=$(cd "$root" && cargo metadata --format-version 1 --locked |
    perl -ne 'while (m{"manifest_path":"([^"]*/oxijolt-sys-[^"/]*/Cargo\.toml)"}g) { print "$1\n" }' |
    head -n 1)
if [ -z "$manifest" ]; then
    echo "oxijolt-sys is not in the dependency graph" >&2
    exit 1
fi
source=$(dirname "$manifest")

copy="${CARGO_TARGET_DIR:-$root/target}/oxijolt-sys-ios/$(basename "$source")"
if ! cmp -s "$patch_file" "$copy/.tessaly-ios.patch" 2>/dev/null; then
    rm -rf "$copy" "$copy.tmp"
    mkdir -p "$(dirname "$copy")"
    cp -R "$source" "$copy.tmp"
    chmod -R u+w "$copy.tmp"
    patch -p1 -s -d "$copy.tmp" < "$patch_file" >&2
    cp "$patch_file" "$copy.tmp/.tessaly-ios.patch"
    mv "$copy.tmp" "$copy"
fi
echo "$copy"
