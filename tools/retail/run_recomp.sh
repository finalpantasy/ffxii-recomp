#!/usr/bin/env bash
# Recomp side of a retail-compare run: plays a closed-loop pad queue
# (tools/retail/queues/*.txt) through the padqueue Luau mod, windowless on the
# hidden desktop via ghost_launch, muted, BelowNormal, killed by PID.
# Usage: run_recomp.sh <tag> <queue file> [secs]
# Env: RUN (run folder, default A:/AI/ffxii-win/lanes/retail-run),
#      EXE (default A:/AI/ffxii-win/ffxii_recomp-hostrcp.exe).
set -u
here=$(cd "$(dirname "$0")" && pwd)
tag=$1; queue=$2; secs=${3:-180}
R=${RUN:-/a/AI/ffxii-win/lanes/retail-run}
EXE=${EXE:-/a/AI/ffxii-win/ffxii_recomp-hostrcp.exe}
GHOST=$HOME/.claude/skills/ghost-godot/ghost_launch.py
GAME="E:/SteamLibrary/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE"
mods=$R/mods-$tag; rm -rf "$mods"; bash "$here/make_queue_mod.sh" "$queue" "$mods" >/dev/null
mkdir -p "$R/logs"
printf '# plugs in the virtual pad; the padqueue mod drives it\n9999 pad a 0.1\n' > "$R/plug-pad.txt"
cd "$R" || exit 1
export XDG_DATA_HOME=$(cygpath -m "$R/data")
export PATH="/a/msys64/ucrt64/bin:$PATH"
export SDL_AUDIO_DRIVER=dummy FFXII_TEST_INPUT=$(cygpath -m "$R/plug-pad.txt")
# FFXII_BACKGROUND=1: without it the recomp turns the game's ClipCursor into SDL
# relative mouse mode, which grabs the real mouse even on the hidden desktop.
export FFXII_BACKGROUND=1
log=$R/logs/rc-$tag.log; pidf=$R/rc-$tag.pid; rm -f "$pidf"
GHOST_PIDFILE=$(cygpath -w "$pidf") GHOST_MEM_GB=24 \
  python -I "$GHOST" "$(cygpath -w "$EXE")" --game-dir "$GAME" --mods-dir "$(cygpath -m "$mods")" > "$log" 2>&1 &
gl=$!
for _ in $(seq 50); do [ -s "$pidf" ] && break; sleep 0.1; done
pid=$(cat "$pidf" 2>/dev/null)
[ -n "$pid" ] && powershell -NoProfile -Command "(Get-Process -Id $pid).PriorityClass='BelowNormal'" >/dev/null 2>&1
echo "pid $pid" >> "$log.run"
end=$((SECONDS + secs))
while kill -0 $gl 2>/dev/null && [ $SECONDS -lt $end ]; do
  grep -q 'q done at poll' "$log" 2>/dev/null && { sleep 2; break; }
  sleep 1
done
if kill -0 $gl 2>/dev/null; then
  [ -n "$pid" ] && taskkill //PID "$pid" //T //F >/dev/null 2>&1
  echo "[run] stopped after $SECONDS s" >> "$log"
fi
wait $gl; echo "[run] exit $?" >> "$log"
grep -E 'padqueue|q done|exit|fatal|FATAL' "$log" | grep -v 'peek ' | tail -40
