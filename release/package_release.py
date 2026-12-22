#!/usr/bin/env python3
"""Create and audit a clean, portable one-game-executable release folder."""

from __future__ import annotations

import argparse
import shutil
import sys
from pathlib import Path

from check_release import check_release
from write_manifest import create_record, write_record


def package(project: Path, swarc: Path, executable: Path, output: Path,
            private_tokens: list[str], game_exe: Path, game_code: Path) -> list[str]:
    if output.exists():
        return ["output folder already exists; choose a new path"]
    output.mkdir(parents=True)
    try:
        shutil.copy2(executable, output / "ffxii_recomp.exe")
        shutil.copy2(project / "LICENSE", output / "LICENSE")
        shutil.copy2(project / "THIRD_PARTY_NOTICES.md", output / "THIRD_PARTY_NOTICES.md")
        shutil.copytree(project / "licenses", output / "licenses")
        record = create_record(project, swarc, executable)
        write_record(record, output / "release-manifest.json")
        findings = check_release(output, private_tokens, game_exe, game_code)
        if findings:
            for finding in findings:
                print(finding.render())
            raise RuntimeError("release audit failed")
        print(f"release package: {output}")
        return []
    except Exception:
        shutil.rmtree(output)
        raise


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--project", type=Path,
                        default=Path(__file__).resolve().parent.parent)
    parser.add_argument("--swarc", type=Path, required=True)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--private-token", action="append", default=[])
    parser.add_argument("--game-exe", type=Path, required=True, help="FFXII_TZA.exe: no part of it may be in the release")
    parser.add_argument("--game-code", type=Path, required=True, help="a built ffxii_code.dll: no part of it may be in the release")
    args = parser.parse_args(argv)
    try:
        findings = package(args.project, args.swarc, args.exe, args.output,
                           args.private_token, args.game_exe, args.game_code)
    except (OSError, RuntimeError) as error:
        print(error)
        return 1
    return bool(findings)


if __name__ == "__main__":
    sys.exit(main())
