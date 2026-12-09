#!/usr/bin/env bash
# Renders the README banner and the social preview card to PNG with headless Edge or Chrome.
# Usage: tools/branding/render.sh   (from the repo root, Git Bash on Windows)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
out="$here/../../docs/assets"
browser="${BROWSER_EXE:-/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe}"
profile="$(mktemp -d)"
shot() { # html width height png
  "$browser" --headless=new --disable-gpu --hide-scrollbars --user-data-dir="$(cygpath -w "$profile")" \
    --force-device-scale-factor=1 --window-size="$2,$3" --screenshot="$(cygpath -w "$out/$4")" \
    "file:///$(cygpath -m "$here/$1")" >/dev/null 2>&1
}
shot banner.html 1280 360 banner.png
shot social.html 1280 640 social-preview.png
rm -rf "$profile"
ls -l "$out"/banner.png "$out"/social-preview.png
