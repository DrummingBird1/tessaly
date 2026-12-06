#!/bin/sh
# Starts Beacons with the assets next to this script. Arguments are passed
# on to the game, for example --language he or --backend vulkan.
here=$(cd "$(dirname "$0")" && pwd)
exec "$here/tessaly_demo" --assets "$here/assets" "$@"
