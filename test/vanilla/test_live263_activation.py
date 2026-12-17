"""Activation protocol controls independent of stock files and Java."""

from copy import deepcopy
from dataclasses import replace
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest

from nbtlib import Short

import live263_activation as activation


def sample(codes=()):
    root = dict(xPos=-1, zPos=0, PostProcessing=[[] for _ in range(24)], block_ticks=[], fluid_ticks=[])
    root["PostProcessing"][0] = list(map(Short, codes))
    return SimpleNamespace(source=SimpleNamespace(seed=7, time=1), chunk=(-1, 0),
                           root=root, cell=lambda pos: 8)


def tick(delay, priority=0):
    return dict(i="minecraft:water", x=-1, y=-63, z=0, t=delay, p=priority)


class ActivationTests(unittest.TestCase):
    def project(self, before, after, *lines):
        with tempfile.TemporaryDirectory() as temp:
            trace = Path(temp) / "case.tsv"
            trace.write_text("\n".join(lines), encoding="utf-8")
            return activation.project(trace, before, after)

    def test_only_distance_two_to_ticking_with_same_inputs(self):
        a = activation.Trial(Path("a"), (-1, 0), 12345, 1, "easy")
        b = replace(a, center=(1, 0))
        self.assertEqual(activation.orient(a, b, (-1, 0)), (b, a))
        self.assertEqual(activation.orient(a, b, (1, 1)), (a, b))
        for pos in [(0, 0), (2, 0), (10, 20)]:
            with self.assertRaises(ValueError):
                activation.orient(a, b, pos)
        for change in (dict(seed=1), dict(time=0), dict(difficulty="normal")):
            with self.assertRaises(ValueError):
                activation.orient(a, replace(b, **change), (-1, 0))

    def test_negative_chunk_sparse_input_preserves_repeats_and_halo(self):
        data = activation.input_record(sample([31, 31]))
        self.assertEqual(data["marks"], [[-4, 31], [-4, 31]])
        self.assertEqual(len(data["cells"]), 7)
        self.assertIn([-1, -63, 0, 8], data["cells"])
        self.assertIn([0, -63, 0, 8], data["cells"])
        self.assertIn([-1, -63, -1, 8], data["cells"])
        for code in (-1, 4096):
            with self.assertRaisesRegex(ValueError, "packed"):
                activation.input_record(sample([code]))

    def test_duplicate_mark_and_first_accepted_insertion(self):
        after = sample()
        after.root["fluid_ticks"] = [tick(5)]
        result = self.project(sample([31, 31]), after,
                              "1\tmark\t-1\t-63\t0\t8\t-4\t31",
                              "1\tschedule\t-1\t-63\t0\tminecraft:water\t5\t0\t1\t0",
                              "2\tmark\t-1\t-63\t0\t8\t-4\t31",
                              "2\tschedule\t-1\t-63\t0\tminecraft:water\t5\t1\t0\t0",
                              "2\tfluid_ticks\t-1\t-63\t0\tminecraft:water\t5\t0", "resolved")
        self.assertEqual([a[:3] for a in result["attempts"]], [[0, True, True], [1, True, False]])
        self.assertEqual(result["marks"][0], [31, 31])
        self.assertEqual(result["cells"], [[-1, -63, 0, 8, 8]])
        self.assertEqual(result["final_fluid_ticks"], [["minecraft:water", -1, -63, 0, 5, 0]])

    def test_prior_tick_wins_despite_different_delay_and_priority(self):
        before, after = sample([31]), sample()
        before.root["fluid_ticks"] = after.root["fluid_ticks"] = [tick(8, 1)]
        event = "1\tschedule\t-1\t-63\t0\tminecraft:water\t5\t0\t{}\t0"
        first = "1\tmark\t-1\t-63\t0\t8\t-4\t31"
        packed = "1\tfluid_ticks\t-1\t-63\t0\tminecraft:water\t8\t1"
        result = self.project(before, after, first, event.format(0), packed, "resolved")
        self.assertEqual(result["fluid_ticks"], result["final_fluid_ticks"])
        with self.assertRaisesRegex(ValueError, "dedup"):
            self.project(before, after, first, event.format(1), packed, "resolved")
        with self.assertRaisesRegex(ValueError, "Queue"):
            self.project(before, after, first, event.format(0), "resolved")
        after.root["fluid_ticks"].append(tick(5))
        with self.assertRaisesRegex(ValueError, "duplicate"):
            activation.queues(after.root)

    def test_partial_bubble_control_records_attempt_without_mutation(self):
        before, after = sample([31, 31]), sample()
        original = deepcopy(before.root)
        after.cell = lambda pos: 9
        lines = ("1\tmark\t-1\t-63\t0\t8\t-4\t31",
                 "1\tread\t-1\t-63\t0\t8",
                 "1\tattempt\t-1\t-63\t0\t9\t2")
        result = self.project(before, after, *lines, "unresolved")
        self.assertFalse(result["resolved"])
        self.assertEqual(result["writes"], [[0, -1, -63, 0, 9, 2]])
        self.assertEqual(result["reads"], [[0, -1, -63, 0]])
        self.assertEqual(before.root, original)
        with self.assertRaises(ValueError):
            self.project(before, after, *lines, "resolved")
        with self.assertRaises(ValueError):
            self.project(before, after, *lines, *lines, "unresolved")

    def test_truncated_trace_changed_reads_or_uncleared_marks_are_rejected(self):
        before = sample([31])
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.project(before, sample(), "resolved")
        trace = ("1\tmark\t-1\t-63\t0\t8\t-4\t31", "resolved")
        after = sample()
        after.cell = lambda pos: 9
        with self.assertRaisesRegex(ValueError, "Reads differ"):
            self.project(before, after, *trace)
        with self.assertRaisesRegex(ValueError, "Pending marks"):
            self.project(before, before, *trace)


if __name__ == "__main__":
    unittest.main()
