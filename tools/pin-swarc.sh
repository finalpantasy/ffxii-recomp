#!/usr/bin/env bash
# Updates the SwARc pins in release/dependencies.json after a new patch in
# patches/swarc. Usage: tools/pin-swarc.sh <patched SwARc checkout>
set -euo pipefail
cd "$(dirname "$0")/.."
tree=$1; json=release/dependencies.json
base=$(sed -n 's/.*"upstream_base": "\(.*\)".*/\1/p' $json)
count=$(ls patches/swarc/*.patch | wc -l | tr -d ' ')
last=$(basename "$(ls patches/swarc/*.patch | tail -1)")
[ -z "$(git -C "$tree" status --porcelain --untracked-files=no)" ] || { echo "SwARc checkout has uncommitted changes"; exit 1; }
commits=$(git -C "$tree" rev-list --count "$base..HEAD")
sed -i -E "s/(\"required_head\": \")[0-9a-f]+/\1$(git -C "$tree" rev-parse HEAD)/
s/(\"patched_tree\": \")[0-9a-f]+/\1$(git -C "$tree" rev-parse 'HEAD^{tree}')/
s/(\"commits_after_base\": )[0-9]+/\1$commits/
s/(\"patch_count\": )[0-9]+/\1$count/
s/(\"last_patch\": \")[^\"]+/\1$last/" $json
echo "pinned $count patches, last $last"
