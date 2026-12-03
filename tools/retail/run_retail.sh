#!/usr/bin/env bash
# Retail side of a retail-compare run: plays a closed-loop pad queue
# (tools/retail/queues/*.txt) through the XInput proxy next to FFXII_TZA.exe.
# Retail starts only through Steam (-applaunch 595520), whose launch option
# runs build/run/retail-wrap.cmd -> ghost_launch.py on the hidden desktop;
# the proxy mutes the process. ffxii_pad.txt is removed on every exit, so the
# owner's controller works again. Kills only the PID ghost_launch wrote.
# Usage: run_retail.sh <tag> <queue file> [secs]
set -u
tag=$1; queue=$2; secs=${3:-300}
R=${RUN:-/a/AI/ffxii-win/lanes/retail-run}
X64="/e/SteamLibrary/steamapps/common/FINAL FANTASY XII THE ZODIAC AGE/x64"
PIDF=/a/AI/ffxii-win/run/retail/game.pid
if powershell -NoProfile -Command "if (Get-Process -Name FFXII_TZA -ErrorAction SilentlyContinue) { exit 0 } else { exit 1 }"; then
  echo "retail is already running (another chat?); not starting" >&2; exit 3
fi
cleanup() { rm -f "$X64/ffxii_pad.txt"; touch "$PIDF.stop"; }
trap cleanup EXIT
mkdir -p "$R/logs"; wlog=$R/logs/rt-$tag-clipwatch.log
rm -f "$PIDF" "$PIDF.stop"
# Clip watchdog (tools/retail/clip_watch.c): kills the game if the cursor is
# ever confined, whatever the route; refuses to start if it already is.
"$R/clip_watch.exe" "$(cygpath -w "$PIDF")" "$(cygpath -w "$wlog")" $((secs + 120)) &
wpid=$!
sleep 1
if ! kill -0 $wpid 2>/dev/null; then echo "clip watcher did not start (cursor already clipped?)" >&2; cat "$wlog"; exit 4; fi
cp "$R/XINPUT9_1_0.dll" "$X64/XINPUT9_1_0.dll" || exit 1
tr -d '\r' < "$queue" > "$X64/ffxii_pad.txt"
rm -f "$X64/ffxii_pad.log"
/f/steam/steam.exe -applaunch 595520 &
for _ in $(seq 600); do [ -s "$PIDF" ] && break; sleep 0.1; done
pid=$(tr -dc 0-9 < "$PIDF" 2>/dev/null)
[ -z "$pid" ] && { echo "no game.pid after 60 s" >&2; exit 1; }
echo "retail pid $pid"
end=$((SECONDS + secs))
alive() { tasklist //FI "PID eq $pid" //NH 2>/dev/null | grep -q " $pid "; }
while [ $SECONDS -lt $end ] && alive; do
  grep -q 'q done at poll' "$X64/ffxii_pad.log" 2>/dev/null && { sleep 2; break; }
  sleep 1
done
taskkill //PID "$pid" //T //F >/dev/null 2>&1
touch "$PIDF.stop"; wait $wpid; echo "clip watcher exit $? (0 never clipped, 2 clipped and killed)"; cat "$wlog"
cp "$X64/ffxii_pad.log" "$R/logs/rt-$tag.log" 2>/dev/null
echo "[run] stopped after $SECONDS s" >> "$R/logs/rt-$tag.log"
grep -E 'q [0-9]+ poll|q done|mute' "$R/logs/rt-$tag.log" | grep -v ' press ' | tail -30
