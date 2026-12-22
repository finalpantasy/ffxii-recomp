#!/usr/bin/env python3
"""Offline source-tree and Windows release-folder checks using only Python."""

from __future__ import annotations

import argparse
import re
import struct
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable

GAME_SUFFIXES = {
    ".dll", ".dmp", ".exe", ".ilk", ".keys", ".pdb", ".sav", ".vbf",
}
GAME_NAMES = {
    "ffxii_tza.exe", "gamesetting.ini", "ffxii_000", "ffxii_001",
}
RELEASE_DATA_SUFFIXES = {
    ".7z", ".ini", ".key", ".log", ".pem", ".png", ".ppm", ".rar", ".wav", ".zip",
}
PRIVATE_PATH_PATTERNS = {
    "Windows drive path": re.compile(r"(?<![A-Za-z0-9_])[A-Za-z]:[\\/](?!/)[A-Za-z0-9._][^\s\"'<>|*?\r\n]*"),
    "Windows user profile": re.compile(r"(?i)(?:^|[\\/])users[\\/][^\\/:*?\"<>|\r\n]+"),
    "Unix home path": re.compile(r"(?:^|[\s\"'])/(?:home|Users)/[^\s\"']+"),
    "WSL host path": re.compile(r"(?i)(?:^|[\s\"'])/mnt/[a-z]/[^\s\"']+"),
}
ALLOWED_PATH_MARKERS = ("<", ">", "$HOME", "${HOME}", "%USERPROFILE%", "runneradmin")
PE_SYSTEM_DLLS = {
    "advapi32.dll", "bcrypt.dll", "bcryptprimitives.dll", "combase.dll",
    "d3d11.dll", "d3dcompiler_47.dll", "dwmapi.dll", "dxgi.dll", "gdi32.dll", "imm32.dll", "iphlpapi.dll",
    "kernel32.dll", "ntdll.dll", "ole32.dll", "oleaut32.dll", "setupapi.dll",
    "shell32.dll", "user32.dll", "userenv.dll", "version.dll", "winmm.dll",
    "ws2_32.dll",
}


@dataclass(frozen=True)
class Finding:
    path: str
    line: int | None
    message: str
    warning: bool = False

    def render(self) -> str:
        at = f":{self.line}" if self.line is not None else ""
        level = "warning: " if self.warning else ""
        return f"{self.path}{at}: {level}{self.message}"


def _display(path: Path, root: Path) -> str:
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return path.as_posix()


def _tracked_files(root: Path) -> tuple[list[Path], list[Finding]]:
    import subprocess

    result = subprocess.run(
        ["git", "-C", str(root), "ls-files", "-z"],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=False,
    )
    if result.returncode:
        return [], [Finding("git", None, result.stderr.decode(errors="replace").strip())]
    files = [root / name.decode("utf-8", "surrogateescape")
             for name in result.stdout.split(b"\0") if name]
    return files, []


def _allowed_path(text: str) -> bool:
    if any(marker in text for marker in ALLOWED_PATH_MARKERS):
        return True
    normalized = re.sub(r"/+", "/", text.replace("\\", "/")).lower().rstrip("`,;:)")
    return normalized.startswith((
        "c:/games/", "c:/windows/", "c:/program files", "x:/m", "c:/x.dll",
    ))


def _private_path_findings(text: str) -> Iterable[tuple[int, str, bool]]:
    for line_number, line in enumerate(text.splitlines(), 1):
        for description, pattern in PRIVATE_PATH_PATTERNS.items():
            for match in pattern.finditer(line):
                if _allowed_path(match.group()):
                    continue
                if description == "Windows drive path" and PRIVATE_PATH_PATTERNS["Windows user profile"].search(match.group()):
                    continue
                yield line_number, f"possible {description}", description == "Windows drive path"


def check_source(root: Path) -> list[Finding]:
    root = root.resolve()
    files, findings = _tracked_files(root)
    for path in files:
        relative = _display(path, root)
        lower = relative.lower()
        suffix = path.suffix.lower()
        if lower.startswith(("generated/", "extracted/", "build/run/saves/")):
            findings.append(Finding(relative, None, "generated or game-local content is tracked"))
        if suffix in GAME_SUFFIXES or path.name.lower() in GAME_NAMES:
            findings.append(Finding(relative, None, "prohibited executable, dump, key, save, or game-data file"))
        if not path.is_file():
            findings.append(Finding(relative, None, "tracked path is not a regular file"))
            continue
        data = path.read_bytes()
        if data.startswith(b"MZ") or b"-----BEGIN" in data[:4096] and b"PRIVATE KEY-----" in data[:4096]:
            findings.append(Finding(relative, None, "binary executable or private-key material detected"))
        if b"\0" in data:
            continue
        text = data.decode("utf-8", errors="replace")
        for line, message, warning in _private_path_findings(text):
            findings.append(Finding(relative, line, message, warning))
    return findings


