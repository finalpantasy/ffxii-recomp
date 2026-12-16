#!/bin/bash
# usage: bitems.sh run port : Trial Mode stage 1 fight; battle menu > Items list shots, inventory
R=$1; P=$2  # lane paths: A:/AI/ffxii-win/lanes/coverage-run (copy there to run)
cd /a/AI/ffxii-win/lanes/coverage-run
rm -rf data-$R $R; cp -r data-029 data-$R; mkdir $R
export FFXII_DEV_EXE=$(cygpath -w /a/AI/ffxii-win/lanes/sstest/ffxii_recomp.exe) FFXII_GAME_DIR='E:\SteamLibrary\steamapps\common\FINAL FANTASY XII THE ZODIAC AGE' FFXII_DEV_PATH='A:\msys64\ucrt64\bin'
D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"; O=$R/bi.txt; S=A:/AI/ffxii-win/lanes/coverage-run/$R
$D launch --data "A:/AI/ffxii-win/lanes/coverage-run/data-$R" --run-dir "$S" --secs 300 --settings keep | tail -1 > $O
sleep 65; $D tap dpdown; sleep 1; $D tap b; sleep 4; $D tap b; sleep 6; $D tap b; sleep 3; $D tap b; sleep 34
st() { echo "$1 $($D state 2>&1 | head -1)" >> $O; $D shot "$S/$1.png" >/dev/null 2>&1; }
$D inventory potion >> $O 2>&1; $D inventory ether >> $O 2>&1
$D tap b; sleep 2; st m0
for i in 1 2 3 4; do $D tap dpdown; sleep 0.5; done; st m1
$D tap b; sleep 2; st i0
for pg in 1 2 3 4 5 6 7; do for i in 1 2 3 4 5 6 7 8; do $D tap dpdown 2 2; sleep 0.25; done; sleep 1; st pg$pg; done
$D tap a; sleep 1; $D tap a; sleep 1
echo "$(grep -c FATAL $R/dev-$P.log) FATAL" >> $O; $D stop >/dev/null 2>&1
