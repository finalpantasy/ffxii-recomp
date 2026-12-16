#!/bin/bash
# drive.sh <lane 0|1> <run base> <port> [per session] : runs every other chunk of mapstages.tsv
cd /a/AI/ffxii-win/lanes/coverage-run
LANE=$1; BASE=$2; P=$3; K=${4:-9}; N=$(wc -l < agent-story/mapstages.tsv)
export FFXII_DEV_EXE='A:\AI\ffxii-win\lanes\coverage-run\ffxii_recomp-kimi3.exe' FFXII_GAME_DIR='E:\SteamLibrary\steamapps\common\FINAL FANTASY XII THE ZODIAC AGE' FFXII_DEV_PATH='A:\msys64\ucrt64\bin'
c=0
for ((first=1; first<=N; first+=K)); do
  if [ $((c % 2)) = $LANE ]; then
    timeout 620 bash agent-story/storyrun.sh $((BASE+c)) $P agent-story/mapstages.tsv $first $K ${SECS:-60}
    for x in Unimplemented "no handler" "missing handler"; do n=$(grep -c "$x" c$((BASE+c))/dev-$P.log 2>/dev/null); [ "$n" != 0 ] && echo "run $((BASE+c)): $n x $x" >> agent-story/issues.txt; done
  fi
  c=$((c+1))
done
echo "lane $LANE done" >> agent-story/issues.txt
