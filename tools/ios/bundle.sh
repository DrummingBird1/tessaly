#!/bin/sh
# Builds the `ios_app` example and wraps it into an iOS app bundle.
#
# Runs on macOS with Xcode's command-line tools and the Rust targets
# aarch64-apple-ios (devices) or aarch64-apple-ios-sim (the simulator).
#
# usage: tools/ios/bundle.sh [--simulator] [--release] [--run]
#                            [--sign IDENTITY --profile FILE.mobileprovision]
#                            [-- APP ARGUMENTS]
#
#   --simulator  build for the iOS simulator on Apple silicon (default: devices)
#   --release    build with optimizations
#   --run        install the app in the booted simulator, booting one if
#                needed, and run it with its output in this terminal
#   --sign       code-sign for devices with your own signing identity and
#                provisioning profile; the simulator needs no identity
#
# Prints the path of the app bundle. Installing on a device is left to you,
# for example with `xcrun devicectl device install app`.
set -eu

target=aarch64-apple-ios
platform=iPhoneOS
profile=debug
cargo_profile=
run=0
identity=
provisioning=
while [ $# -gt 0 ]; do
    case "$1" in
        --simulator) target=aarch64-apple-ios-sim; platform=iPhoneSimulator ;;
        --release) profile=release; cargo_profile=--release ;;
        --run) run=1 ;;
        --sign) identity=$2; shift ;;
        --profile) provisioning=$2; shift ;;
        --) shift; break ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done
if [ "$run" = 1 ] && [ "$platform" != iPhoneSimulator ]; then
    echo "--run needs --simulator" >&2
    exit 2
fi

root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
export IPHONEOS_DEPLOYMENT_TARGET=16.0
# oxijolt-sys 1.6, the physics binding, has no iOS targets yet; build with
# a patched copy of it (see oxijolt-sys.sh).
oxijolt_sys=$(tools/ios/oxijolt-sys.sh)
# shellcheck disable=SC2086 # cargo_profile is empty or one flag.
cargo build -p tessaly_render --example ios_app --target "$target" $cargo_profile \
    --config "paths=[\"$oxijolt_sys\"]"

out="target/$target/$profile/examples"
app="$out/TessalyExamples.app"
rm -rf "$app"
mkdir -p "$app"
cp "$out/ios_app" "$app/TessalyExamples"
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>Tessaly examples</string>
    <key>CFBundleExecutable</key><string>TessalyExamples</string>
    <key>CFBundleIdentifier</key><string>org.tessaly.examples</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>TessalyExamples</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>1.0.1</string>
    <key>CFBundleVersion</key><string>2</string>
    <key>CFBundleSupportedPlatforms</key><array><string>$platform</string></array>
    <key>LSRequiresIPhoneOS</key><true/>
    <key>MinimumOSVersion</key><string>16.0</string>
    <key>UIDeviceFamily</key><array><integer>1</integer><integer>2</integer></array>
    <key>UILaunchScreen</key><dict/>
    <key>UIRequiredDeviceCapabilities</key><array><string>arm64</string><string>metal</string></array>
    <key>UIRequiresFullScreen</key><true/>
    <key>UIStatusBarHidden</key><true/>
</dict>
</plist>
PLIST

if [ -n "$identity" ]; then
    if [ -z "$provisioning" ]; then
        echo "--sign needs --profile with a provisioning profile" >&2
        exit 2
    fi
    cp "$provisioning" "$app/embedded.mobileprovision"
    codesign --force --sign "$identity" --timestamp=none "$app"
elif [ "$platform" = iPhoneSimulator ]; then
    # The simulator runs ad-hoc signed apps.
    codesign --force --sign - --timestamp=none "$app"
fi
echo "$app"

if [ "$run" = 1 ]; then
    if ! xcrun simctl list devices booted | grep -q Booted; then
        device=$(xcrun simctl list devices available | grep -m1 -E '^ +iPhone' | sed -E 's/.*\(([0-9A-F-]{36})\).*/\1/')
        xcrun simctl boot "$device"
    fi
    xcrun simctl install booted "$app"
    xcrun simctl launch --console-pty --terminate-running-process booted org.tessaly.examples "$@"
fi
