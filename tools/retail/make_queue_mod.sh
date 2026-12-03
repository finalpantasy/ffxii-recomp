#!/usr/bin/env bash
# Builds a recomp mod that plays a closed-loop pad queue (the '>' lines of a
# retail ffxii_pad.txt) through tools/retail/queue.luau.
# Usage: make_queue_mod.sh <queue file> <mods dir>   -> <mods dir>/padqueue/
# QUEUE_EXTRA=<file.luau> appends a probe after the queue (it sees `polls`).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
q=$1; out=$2/padqueue
mkdir -p "$out"
printf 'id = padqueue\nname = Retail-compare pad queue\nversion = 1\nlanguage = Luau\nscripts = queue.luau\n' > "$out/mod.ini"
{ printf 'local QUEUE = [==[\n'; tr -d '\r' < "$q"; printf ']==]\n'; cat "$here/queue.luau"
  if [ -n "${QUEUE_EXTRA:-}" ]; then tr -d '\r' < "$QUEUE_EXTRA"; fi; } > "$out/queue.luau"
echo "$out"