def _rva_to_offset(rva: int, sections: list[tuple[int, int, int, int]], file_size: int) -> int:
    for virtual_address, virtual_size, raw_offset, raw_size in sections:
        start = virtual_address
        end = start + max(virtual_size, raw_size)
        if start <= rva < end:
            offset = raw_offset + rva - start
            if offset >= file_size:
                raise ValueError("RVA maps beyond the executable")
            return offset
    raise ValueError(f"RVA 0x{rva:X} is outside the executable sections")


def pe_imported_dlls(path: Path) -> set[str]:
    data = path.read_bytes()
    if len(data) < 0x40 or data[:2] != b"MZ":
        raise ValueError("not a DOS/PE executable")
    pe_offset = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe_offset:pe_offset + 4] != b"PE\0\0":
        raise ValueError("missing PE signature")
    section_count = struct.unpack_from("<H", data, pe_offset + 6)[0]
    optional_size = struct.unpack_from("<H", data, pe_offset + 20)[0]
    optional = pe_offset + 24
    if optional + optional_size > len(data):
        raise ValueError("truncated optional header")
    magic = struct.unpack_from("<H", data, optional)[0]
    if magic != 0x20B:
        raise ValueError("only PE32+ release executables are supported")
    directory = optional + 112
    import_rva, import_size = struct.unpack_from("<II", data, directory + 8)
    section_table = optional + optional_size
    sections = []
    for i in range(section_count):
        at = section_table + 40 * i
        if at + 40 > len(data):
            raise ValueError("truncated section table")
        virtual_size, virtual_address, raw_size, raw_offset = struct.unpack_from("<IIII", data, at + 8)
        sections.append((virtual_address, virtual_size, raw_offset, raw_size))
    imported = set()
    if not import_rva:
        return imported
    descriptor = _rva_to_offset(import_rva, sections, len(data))
    end = min(len(data), descriptor + import_size)
    while descriptor + 20 <= end:
        fields = struct.unpack_from("<IIIII", data, descriptor)
        if not any(fields):
            break
        name_offset = _rva_to_offset(fields[3], sections, len(data))
        name_end = data.find(b"\0", name_offset)
        if name_end < 0:
            raise ValueError("unterminated DLL name")
        imported.add(data[name_offset:name_end].decode("ascii").lower())
        descriptor += 20
    return imported


def _private_tokens(extra: Iterable[str]) -> set[str]:
    root = Path(__file__).resolve().parent.parent
    values = {str(root), str(root.parent), str(Path.home())}
    values.update(extra)
    tokens = set()
    for value in values:
        if not value:
            continue
        for candidate in (value, value.replace("\\", "/"), value.replace("/", "\\")):
            tokens.add(candidate.casefold())
    return tokens


def _binary_private_paths(data: bytes, tokens: set[str]) -> Iterable[str]:
    needles = set(tokens)
    needles.update(("ffxii-win", "/recomps", "\\recomps", "steamlibrary"))
    seen = set()
    for match in re.finditer(rb"[\x20-\x7e]{4,256}\0", data):
        candidate = match.group()[:-1].decode("ascii")
        folded = candidate.casefold()
        if any(needle in folded for needle in needles) and candidate not in seen:
            seen.add(candidate)
            yield candidate



# A release must hold no part of the game: neither its executable's bytes nor the
# code translated from it. Both are compared against the player's-side files.
GAME_CODE_LIMIT = 0.001
MAX_RELEASE_EXE = 230 << 20


def _code_sections(path: Path) -> list[bytes]:
    data = path.read_bytes()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    count = struct.unpack_from("<H", data, pe + 6)[0]
    table = pe + 24 + struct.unpack_from("<H", data, pe + 20)[0]
    out = []
    for i in range(count):
        size, offset, flags = (struct.unpack_from("<I", data, table + 40 * i + at)[0] for at in (16, 20, 36))
        if flags & 0x20000000 and size:
            out.append(data[offset:offset + size])
    return out


# libvpx is linked into both the game and this program; its assembly is the same.
GAME_LIBVPX = range(0x0, 0x40000)


