#!/usr/bin/env bash
# relift.sh: after editing analysis/maps (lifter.manifest, functions.tsv, ...),
# relift into generated/full and recompile only the generated files that changed.
#
# Run from Git Bash or MSYS2 on the Windows host. The lifter runs in WSL
# (SwARc's supported host); the compile runs in the Windows build tree.
# The lifter writes a file only when its text changed, and a manifest `hook`
# line changes only the file holding that function, so a typical relift
# (dozens of hooks) recompiles a handful of files: about 1 minute in total
# (measured 2026-12-17: 27 hooks -> 2 changed files, 47 s lift, 13 s compile).
#
#   tools/relift.sh            relift, then build the lifted library
#   tools/relift.sh --dry-run  relift into a scratch copy and list what would change
#
# Environment (defaults match the documented host layout):
#   FFXII_EXE_WSL   game exe as a WSL path
#   FFXII_LIFTER    recomp_lift built in WSL (build/swarc/tools/lifter_x86/recomp_lift)
#   FFXII_BUILD     Windows build tree (configured per AGENTS.md)
#   FFXII_ENV       script that puts clang/ninja on PATH for the build tree
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WROOT="$(cygpath -m "$ROOT")"                       # F:/... for wslpath
WSL_ROOT="$(MSYS_NO_PATHCONV=1 wsl -e wslpath -u "$WROOT" | tr -d '\r')"
: "${FFXII_EXE_WSL:=/mnt/e/SteamLibrary/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE/x64/FFXII_TZA.exe}"
: "${FFXII_LIFTER:=$WSL_ROOT/build/swarc/tools/lifter_x86/recomp_lift}"
: "${FFXII_BUILD:=A:/AI/ffxii-win/build}"
: "${FFXII_ENV:=/a/AI/ffxii-win/env.sh}"

dry=0
[[ "${1:-}" == "--dry-run" ]] && dry=1

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
# The lifter rejects CRLF manifest lines; feed it LF copies.
mkdir -p "$tmp/maps"
for f in functions.tsv jumptables.tsv exports.tsv lifter.manifest; do
  sed 's/\r$//' < "$ROOT/analysis/maps/$f" > "$tmp/maps/$f"
done

out="$ROOT/generated/full"
if (( dry )); then
  cp -r "$out" "$tmp/out"
  out="$tmp/out"
fi
touch "$tmp/stamp"
sleep 1

to_wsl() { MSYS_NO_PATHCONV=1 wsl -e wslpath -u "$(cygpath -m "$1")" | tr -d '\r'; }
WMAPS="$(to_wsl "$tmp/maps")"
WOUT="$(to_wsl "$out")"
start=$SECONDS
MSYS_NO_PATHCONV=1 wsl -e env FFXII_EXE="$FFXII_EXE_WSL" FFXII_LIFTER="$FFXII_LIFTER" \
  FFXII_SYMBOLS="$WMAPS" nice -n 10 bash "$WSL_ROOT/tools/lift_ffxii.sh" "$WOUT" > "$tmp/lift.log" 2>&1 || {
  echo "relift: lifter failed"; tail -20 "$tmp/lift.log"; exit 1; }
lift_s=$((SECONDS - start))
changed=$(find "$out" -maxdepth 1 -type f -newer "$tmp/stamp" | sort)
n=$(printf '%s' "$changed" | grep -c . || true)
echo "relift: lift ${lift_s} s, ${n} generated file(s) changed"
[[ -n "$changed" ]] && printf '  %s\n' $(basename -a $changed)
grep -E "unimplemented sites" "$tmp/lift.log" | tail -1 || true
(( dry )) && exit 0

start=$SECONDS
# shellcheck disable=SC1090
source "$FFXII_ENV"
nice -n 10 ninja -C "$FFXII_BUILD" ffxii_lifted
echo "relift: compile $((SECONDS - start)) s (link the exe or lane as usual)"
