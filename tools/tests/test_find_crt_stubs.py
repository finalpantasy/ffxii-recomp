import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent))
from find_crt_stubs import wanted


class FindCrtStubsTests(unittest.TestCase):
    def test_string_crt_import_is_included(self):
        self.assertTrue(wanted(("api-ms-win-crt-string-l1-1-0.dll", "strncmp"), {"strncmp"}))
        self.assertTrue(wanted(("vcruntime140.dll", "memcmp"), {"memcmp"}))

    def test_math_and_ucrt_imports_are_included(self):
        self.assertTrue(wanted(("api-ms-win-crt-math-l1-1-0.dll", "sqrtf"), {"sqrtf"}))
        self.assertTrue(wanted(("ucrtbase.dll", "_finite"), {"_finite"}))

    def test_unrelated_provider_and_unwanted_name_are_excluded(self):
        self.assertFalse(wanted(("other.dll", "strncmp"), {"strncmp"}))
        self.assertFalse(wanted(("ucrtbase.dll", "abort"), {"strncmp"}))


if __name__ == "__main__":
    unittest.main()
