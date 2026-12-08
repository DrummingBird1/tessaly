#!/usr/bin/env bash
# Prints the Downloads section of a release's notes.
#
#   packaging/downloads-notes.sh VERSION REPOSITORY
#
# REPOSITORY is owner/name, for the attestation command.
set -euo pipefail

if [ $# -ne 2 ]; then
    echo "usage: $0 VERSION REPOSITORY" >&2
    exit 2
fi
version=$1
repo=$2

cat << NOTES
## Downloads

**Start here:** \`tessaly-$version-<platform>\` has the editor, the
runtime and the cooker in one folder, with a sample project:
\`tessaly-$version-windows-x86_64.zip\`, \`tessaly-$version-linux-x86_64.tar.gz\`
or \`tessaly-$version-macos-arm64.tar.gz\` (Apple silicon). Its README
shows how to make a game. Beacons, the demo game, has its own download,
also for Android (arm64).

\`SHA256SUMS.txt\` has the checksums, and every file has a build
provenance attestation: \`gh attestation verify <file> --repo $repo\`.
The programs are not code-signed yet: Windows SmartScreen may warn about
them, and the macOS programs are not notarized. See the
[code signing policy](https://github.com/$repo/blob/main/docs/CODE_SIGNING.md). The crates are on
[crates.io](https://crates.io/crates/tessaly) and their documentation on
[docs.rs](https://docs.rs/tessaly).
NOTES
