#!/bin/bash
# Stall runner: for stalled story stages, try every placed talk object.
# usage: stallrun.sh <run> <port> <stalls.tsv> [per-stage secs]
# stalls.tsv lines: <story value> <value before> <map id 0x...> <map name>
# Per stage: story = value before, warp (entrance 0), then for each placed
# talkable (nearest first): tap a, tp beside it, talk <id>, tap b x3; when the
# story value reaches the stage value, tap b until flags are 0/400 and record
# the id. Results append to agent-story/stall-results.tsv:
#   value, map, result (advanced-by <id> | no-trigger-found | crash | freeze), fatal
cd /a/AI/ffxii-win/lanes/coverage-run
R=$1; P=$2; ST=$3; SECS=${4:-150}
DEV=/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe; D="$DEV --port $P"
O=agent-story/stall-results.tsv; L=agent-story/stall-$R.log; : > $L
export FFXII_DEV_EXE='A:\AI\ffxii-win\lanes\coverage-run\ffxii_recomp-kimi3.exe' FFXII_GAME_DIR='E:\SteamLibrary\steamapps\common\FINAL FANTASY XII THE ZODIAC AGE' FFXII_DEV_PATH='A:\msys64\ucrt64\bin'
t0=$(date +%s)
SRC=${SRC:-data-029} EXE="$FFXII_DEV_EXE" DEV=$DEV PORT=$P timeout 300 bash cheat/start2.sh $R 590 >/dev/null 2>&1
$D pos >/dev/null 2>&1 || { echo "run $R: no field after boot" >> $L; $D stop >/dev/null 2>&1; exit 1; }
LOG=c$R/dev-$P.log
$D lua "dev.pinfoes(1)" >/dev/null 2>&1; $D lua -f agent-story/sr.luau >> $L 2>&1
# one poll: skips movies, handles battle/prompts; sets FL, SV, TK, CR
poll() {
  local s=$($D state 2>&1 | head -1 | tr -d '\r')
  case "$s" in *ticks*) ;; *) CR=1; return;; esac
  TK=$(echo "$s" | awk '{print $2}'); FL=$(echo "$s" | awk '{print $4}')
  local ps=$($D lua "return dev.srpoll()" 2>&1 | tail -1 | tr -d '"\r'); MV=${ps%% *}; SV=${ps##* }
  if [ "$FL" = 41 ]; then $D act e3 4 foe >/dev/null 2>&1; $D heal >/dev/null 2>&1; $D revive all >/dev/null 2>&1
  elif [ "$FL" = 339203 ]; then $D tap a >/dev/null 2>&1; fi
}
while IFS=$'\t' read V PREV MAP NAME; do
  [ -z "$V" -o "$MAP" = "-" ] && continue
  [ $(( $(date +%s) - t0 + SECS + 20 )) -gt 590 ] && { echo "$V $MAP $NAME out-of-session-time" >> $L; echo "$V	$MAP	session-time-left-short(rerun)	-" >> agent-story/stall-skipped.tsv; continue; }
  f0=$(grep -c FATAL $LOG); s0=$(date +%s); CR=0; res=no-trigger-found; SV=0; tried=0
  $D lua "ffxii.write_u16(0x2164480, ${PREV:-0}); return 1" >/dev/null 2>&1
  $D warp ${MAP#0x} 0 >/dev/null 2>&1
  # settle: wait for a free field (flags 0/400) for 2 polls, tapping B / skipping movies
  ok=0; for i in $(seq 1 20); do poll; [ $CR = 1 ] && break
    if [ "$FL" = 0 -o "$FL" = 400 ]; then ok=$((ok+1)); [ $ok -ge 2 ] && break; else ok=0; $D tap b >/dev/null 2>&1; fi; sleep 2; done
  if [ $CR = 0 ]; then
    [ "$SV" -ge "$V" ] 2>/dev/null && res="advanced-by warp"
    tl=$($D talkables 400 2>&1 | tr -d '\r' | grep -v unplaced | grep ' g' | sort -t= -k2 -n | awk '{print $1, $5, $7}')
    # sort nearest first by d= value
    tl=$($D talkables 400 2>&1 | tr -d '\r' | grep -v unplaced | grep -E '^[0-9A-Fa-f]+ g' | sed -E 's/.*d=([0-9.]+).*/& \1/' | awk '{print $NF, $1, $5, $7}' | sort -n | awk '{print $2, $3, $4}')
    echo "$V $MAP objects: $(echo "$tl" | wc -l)" >> $L
    while read id x z; do
      [ "$res" != no-trigger-found ] && break
      [ -z "$id" ] && continue
      [ $(( $(date +%s) - s0 )) -gt $SECS ] && { res="no-trigger-found"; echo "$V $MAP stage-time-limit after $tried" >> $L; break; }
      tried=$((tried+1))
      $D tap a >/dev/null 2>&1
      $D tp $x $(awk -v z=$z 'BEGIN{print z-1.5}') >/dev/null 2>&1
      $D talk $id >/dev/null 2>&1
      for k in 1 2 3; do $D tap b >/dev/null 2>&1; poll; [ $CR = 1 ] && break; done
      [ $CR = 1 ] && break
      # wait out any event: movies skipped, B tapped, until free again
      for k in 1 2 3 4 5 6 7 8 9 10; do
        { [ "$FL" = 0 -o "$FL" = 400 ] && [ "$MV" != 3 ]; } && break
        $D tap b >/dev/null 2>&1; sleep 1; poll; [ $CR = 1 ] && break
      done
      [ $CR = 1 ] && break
      if [ "$SV" -ge "$V" ] 2>/dev/null; then
        res="advanced-by $id"
        for k in $(seq 1 25); do poll; [ $CR = 1 ] && break; if [ "$FL" = 0 -o "$FL" = 400 ]; then break; fi; $D tap b >/dev/null 2>&1; sleep 1; done
      fi
      # freeze check
      t1=$TK; sleep 1; poll; [ "$TK" = "$t1" -a $CR = 0 ] && { sleep 6; poll; [ "$TK" = "$t1" ] && res=freeze; }
      [ "$res" = freeze ] && break
    done <<< "$tl"
  fi
  [ $CR = 1 ] && [ $(( $(date +%s) - t0 )) -ge 480 ] && { echo "$V cap-kill, rerun" >> $L; break; }
  [ $CR = 1 ] && { res=crash; tail -40 $LOG > agent-story/stall-crash-$R-$V.txt; }
  f1=$(grep -c FATAL $LOG)
  [ "$res" = freeze ] && { $D shot agent-story/stall-freeze-$R-$V.png 2 >/dev/null 2>&1; echo "freeze at $V $MAP log $LOG" >> $L; }
  printf '%s\t%s\t%s\t%s\n' "$V" "$NAME" "$res" "$((f1-f0))" >> $O
  [ "$res" = crash -o "$res" = freeze ] && break
done < $ST
echo "session end $(( $(date +%s) - t0 )) s, FATAL total $(grep -c FATAL $LOG)" >> $L
$D stop >/dev/null 2>&1
