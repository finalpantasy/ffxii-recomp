#!/bin/bash
# stalldrive.sh <run base> <port> <k stages per session> <secs per stage> : runs not-yet-done stalled rows
cd /a/AI/ffxii-win/lanes/coverage-run
B=$1; P=$2; K=$3; S=$4; n=0
while :; do
  cat agent-story/run-*.tsv | awk -F'\t' '$13=="field-stall"{print $2"\t"$3"\t"$4"\t"$5} $13=="timeout"{print "T\t"$2"\t"$3"\t"$4"\t"$5}' | \
    awk -F'\t' '$1=="T"{ if($4 ~ /^0x/) print $2"\t"$3"\t"$4"\t"$5; else print $2"\t0\t"$3"\t"$4; next} {print}' | sort -u > agent-story/stalls-all.tsv
  # field-stall first (those keep order), skip done values
  cut -f1,2 agent-story/stall-results.tsv 2>/dev/null >/dev/null
  awk -F'\t' 'NR==FNR{d[$1" "$2]=1;next} !(($1" "$4) in d)' <(cut -f1,2 agent-story/stall-results.tsv) agent-story/stalls-all.tsv > agent-story/stalls-todo.tsv
  [ -s agent-story/stalls-todo.tsv ] || break
  head -$K agent-story/stalls-todo.tsv > agent-story/stalls-batch.tsv
  timeout 640 bash agent-story/stallrun.sh $((B+n)) $P agent-story/stalls-batch.tsv $S
  n=$((n+1)); [ $n -ge 14 ] && break
done
echo done >> agent-story/stalldrive.out
