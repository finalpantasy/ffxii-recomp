import unittest
import json
import re
import struct
import tempfile
from pathlib import Path

import sys

# The release scripts import each other flat (`from check_release import ...`), so run with
# their folder on the path: `python release/test_check_release.py`.
sys.path.insert(0, str(Path(__file__).resolve().parent))

from check_release import _private_path_findings, _rva_to_offset, check_release  # noqa: E402
from write_manifest import parse_status_paths  # noqa: E402
from package_release import package  # noqa: E402


class ReleaseCheckTests(unittest.TestCase):
    def test_public_paths_and_urls_are_allowed(self):
        text = "https://example.invalid/a\nC:\\Games\\FFXII\nX:/m\n"
        self.assertEqual(list(_private_path_findings(text)), [])

    def test_workspace_home_and_wsl_paths_have_the_right_severity(self):
        cases = [
            ("A:" + "/AI/private-work/file", True),
            ("C:" + "/Use" + "rs/example/private", False),
            ("/mnt/" + "f/work/project", False),
            ("/home/" + "example/project", False),
        ]
        for text, warning in cases:
            with self.subTest(text=text):
                findings = list(_private_path_findings(text))
                self.assertTrue(findings)
                self.assertEqual({item[2] for item in findings}, {warning})

    def test_escaped_newline_is_not_a_windows_path(self):
        text = 'printf("have:\\n")'
        self.assertEqual(list(_private_path_findings(text)), [])

    def test_release_rejects_generated_files_and_any_save_slot(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "FFXII_123").write_bytes(b"save")
            (root / "run.log").write_text("log", encoding="utf-8")
            findings = check_release(root)
            messages = [finding.message for finding in findings]
            self.assertTrue(any("save" in message for message in messages))
            self.assertTrue(any("log" in message for message in messages))

    def test_package_refuses_an_existing_output_folder(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            output = root / "out"
            output.mkdir()
            findings = package(root, root, root / "missing.exe", output, [],
                               root / "game.exe", root / "code.dll")
            self.assertTrue(findings and "already exists" in findings[0])

    def test_dependency_pins_are_complete(self):
        path = Path(__file__).with_name("dependencies.json")
        dependencies = json.loads(path.read_text(encoding="utf-8"))["dependencies"]
        for name, dependency in dependencies.items():
            with self.subTest(dependency=name):
                if "revision" in dependency:
                    self.assertRegex(dependency["revision"], re.compile(r"^[0-9a-f]{40}$"))
                if "sha256" in dependency:
                    self.assertRegex(dependency["sha256"], re.compile(r"^[0-9a-f]{64}$"))
        swarc = dependencies["swarc"]
        self.assertFalse(swarc["publication_required"])
        self.assertRegex(swarc["required_head"], re.compile(r"^[0-9a-f]{40}$"))
        self.assertRegex(swarc["patched_tree"], re.compile(r"^[0-9a-f]{40}$"))
        patches = sorted((Path(__file__).parent.parent / swarc["patch_directory"]).glob("*.patch"))
        self.assertEqual(len(patches), swarc["patch_count"])
        self.assertEqual(patches[-1].name, swarc["last_patch"])

    def test_non_system_pe_import_is_rejected(self):
        data = bytearray(0x600)
        data[:2] = b"MZ"
        struct.pack_into("<I", data, 0x3C, 0x80)
        data[0x80:0x84] = b"PE\0\0"
        struct.pack_into("<H", data, 0x86, 1)
        struct.pack_into("<H", data, 0x94, 0xF0)
        struct.pack_into("<H", data, 0x98, 0x20B)
        struct.pack_into("<I", data, 0x104, 16)
        struct.pack_into("<II", data, 0x110, 0x2000, 40)
        data[0x188:0x190] = b".rdata\0\0"
        struct.pack_into("<IIII", data, 0x190, 0x1000, 0x2000, 0x1000, 0x200)
        struct.pack_into("<I", data, 0x20C, 0x2050)
        data[0x250:0x25B] = b"custom.dll\0"
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "ffxii_recomp.exe").write_bytes(data)
            messages = [finding.message for finding in check_release(root)]
            self.assertIn("non-system DLL import: custom.dll", messages)

    def test_status_parser_preserves_first_dirty_path(self):
        status = " M first.txt\0?? second.txt\0"
        self.assertEqual(parse_status_paths(status), ["first.txt", "second.txt"])

    def test_rva_mapping_is_bounded(self):
        sections = [(0x2000, 0x300, 0x800, 0x400)]
        self.assertEqual(_rva_to_offset(0x2200, sections, 0x1000), 0xA00)
        with self.assertRaises(ValueError):
            _rva_to_offset(0x1000, sections, 0x1000)


if __name__ == "__main__":
    unittest.main()
