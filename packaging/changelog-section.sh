#!/usr/bin/env bash
# Prints the section of CHANGELOG.md for one release, without its heading:
# the release notes of the GitHub release.
#
#   packaging/changelog-section.sh 1.0.0       # the section "## 1.0.0 ..."
#   packaging/changelog-section.sh Unreleased  # the section "## Unreleased"
#
# Fails when the changelog has no such section or the section is empty, so
# a release is never drafted without notes.
set -euo pipefail

if [ $# -ne 1 ]; then
    echo "usage: $0 VERSION" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)

# The heading is "## <version>" followed by the end of the line or a space
# (for example "## 1.0.0 (2026-12-20)").
notes=$(awk -v version="$1" '
    /^## / {
        if (found) exit
        heading = substr($0, 4)
        if (heading == version || index(heading, version " ") == 1) { found = 1; next }
    }
    found { print }
' "$root/CHANGELOG.md")

# Drop the blank lines around the section.
notes=$(printf '%s\n' "$notes" | sed -e '/./,$!d')
if [ -z "${notes//[[:space:]]/}" ]; then
    echo "CHANGELOG.md has no section \"## $1\"" >&2
    exit 1
fi
printf '%s\n' "$notes"
