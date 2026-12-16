#!/bin/bash
# usage: bswap.sh run port : Trial Mode stage 1 fight; Y -> Party; swap Balthier out, Vaan in; try targeted Ashe
R=$1; P=$2  # lane paths: A:/AI/ffxii-win/lanes/coverage-run (copy there to run)
cd /a/AI/ffxii-win/lanes/coverage-run
rm -rf data-$R $R; cp -r data-029 data-$R; mkdir $R
export FFXII_DEV_EXE=$(cygpath -w /a/AI/ffxii-win/lanes/sstest/ffxii_recomp.exe) FFXII_GAME_DIR='E:\SteamLibrary\steamapps\common\FINAL FANTASY XII THE ZODIAC AGE' FFXII_DEV_PATH='A:\msys64\ucrt64\bin'
D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"; O=$R/bs.txt; S=A:/AI/ffxii-win/lanes/coverage-run/$R
$D launch --data "A:/AI/ffxii-win/lanes/coverage-run/data-$R" --run-dir "$S" --secs 300 --settings keep | tail -1 > $O
sleep 65; $D tap dpdown; sleep 1; $D tap b; sleep 4; $D tap b; sleep 6; $D tap b; sleep 3; $D tap b; sleep 14
st() { echo "$1 $($D state 2>&1 | tr '\n' ' ')" >> $O; $D shot "$S/$1.png" >/dev/null 2>&1; }
st e0
sleep 20; for t in 1 2 3 4 5 6; do $D tap y; sleep 2; $D state | head -1 | grep -q "flags 1002" && break; $D tap a; sleep 3; done; $D tap b; sleep 2; st p0
$D tap dpdown; sleep 1; $D tap b; sleep 2; st p1
$D tap dpup; sleep 1; $D tap b; sleep 2; st p2
for i in 1 2 3 4; do $D tap dpdown; sleep 0.7; done; $D tap b; sleep 1; st p3
sleep 2; st p4
$D tap a; sleep 1; $D tap a; sleep 1; $D tap a; sleep 3; st f1
sleep 8; st f2
echo "$(grep -c FATAL $R/dev-$P.log) FATAL" >> $O; $D stop >/dev/null 2>&1
