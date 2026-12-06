#!/usr/bin/env bash
# Prints the CHANGELOG.md section of one version (without its heading); these are the
# release notes on GitHub and in the app's update dialog. Fails if there is none.
#   scripts/changelog.sh 0.2.0
set -euo pipefail
VERSION="${1:?usage: changelog.sh <version>}"
FILE="$(cd "$(dirname "$0")/.." && pwd)/CHANGELOG.md"
awk -v v="$VERSION" '
  /^## / { if (found) exit; if ($0 ~ "^## \\[?" v "\\]?( |$)") { found = 1; next } }
  found { print }
  END { if (!found) exit 1 }
' "$FILE" | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}'
