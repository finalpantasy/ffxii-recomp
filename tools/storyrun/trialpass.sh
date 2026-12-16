#!/bin/bash
# usage: trialpass.sh run port : boot save 029's folder, start Trial Mode stage 1 (an engaged fight
# about 25 s after the title), pass log at $PL seconds, screenshots every 4 s from 85 s
R=$1; P=$2
cd /a/AI/ffxii-win/lanes/coverage-run
rm -rf data-$R $R; cp -r data-029 data-$R; mkdir $R
export FFXII_DEV_EXE=$(cygpath -w /a/AI/ffxii-win/lanes/sstest/ffxii_recomp.exe) FFXII_GAME_DIR='E:\SteamLibrary\steamapps\common\FINAL FANTASY XII THE ZODIAC AGE' FFXII_DEV_PATH='A:\msys64\ucrt64\bin' FFXII_D3D_PASSLOG=${PL:-95,100,105,110}
D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"; O=$R/tp.txt
$D launch --data "A:/AI/ffxii-win/lanes/coverage-run/data-$R" --run-dir "A:/AI/ffxii-win/lanes/coverage-run/$R" --secs 300 --settings keep | tail -1 > $O
sleep 65; $D tap dpdown; sleep 1; $D tap b; sleep 4; $D tap b; sleep 6; $D tap b; sleep 3; $D tap b; sleep 12
for n in $(seq 1 8); do $D shot "A:/AI/ffxii-win/lanes/coverage-run/$R/p$n.png" >/dev/null 2>&1; echo "p$n $(date +%s) $($D state 2>&1 | head -1)" >> $O; sleep 4; done
echo "$(grep -c FATAL $R/dev-$P.log) FATAL" >> $O; $D stop >/dev/null 2>&1
