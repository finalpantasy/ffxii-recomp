#!/usr/bin/env python3
"""Write a path-free JSON provenance record for a native release build."""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

from check_release import pe_imported_dlls


def parse_status_paths(status: str) -> list[str]:
    return sorted(line[3:] for line in status.split("\0") if line)


def git_record(path: Path) -> dict:
    def git(*args: str) -> str:
        result = subprocess.run(
            ["git", "-C", str(path), *args], stdout=subprocess.PIPE,
            stderr=subprocess.PIPE, check=False,
        )
        if result.returncode:
            raise RuntimeError(result.stderr.decode(errors="replace").strip())
        return result.stdout.decode().strip("\r\n")

    return {
        "head": git("rev-parse", "HEAD"),
        "branch": git("branch", "--show-current"),
        "commit_time": git("show", "-s", "--format=%cI", "HEAD"),
        "dirty_paths": parse_status_paths(git("status", "--porcelain=v1", "-z")),
    }


def create_record(project: Path, swarc: Path, exe: Path) -> dict:
    digest = hashlib.sha256()
    with exe.open("rb") as executable:
        for block in iter(lambda: executable.read(4 * 1024 * 1024), b""):
            digest.update(block)
    return {
        "format": 1,
        "recorded_at": datetime.now(timezone.utc).isoformat(),
        "dependencies": json.loads(Path(__file__).with_name("dependencies.json").read_text(encoding="utf-8"))["dependencies"],
        "project": git_record(project),
        "swarc": git_record(swarc),
        "executable": {
            "sha256": digest.hexdigest(),
            "bytes": exe.stat().st_size,
            "imported_dlls": sorted(pe_imported_dlls(exe)),
        },
    }


def write_record(record: dict, output: Path) -> None:
    encoded = json.dumps(record, indent=2, sort_keys=True) + "\n"
    output.parent.mkdir(parents=True, exist_ok=True)
    temporary = output.with_suffix(output.suffix + ".tmp")
    temporary.write_text(encoded, encoding="utf-8")
    temporary.replace(output)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--project", type=Path,
                        default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--swarc", type=Path, required=True)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args(argv)

    record = create_record(args.project, args.swarc, args.exe)
    if args.output:
        write_record(record, args.output)
    else:
        sys.stdout.write(json.dumps(record, indent=2, sort_keys=True) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
