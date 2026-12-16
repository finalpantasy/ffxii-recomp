#!/bin/bash
# Story runner: one game session, a list of story stages, cheats on, x4 speed.
# usage: storyrun.sh <run> <port> <stages.tsv> <first line> <count> [stage secs]
# stages.tsv lines: <story value> <value before> <map id 0x...> <map name>
# For each stage: story = value before, warp to the map, then drive it: skip
# movies, tap B through events, kill foes in battle (pin 1 HP + act), heal,
# close save prompts. Logs one result row per stage and flags crashes
# (dev port gone), freezes (tick counter stopped), FATALs and log errors.
cd /a/AI/ffxii-win/lanes/coverage-run
R=$1; P=$2; ST=$3; FIRST=$4; N=$5; SECS=${6:-75}
DEV=/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe; D="$DEV --port $P"
O=agent-story/run-$R.tsv; L=agent-story/run-$R.log; : > $L; t0=$(date +%s)
SRC=${SRC:-data-029} EXE="${EXE:-A:\AI\ffxii-win\lanes\coverage-run\ffxii_recomp-kimi3.exe}" DEV=$DEV PORT=$P \
  timeout 300 bash cheat/start2.sh $R ${CAP:-590} >> $L 2>&1
$D pos >/dev/null 2>&1 || { echo "launch retry" >> $L; sleep 15; t0=$(date +%s); SRC=${SRC:-data-029} EXE="${EXE:-A:\AI\ffxii-win\lanes\coverage-run\ffxii_recomp-kimi3.exe}" DEV=$DEV PORT=$P timeout 300 bash cheat/start2.sh $R ${CAP:-590} >> $L 2>&1; }
$D pos >/dev/null 2>&1 || { echo "run $R: no field after boot" >> $L; $D stop >/dev/null 2>&1; exit 1; }
LOG=c$R/dev-$P.log
SPEED='ffxii.write_u32(0x1FD4A98,2); ffxii.write_u8(0x2064AD2,1); return 1'
MOV='local m=ffxii.read_u64(0x1F81218); if m==0 then return 0 end; return ffxii.read_u32(m+4)'
SKIP='local m=ffxii.read_u64(0x1F81218); ffxii.write_u32(m+4,5); return 1'
STORY='return ffxii.read_u16(0x2164480)'
$D lua "dev.pinfoes(1)" >/dev/null 2>&1; $D lua -f agent-story/sr.luau >> $L 2>&1

sed -n "${FIRST},$((FIRST+N-1))p" $ST | while IFS=$'\t' read V PREV MAP NAME; do
  [ "$MAP" = "-" ] && continue
  [ $(( $(date +%s) - t0 + SECS + 15 )) -gt ${CAP:-590} ] && { echo "out of session time before $V" >> $L; break; }
  f0=$(grep -c FATAL $LOG)
  $D lua "ffxii.write_u16(0x2164480, ${PREV:-0}); return 1" >/dev/null 2>&1
  w=$($D warp ${MAP#0x} 0 2>&1 | tail -1 | tr -d '\r')
  s0=$(date +%s); lastt=-1; still=0; maps=""; skips=0; kills=0; taps=0; res=timeout; field=0
  while [ $(( $(date +%s) - s0 )) -lt $SECS ]; do
    s=$($D state 2>&1 | head -1 | tr -d '\r')
    case "$s" in *ticks*) ;; *) res=CRASH; [ $(( $(date +%s) - t0 )) -ge $(( ${CAP:-590} - 5 )) ] && res=session-cap; break;; esac
    t=$(echo "$s" | awk '{print $2}'); fl=$(echo "$s" | awk '{print $4}'); mp=$(echo "$s" | awk '{print $6}')
    case " $maps " in *" $mp "*) ;; *) maps="$maps $mp";; esac
    if [ "$t" = "$lastt" ]; then still=$((still+1)); [ $still -ge 6 ] && { res=FREEZE; break; }; else still=0; fi; lastt=$t
    ps=$($D lua "return dev.srpoll()" 2>&1 | tail -1 | tr -d '"\r'); mv=${ps%% *}; sv=${ps##* }
    if [ "$mv" = 3 ]; then skips=$((skips+1))
    elif [ "$fl" = 41 ]; then $D act e3 4 foe >/dev/null 2>&1; $D heal >/dev/null 2>&1; $D revive all >/dev/null 2>&1; kills=$((kills+1)); field=$((field+1)); [ "$sv" -ge "$V" ] 2>/dev/null && [ $field -ge 2 ] && { res=advanced; break; }; [ $field -ge ${BATTLESTOP:-12} ] && { res=battle-stall; break; }
    elif [ "$fl" = 339203 ]; then $D tap a >/dev/null 2>&1
    elif [ "$fl" = 0 -o "$fl" = 400 ]; then
      field=$((field+1))
      [ "$sv" -ge "$V" ] 2>/dev/null && [ $field -ge 2 ] && { res=advanced; break; }
      [ $field -ge ${FIELDSTOP:-8} ] && { res=field-stall; break; }
      $D tap b >/dev/null 2>&1; taps=$((taps+1))
    else $D tap b >/dev/null 2>&1; taps=$((taps+1)); field=0; fi
    sleep 2
  done
  f1=$(grep -c FATAL $LOG)
  printf '%s\t%s\t%s\t%s\t%s\tstory %s\tsecs %s\tmaps%s\tskips %s\tbattle %s\ttaps %s\tfatal %s\t%s\n' \
    "$R" "$V" "$PREV" "$MAP" "$NAME" "${sv:-?}" $(( $(date +%s) - s0 )) "$maps" $skips $kills $taps $((f1-f0)) "$res" >> $O
  [ "$res" = session-cap ] && break; [ "$res" = CRASH ] && { tail -40 $LOG > agent-story/crash-$R-$V.txt; break; }
  [ "$res" = FREEZE ] && { $D shot agent-story/freeze-$R-$V.png 2 >/dev/null 2>&1; [ -x "$HOTPROF" ] && "$HOTPROF" --exe "${EXE}" --pidfile "A:/AI/ffxii-win/lanes/coverage-run/c$R/dev-$P.ghostpid" --secs 8 --depth 24 --top 25 --out "A:/AI/ffxii-win/lanes/coverage-run/agent-story/freeze-$R-$V" >/dev/null 2>&1; break; }
done
echo "session end $(( $(date +%s) - t0 )) s, FATAL total $(grep -c FATAL $LOG)" >> $L
$D stop >/dev/null 2>&1
