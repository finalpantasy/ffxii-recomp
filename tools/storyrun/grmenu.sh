#!/bin/bash
# usage: grmenu.sh run port lang steamlang : field, then Config > Graphics Settings, three shots down the page
R=$1; P=$2; export LANGX=$3 FFXII_LANGUAGE=$4
cd /a/AI/ffxii-win/lanes/coverage-run
bash langlaunch.sh $R $P 0 > $R.out 2>&1
D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"
$D tap y; sleep 3; $D tap dpup; sleep 1; $D tap b; sleep 3; $D tap b; sleep 3
$D shot A:/AI/ffxii-win/lanes/coverage-run/$R/g1.png
for i in $(seq 13); do $D tap dpdown >/dev/null; sleep 0.6; done; sleep 2; $D shot A:/AI/ffxii-win/lanes/coverage-run/$R/g2.png
for i in $(seq 5); do $D tap dpdown >/dev/null; sleep 0.6; done; sleep 2; $D shot A:/AI/ffxii-win/lanes/coverage-run/$R/g3.png
$D stop | tail -1
