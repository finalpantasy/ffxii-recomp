#!/bin/bash
# usage: bazbuy.sh run port : save 029 field, Yugri's Magicks 0x12A, Drab Wool sale state poked (2 sold, unlock byte 07), buy Antidote Set from the Bazaar
# lane paths: A:/AI/ffxii-win/lanes/coverage-run (copy there to run)
R=$1; P=$2
cd /a/AI/ffxii-win/lanes/coverage-run
export LANGX=us
bash langlaunch.sh $R $P 0 > $R.out 2>&1
D="/a/AI/ffxii-win/cargo-target-b/release/ffxii-dev.exe --port $P"
S="A:/AI/ffxii-win/lanes/coverage-run/$R"
$D warp 12A 0 >/dev/null; sleep 20; for i in 1 2 3; do $D tap a; sleep 1; done
$D write 0x21B8130 02; $D write 0x21B82D4 07
$D read 0x2164280 0 >/dev/null 2>&1
$D inventory > $S/inv0.txt 2>&1; $D state > $S/st0.txt 2>&1
$D talk 100006 > $S/talk.txt 2>&1; sleep 4; $D shot $S/b0.png >/dev/null
for i in 1 2 3 4; do $D tap b; sleep 2; done; $D shot $S/b1.png >/dev/null
$D tap a; sleep 2; $D tap dpdown; sleep 1; $D tap dpdown; sleep 1; $D shot $S/b2.png >/dev/null
$D tap b; sleep 3; $D shot $S/b3.png >/dev/null
$D tap b; sleep 2; $D shot $S/b4.png >/dev/null
$D tap b; sleep 2; $D shot $S/b5.png >/dev/null
$D tap b; sleep 2; $D shot $S/b6.png >/dev/null
$D inventory > $S/inv1.txt 2>&1; $D state > $S/st1.txt 2>&1
$D stop | tail -1
