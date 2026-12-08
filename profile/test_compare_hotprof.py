import tempfile
import unittest
from pathlib import Path

from compare_hotprof import compare, health_summary, main, profile_percentages


HEADER = "thread\tkind\tname\tsamples\tpct_busy\n"


def profile(thread_samples):
    lines = [HEADER]
    for thread, owner_samples in thread_samples.items():
        for name, samples in owner_samples.items():
            lines.append(f"{thread}\towner\t{name}\t{samples}\t{samples:.3f}\n")
        lines.append(f"{thread}\tleaf\tntdll!work\t{sum(owner_samples.values())}\t100.000\n")
    return "".join(lines)


class HotprofCompareTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.root = Path(self.temporary.name)

    def tearDown(self):
        self.temporary.cleanup()

    def write(self, name, text):
        path = self.root / name
        path.write_text(text, encoding="utf-8")
        return path

    def test_weighted_runs_and_median_comparison(self):
        old1 = self.write("old1.tsv", profile({1: {"f_old": 80, "f_shared": 20}}))
        old2 = self.write("old2.tsv", profile({1: {"f_old": 160, "f_shared": 40}}))
        new = self.write("new.tsv", profile({
            1: {"f_old": 40, "f_shared": 60},
            2: {"f_shared": 100},
        }))
        result = compare([old1, old2], [new], "owner", 10, [], [])
        rows = {row["name"]: row for row in result["functions"]}
        self.assertAlmostEqual(rows["f_old"]["baseline_pct"], 80)
        self.assertAlmostEqual(rows["f_old"]["candidate_pct"], 20)
        self.assertAlmostEqual(rows["f_old"]["delta_pct_points"], -60)
        self.assertAlmostEqual(rows["f_shared"]["baseline_pct"], 20)
        self.assertAlmostEqual(rows["f_shared"]["candidate_pct"], 80)
        self.assertEqual(rows["f_old"]["baseline_observed_runs"], 2)

    def test_missing_name_is_zero_in_only_that_run(self):
        old1 = self.write("old1.tsv", profile({1: {"f_old": 100}}))
        old2 = self.write("old2.tsv", profile({1: {"f_other": 100}}))
        percentages = profile_percentages([old1, old2], "owner")
        self.assertEqual(percentages["f_old"], [100.0, 0.0])

    def test_health_uses_last_frame_report_and_detects_fatal(self):
        clean = self.write("clean.log", "[frame_rate] 90.0 fps, 55.0 ticks/s\n[frame_rate] 120.0 fps, 60.0 ticks/s\n")
        crashed = self.write("crashed.log", "[frame_rate] 120.0 fps, 60.0 ticks/s\nFATAL example\n[run-win] exit 1\n")
        health = health_summary([clean, crashed])
        self.assertTrue(health["fatal"])
        self.assertEqual(health["last_fps_median"], 120)
        self.assertEqual(health["last_ticks_median"], 60)
        self.assertEqual(health["runs"][0]["frame_reports"], 2)

    def test_controlled_timeout_is_not_a_crash(self):
        stopped = self.write("stopped.log", "[frame_rate] 120.0 fps, 60.0 ticks/s\n[run-win] killed after 300s\n[run-win] exit 1\n")
        self.assertFalse(health_summary([stopped])["fatal"])

    def test_tick_gate_checks_both_sides(self):
        old = self.write("old.tsv", profile({1: {"f_old": 100}}))
        new = self.write("new.tsv", profile({1: {"f_old": 50, "f_other": 50}}))
        good = self.write("good.log", "[frame_rate] 120.0 fps, 60.0 ticks/s\n")
        bad = self.write("bad.log", "[frame_rate] 100.0 fps, 50.0 ticks/s\n")
        args = ["--baseline", str(old), "--candidate", str(new),
                "--baseline-log", str(good), "--expected-ticks", "60"]
        self.assertEqual(main(args + ["--candidate-log", str(good)]), 0)
        self.assertEqual(main(args + ["--candidate-log", str(bad)]), 1)


if __name__ == "__main__":
    unittest.main()
