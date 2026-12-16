#!/bin/bash
# tomb.sh run port: save 029, maxout, story 3070, warp rui_a01 0xB8, walk to the nearest foe, let gambits fight
# Lane script copied from A:/AI/ffxii-win/lanes/coverage-run/agent-heap; run from that folder.
R=$1; P=$2; D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"; O=agent-heap/tomb-$R.txt
LANGX=us bash langlaunch.sh $R $P 0 > $O 2>&1
$D maxout all >> $O 2>&1
$D lua "ffxii.write_u16(0x2164480, 3070); return 1" >/dev/null
$D warp B8 0 >> $O 2>&1
$D npcs >> $O 2>&1
for i in $(seq 1 45); do
  s=$($D state 2>&1 | head -1); echo "$i $s" >> $O
  [ $i = 2 ] && $D tp 157.67 53.68 >> $O 2>&1
  case "$s" in *"flags 41 "*) $D tap a >/dev/null 2>&1; sleep 0.5; $D tap a >/dev/null 2>&1;; *"flags 0 "*) $D tap b >/dev/null 2>&1; sleep 1; $D tap b >/dev/null 2>&1; sleep 1; $D tap b >/dev/null 2>&1;; esac
  $D heal all >/dev/null 2>&1; $D revive all >/dev/null 2>&1
  [ $((i % 10)) = 5 ] && $D shot A:/AI/ffxii-win/lanes/coverage-run/agent-heap/tomb-$R-$i.png 2 >/dev/null 2>&1
  sleep 6
done
$D shot A:/AI/ffxii-win/lanes/coverage-run/agent-heap/tomb-$R.png 2 >/dev/null
echo "FATAL $(grep -c FATAL $R/*.log | head -1)" >> $O
$D stop >> $O 2>&1
