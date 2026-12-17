# gtx perfdiff

Compares two profiles metric by metric and lists regressions and wins. Exit 0 = no regression,
1 = at least one regression beyond the noise threshold, 2 = bad usage or unreadable input.
JSON on stdout (`summary` with counts and the top wins, `findings` = regressions, largest absolute move first).

```
gtx perfdiff BASE NEW [--threshold PCT=5] [--min-share V=0] [--top N=20]
                      [--threads N=2] [--kinds owner,leaf,incl] [--metric pct|samples]
                      [--higher-better fps,throughput,...]
```

Inputs are auto-detected:

- **hotprof** (`tools/hotprof`, `prof-*.txt`): metric `t<rank>.<kind>:<function>` where rank is the
  thread's place in the header list (busiest first), because thread ids change per run; plus
  `t<rank>.cpu_pct`. Value is the share of the thread's busy samples (`--metric samples` for counts).
- **JSON** (Spira `ST bench --json` or any JSON): every numeric leaf is a metric named by its dotted
  path; arrays of objects are keyed by their `name`/`id`/`case`/`suite`/`scene`/`label` field.
  No real `ST bench` output was available to test (only the INDEX.md row), so the shape is handled generically.
- **Table**: `name value` lines (also `name = value`, `#` comments, trailing unit ignored).

Lower is worse-when-higher by default; names containing `fps`, `throughput`, `per_sec`, `ips` or `hz`
(or your `--higher-better` list) treat a drop as the regression. `--min-share` hides metrics whose
larger value is below V (use it to ignore tiny hotprof rows). Metrics present on one side only count as
new (regression) or gone (win).

Caveat for hotprof: the files list only the top 30 rows per section, so a function can appear "new"
only because it rose into the list, and a renamed symbol shows as gone plus new.

## Evidence

Real run, `A:/AI/ffxii-win/run/prof-aboff.txt` (lifted 0x628B40) against `prof-abon.txt`
(override, see `analysis/routine-overrides.md`, "A/B profile"):

```
gtx perfdiff prof-aboff.txt prof-abon.txt --threshold 20 --min-share 1 --top 6
```

Result: exit 1; 122 metrics per side; 33 regressions, 22 wins, 97 inside the noise or below the minimum share.
The 0x628B40 rows (render thread owner 8.37%, leaf 5.77%) show as gone; the override's wrapper symbol shows
as new leaf 2.83%; `LookupRaw` rises 7.79% to 11.32% (+45%); `f_0078EAF0` falls 3.75% to 1.30% (-65%).
This agrees with the doc's table (own code 5.8% to 2.8%, with part moving elsewhere). That machine was at
100% load, so the run shows the tool, not a speed claim.

Unit tests (`cargo test -p gtx-perfdiff`, 7): thread ranking across differing ids, noise threshold,
min share, JSON bench with a higher-is-better metric, tables, new and gone metrics.

## Proposed INDEX.md row

| **perfdiff** compare two profiles or bench results | `gtx perfdiff BASE NEW [--threshold 5] [--min-share V] [--top N]` | exit 0 = no metric worse than the threshold; JSON lists regressions and wins (hotprof, `ST bench` JSON, `name value` tables) |
