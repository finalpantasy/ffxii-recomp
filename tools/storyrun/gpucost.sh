#!/bin/bash
# usage: gpucost.sh run port shadowscale sharpen : field at 1920x1080, Shadow=High, render scale 1.5, 60 fps cap;
# samples nvidia-smi GPU utilization and power once a second for 40 s in the field
R=$1; P=$2; K=$3; S=$4
cd /a/AI/ffxii-win/lanes/coverage-run
rm -rf data-$R $R; cp -r data-029 data-$R; mkdir $R
G=$(ls -d data-$R/ffxii/drive_c/*/Player/My*/My\ Games/*/0/GameSetting.ini)
sed -i "s/^FrameLimit=.*/FrameLimit=60/; s/^WindowSize=.*/WindowSize=1920*1080/; s/^Shadow=.*/Shadow=High/" "$G"
export FFXII_DEV_EXE=$(cygpath -w /a/AI/ffxii-win/lanes/sstest/ffxii_recomp.exe) FFXII_GAME_DIR='E:\SteamLibrary\steamapps\common\FINAL FANTASY XII THE ZODIAC AGE' FFXII_DEV_PATH='A:\msys64\ucrt64\bin'
export FFXII_SHARPEN=$S FFXII_D3D_SHADOW_SCALE=$K FFXII_RENDER_SCALE=1.5
D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"
$D launch --data "A:/AI/ffxii-win/lanes/coverage-run/data-$R" --run-dir "A:/AI/ffxii-win/lanes/coverage-run/$R" --secs 300 --settings keep | tail -1
sleep 62
for i in 1 2 3 4 5 6; do $D tap b; sleep 3; done
sleep 20
for i in 1 2 3; do $D tap a; sleep 1; done
sleep 10
$D shot "A:/AI/ffxii-win/lanes/coverage-run/$R/field.png" >/dev/null
nvidia-smi pmon -s u -d 1 > $R/pmon.txt & NP=$!
sleep 40; kill $NP
$D stop | tail -1
awk '/ffxii_rec/ && $4 ~ /^[0-9]+$/ {u+=$4;n++} END {printf "'$R' scale='$K' sharpen='$S' n=%d game_sm%%=%.1f\n", n, u/n}' $R/pmon.txt
