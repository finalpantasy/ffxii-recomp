#!/usr/bin/env bash
# Scripted-input profiling run: starts the recomp headless and muted through
# build/run/run-win.sh (hidden desktop, BelowNormal) and samples it with
# tools/hotprof (Rust) over a window of the run.
# Usage from Git Bash:
#   bash tools/profile_run.sh <tag> <input-script> <delay-s> <sample-s> [run-secs] [ENV=value ...]
# Example (Inner Ward save, corridor and boss fights at 120 fps):
#   FFXII_DATA=A:/AI/ffxii-win/run/data-iw RECOMP_ARGS="--fps 120" \
#     bash tools/profile_run.sh fight120 fight7.txt 200 60 300
# Output: A:/AI/ffxii-win/run/prof-<tag>.txt (report, names demangled) and
# prof-<tag>.tsv (thread kind name samples pct). Measure only at low
# machine load; the report prints the load at start and end.
set -u
tag=$1; input=$2; delay=$3; samp=$4; secs=${5:-$((delay + samp + 20))}
shift 4; [ $# -gt 0 ] && shift
HERE=$(cd "$(dirname "$0")/.." && pwd)
R=/a/AI/ffxii-win/run
EXE=${FFXII_WIN_EXE:-/a/AI/ffxii-win/build/bin/ffxii_recomp.exe}
HOTPROF=${HOTPROF:-/a/AI/ffxii-win/cargo-target/release/hotprof.exe}
[ -x "$HOTPROF" ] || { echo "build tools/hotprof first (cargo build --release)"; exit 1; }
load() { powershell -NoProfile -Command "(Get-CimInstance Win32_Processor | Measure-Object -Property LoadPercentage -Average).Average"; }
l0=$(load)
rm -f "$R/win-$tag.pid"
bash "$HERE/build/run/run-win.sh" "$tag" "$input" "$secs" "$@" &
rw=$!
sleep 2
"$HOTPROF" --exe "$(cygpath -w "$EXE")" --pidfile "$(cygpath -w "$R/win-$tag.pid")" \
  --delay "$delay" --secs "$samp" --out "$(cygpath -w "$R/prof-$tag")"
l1=$(load)
/a/msys64/ucrt64/bin/c++filt < "$R/prof-$tag.txt" > "$R/prof-$tag.dm.txt" 2>/dev/null && mv "$R/prof-$tag.dm.txt" "$R/prof-$tag.txt"
sed -i "1a machine load: ${l0}% at start, ${l1}% at end of sampling" "$R/prof-$tag.txt"
wait $rw
grep -E "fps|fatal" "$R/win-$tag.log" | tail -3