def shared_code(executable: Path, reference: Path, skip: range = range(0),
                regions: int = 8000, chunk: int = 24, shortest: int = 160) -> float:
    """Share of evenly spaced 512-byte regions of the reference's code that hold
    a run of at least `shortest` bytes also found in the executable. Shorter
    runs are what one compiler puts at the start and end of any function."""
    data = executable.read_bytes()
    known: dict[bytes, list[int]] = {}
    for i in range(0, len(data) - chunk, chunk):
        places = known.setdefault(data[i:i + chunk], [])
        if len(places) < 8:
            places.append(i)
    code = b"".join(_code_sections(reference))

    def run(at: int, place: int) -> bool:
        before = after = 0
        while before < shortest and at > before and place > before and code[at - before - 1] == data[place - before - 1]:
            before += 1
        while (before + after < shortest and at + after < len(code) and place + after < len(data)
               and code[at + after] == data[place + after]):
            after += 1
        return before + after >= shortest

    hit = total = 0
    for at in range(0, len(code) - 512, max(512, len(code) // regions)):
        region = code[at:at + 512]
        if at in skip or len(set(region)) < 40:
            continue
        total += 1
        hit += any(run(at + i, place) for i in range(512 - chunk) if len(set(region[i:i + chunk])) >= 14
                   for place in known.get(region[i:i + chunk], ()))
    return hit / total if total else 1.0


def check_game_code(executable: Path, game_exe: Path, game_code: Path) -> list[Finding]:
    findings = []
    if executable.stat().st_size > MAX_RELEASE_EXE:
        findings.append(Finding(executable.name, None, "too large to hold only the engine and the compiler"))
    for reference, what, skip in ((game_exe, "the game's executable", GAME_LIBVPX),
                                  (game_code, "the translated game code", range(0))):
        share = shared_code(executable, reference, skip)
        print(f"{executable.name}: {share:.3%} of sampled regions shared with {what}")
        if share > GAME_CODE_LIMIT:
            findings.append(Finding(executable.name, None, f"contains {what} ({share:.1%} of sampled regions)"))
    return findings


def check_release(folder: Path, private_tokens: Iterable[str] = (),
                  game_exe: Path | None = None, game_code: Path | None = None) -> list[Finding]:
    folder = folder.resolve()
    findings = []
    files = [path for path in folder.rglob("*") if path.is_file()]
    if not files:
        return [Finding(_display(folder, folder), None, "release folder is empty")]
    for path in files:
        relative = _display(path, folder)
        lower = relative.lower()
        if path.suffix.lower() in GAME_SUFFIXES and lower != "ffxii_recomp.exe":
            findings.append(Finding(relative, None, "unexpected executable, dump, key, save, or game-data file"))
        if (path.name.lower() in GAME_NAMES or re.fullmatch(r"ffxii_\d+", path.name.lower())) and path.name.lower() != "ffxii_recomp.exe":
            findings.append(Finding(relative, None, "game-local settings or save file in release folder"))
        if path.suffix.lower() in RELEASE_DATA_SUFFIXES:
            findings.append(Finding(relative, None, "generated settings, log, capture, key, or archive in release folder"))
        if path.is_symlink():
            findings.append(Finding(relative, None, "release contains a symbolic link"))
    game = folder / "ffxii_recomp.exe"
    if not game.is_file():
        findings.append(Finding("ffxii_recomp.exe", None, "missing game executable"))
        return findings
    try:
        imported = pe_imported_dlls(game)
        for dll in sorted(imported - PE_SYSTEM_DLLS):
            if not dll.startswith("api-ms-win-"):
                findings.append(Finding("ffxii_recomp.exe", None, f"non-system DLL import: {dll}"))
        for finding in _binary_private_paths(game.read_bytes(), _private_tokens(private_tokens)):
            findings.append(Finding("ffxii_recomp.exe", None, f"embedded local path: {finding}"))
        if game_exe and game_code:
            findings += check_game_code(game, game_exe, game_code)
    except (OSError, ValueError, struct.error) as error:
        findings.append(Finding("ffxii_recomp.exe", None, f"PE inspection failed: {error}"))
    return findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, help="audit a source checkout")
    parser.add_argument("--release", type=Path, help="audit a release folder")
    parser.add_argument("--private-token", action="append", default=[],
                        help="additional local path token to reject in a release executable")
    parser.add_argument("--game-exe", type=Path, help="with --release: the game's FFXII_TZA.exe, which must not be inside")
    parser.add_argument("--game-code", type=Path, help="with --release: a built ffxii_code.dll, which must not be inside")
    args = parser.parse_args(argv)
    if args.release and not (args.game_exe and args.game_code):
        parser.error("--release needs --game-exe and --game-code")
    if not args.source and not args.release:
        args.source = Path(__file__).resolve().parent.parent
    findings = []
    if args.source:
        findings += check_source(args.source)
    if args.release:
        findings += check_release(args.release, args.private_token, args.game_exe, args.game_code)
    for finding in findings:
        print(finding.render())
    warnings = sum(finding.warning for finding in findings)
    errors = len(findings) - warnings
    print(f"release check: {errors} error(s), {warnings} warning(s)")
    return bool(errors)


if __name__ == "__main__":
    sys.exit(main())
