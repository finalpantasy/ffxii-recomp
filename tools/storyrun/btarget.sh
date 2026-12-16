#!/bin/bash
# usage: btarget.sh run port : Trial Mode stage 1 fight; open Party repeatedly and try to remove each active member
R=$1; P=$2  # lane paths: A:/AI/ffxii-win/lanes/coverage-run (copy there to run)
cd /a/AI/ffxii-win/lanes/coverage-run
rm -rf data-$R $R; cp -r data-029 data-$R; mkdir $R
export FFXII_DEV_EXE=$(cygpath -w /a/AI/ffxii-win/lanes/sstest/ffxii_recomp.exe) FFXII_GAME_DIR='E:\SteamLibrary\steamapps\common\FINAL FANTASY XII THE ZODIAC AGE' FFXII_DEV_PATH='A:\msys64\ucrt64\bin'
D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"; O=$R/bt.txt; S=A:/AI/ffxii-win/lanes/coverage-run/$R
$D launch --data "A:/AI/ffxii-win/lanes/coverage-run/data-$R" --run-dir "$S" --secs 420 --settings keep | tail -1 > $O
sleep 65; $D tap dpdown; sleep 1; $D tap b; sleep 4; $D tap b; sleep 6; $D tap b; sleep 3; $D tap b; sleep 34
for k in 1 2 3 4 5 6; do
  for t in 1 2 3 4 5 6; do $D tap y; sleep 2; $D state | head -1 | grep -q "flags 1002" && break; $D tap a; sleep 3; done
  $D tap b; sleep 1.5
  pos=0
  for row in 1 3 4; do
    while [ $pos -lt $row ]; do $D tap dpdown; sleep 0.4; pos=$((pos+1)); done
    $D tap b; sleep 0.6; $D shot "$S/r${k}_$row.png" >/dev/null 2>&1; $D tap b; sleep 0.6
  done
  $D tap a; sleep 0.7; $D tap a; sleep 0.7; $D tap a; sleep 6
done
echo "$(grep -c FATAL $R/dev-$P.log) FATAL" >> $O; $D stop >/dev/null 2>&1
