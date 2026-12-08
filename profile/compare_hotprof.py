#!/usr/bin/env python3
"""Compare hotprof TSV reports and their game logs using only Python.

Example:
  python profile/compare_hotprof.py --baseline old.tsv --candidate new.tsv \
    --baseline-log win-old.log --candidate-log win-new.log \
    --kind owner --expected-ticks 60 --output comparison.json

Percentages are weighted by busy samples within each run, then summarized by
median across runs. Missing names contribute zero for that run. The exit status
is nonzero for a FATAL/nonzero run or a final tick rate outside the requested
expectation; it never asserts that an optimization helped.
"""

from __future__ import annotations

import argparse
import json
import re
import statistics
import sys
from collections import defaultdict
from pathlib import Path

FRAME_RE = re.compile(r"\[frame_rate]\s+([0-9.]+) fps,\s+([0-9.]+) ticks/s")
FATAL_RE = re.compile(r"FATAL|\bexit 139\b")
RUN_EXIT_RE = re.compile(r"\[run-win] exit [1-9][0-9]*")


def load_hotprof(path: Path) -> dict[str, object]:
    samples: dict[str, dict[str, int]] = defaultdict(lambda: defaultdict(int))
    owner_threads: dict[str, int] = defaultdict(int)
    with path.open(encoding="utf-8") as source:
        for line_number, line in enumerate(source, 2):
            if not line.strip() or line.startswith("thread\t"):
                continue
            fields = line.rstrip("\n").split("\t")
            if len(fields) != 5:
                raise ValueError(f"{path}:{line_number}: expected five TSV fields")
            thread, kind, name, raw_samples, raw_pct = fields
            count = int(raw_samples)
            if count < 0 or float(raw_pct) < 0:
                raise ValueError(f"{path}:{line_number}: negative sample data")
            samples[kind][name] += count
            if kind == "owner":
                owner_threads[thread] += count
    busy = sum(owner_threads.values())
    if not busy:
        raise ValueError(f"{path}: no owner busy samples")
    return {"samples": samples, "busy": busy}


def profile_percentages(paths: list[Path], kind: str) -> dict[str, list[float]]:
    runs: dict[str, list[float]] = defaultdict(list)
    for path in paths:
        profile = load_hotprof(path)
        samples = profile["samples"]
        busy = profile["busy"]
        assert isinstance(samples, dict) and isinstance(busy, int)
        names = set(samples.get(kind, {}))
        for name in set(runs) | names:
            runs[name].append(100.0 * samples.get(kind, {}).get(name, 0) / busy)
    return runs


def read_run_health(path: Path) -> dict[str, object]:
    text = path.read_text(encoding="utf-8", errors="replace")
    reports = [(float(fps), float(ticks)) for fps, ticks in FRAME_RE.findall(text)]
    controlled_stop = "[run-win] killed after " in text
    failed_exit = bool(RUN_EXIT_RE.search(text)) and not controlled_stop
    return {
        "path": path.name,
        "fatal": bool(FATAL_RE.search(text)) or failed_exit,
        "fps": reports[-1][0] if reports else None,
        "ticks": reports[-1][1] if reports else None,
        "frame_reports": len(reports),
    }


def health_summary(paths: list[Path]) -> dict[str, object]:
    runs = [read_run_health(path) for path in paths]
    fps = [run["fps"] for run in runs if run["fps"] is not None]
    ticks = [run["ticks"] for run in runs if run["ticks"] is not None]
    return {
        "runs": runs,
        "fatal": any(run["fatal"] for run in runs),
        "last_fps_median": statistics.median(fps) if fps else None,
        "last_ticks_median": statistics.median(ticks) if ticks else None,
    }


def compare(
    baseline_paths: list[Path], candidate_paths: list[Path], kind: str, top: int,
    baseline_log_paths: list[Path], candidate_log_paths: list[Path],
) -> dict[str, object]:
    baseline = profile_percentages(baseline_paths, kind)
    candidate = profile_percentages(candidate_paths, kind)
    rows = []
    for name in set(baseline) | set(candidate):
        old_values = baseline.get(name, [0.0] * len(baseline_paths))
        new_values = candidate.get(name, [0.0] * len(candidate_paths))
        old = statistics.median(old_values)
        new = statistics.median(new_values)
        rows.append({
            "name": name,
            "baseline_pct": old,
            "candidate_pct": new,
            "delta_pct_points": new - old,
            "relative_pct": 100.0 * (new - old) / old if old else None,
            "baseline_observed_runs": sum(value > 0 for value in old_values),
            "candidate_observed_runs": sum(value > 0 for value in new_values),
        })
    rows.sort(key=lambda row: (-max(row["baseline_pct"], row["candidate_pct"]), row["name"]))
    result: dict[str, object] = {
        "kind": kind,
        "baseline_profiles": [path.name for path in baseline_paths],
        "candidate_profiles": [path.name for path in candidate_paths],
        "functions": rows[:top],
    }
    if baseline_log_paths or candidate_log_paths:
        result["baseline_health"] = health_summary(baseline_log_paths)
        result["candidate_health"] = health_summary(candidate_log_paths)
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, action="append", required=True)
    parser.add_argument("--candidate", type=Path, action="append", required=True)
    parser.add_argument("--baseline-log", type=Path, action="append", default=[])
    parser.add_argument("--candidate-log", type=Path, action="append", default=[])
    parser.add_argument("--kind", choices=("owner", "leaf", "incl"), default="owner")
    parser.add_argument("--top", type=int, default=30)
    parser.add_argument("--expected-ticks", type=float)
    parser.add_argument("--tick-tolerance", type=float, default=1.0)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)
    if args.top < 1 or args.tick_tolerance < 0:
        parser.error("--top must be positive and --tick-tolerance nonnegative")
    result = compare(args.baseline, args.candidate, args.kind, args.top,
                     args.baseline_log, args.candidate_log)
    encoded = json.dumps(result, indent=2) + "\n"
    if args.output:
        args.output.write_text(encoded, encoding="utf-8")
    else:
        sys.stdout.write(encoded)
    if args.expected_ticks is not None:
        if not args.baseline_log or not args.candidate_log:
            parser.error("--expected-ticks requires logs for both builds")
        failed = result["baseline_health"]["fatal"] or result["candidate_health"]["fatal"]
        for side in ("baseline_health", "candidate_health"):
            ticks = result[side]["last_ticks_median"]
            failed |= ticks is None or abs(ticks - args.expected_ticks) > args.tick_tolerance
        return int(failed)
    return 0


if __name__ == "__main__":
    sys.exit(main())
