"""Synthetic controls for the opt-in mutable bubble reference."""

from copy import deepcopy
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from nbtlib import Short

import live263_bubble as bubble


class BubbleTests(unittest.TestCase):
    # One synthetic source over magma with a second source above it.
    def setUp(self):
        self.ids = {"minecraft:water": 7, "minecraft:magma_block": 8,
                    "minecraft:bubble_column[drag=true]": 9}
        self.states = {(-1, -62, 0): 7, (-1, -61, 0): 7, (-1, -63, 0): 8}
        root = dict(xPos=-1, zPos=0, PostProcessing=[[] for _ in range(24)],
                    block_ticks=[], fluid_ticks=[])
        root["PostProcessing"][0] = [Short(47)]
        self.before = SimpleNamespace(root=root, chunk=(-1, 0), ids=self.ids,
                                      source=SimpleNamespace(seed=2, time=1, region=Path("test")),
                                      cell=lambda p: self.states.get(p, 1))
        self.data = bubble.prepare(self.before)
        self.replay = bubble.Replay(self.before, self.data)
        self.origin = (-1, -62, 0)

    def change(self):
        self.replay.visit = 0
        self.replay.expected = (self.origin, 9)
        self.replay.change(self.origin, ("7", "9", "2"))

    def test_sparse_column_includes_neighbors_across_chunk_edges(self):
        cells = self.data["cells"]
        self.assertIn([0, -61, 0, 1], cells)
        self.assertIn([-1, -61, -1, 1], cells)
        self.assertIn([-1, -60, 0, 1], cells)
        self.assertEqual(len(cells), len({tuple(c[:3]) for c in cells}))

    def test_callback_trace_keeps_mutable_state_isolated(self):
        lines = ["1\tmark\t-1\t-62\t0\t7\t-4\t47", "1\tread\t-1\t-62\t0\t7",
                 "1\tattempt\t-1\t-62\t0\t9\t2", "1\twrite\t-1\t-62\t0\t7\t9\t2"]
        for (dx, dy, dz), name in zip(bubble.FACES, bubble.DIRECTIONS):
            pos = dx - 1, dy - 62, dz
            state = self.before.cell(pos)
            lines.append(f"1\tcallback\t{dx-1}\t{dy-62}\t{dz}\t{state}\t{name}\t2\t511")
        lines += ["1\tread\t-1\t-62\t0\t9",
                  "1\tschedule\t-1\t-61\t0\tminecraft:water\t5\t0\t1\t0",
                  "1\tfluid_ticks\t-1\t-61\t0\tminecraft:water\t5\t0", "resolved"]
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "trace.tsv"
            path.write_text("\n".join(lines), encoding="utf-8")
            self.replay.replay(path, self.data)
        result = self.replay.result(self.before)
        self.assertEqual(result["version"], 2)
        self.assertEqual(result["changes"], [[0, -1, -62, 0, 7, 9, 2]])
        self.assertEqual(len(result["callbacks"]), 6)
        self.assertEqual(self.before.cell(self.origin), 7)
        self.assertEqual(self.replay.states[self.origin], 9)
        after = deepcopy(self.before)
        after.root["PostProcessing"][0] = []
        after.cell = lambda p: self.replay.states[p]
        with self.assertRaisesRegex(ValueError, "queue mismatch"):
            self.replay.check(after)
        after.root["fluid_ticks"] = [dict(i="minecraft:water", x=-1, y=-61, z=0, t=5, p=0)]
        self.replay.check(after)
        after.cell = self.before.cell
        with self.assertRaisesRegex(ValueError, "State mismatch"):
            self.replay.check(after)

    def test_no_automatic_resolution_or_incomplete_updates(self):
        prefix = ["1\tmark\t-1\t-62\t0\t7\t-4\t47", "1\tattempt\t-1\t-62\t0\t9\t2"]
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "trace.tsv"
            for tail in (["unresolved"], ["resolved"], ["1\twrite\t-1\t-62\t0\t7\t9\t2", "resolved"]):
                path.write_text("\n".join(prefix + tail), encoding="utf-8")
                with self.assertRaises(ValueError):
                    bubble.Replay(self.before, self.data).replay(path, self.data)
        self.assertEqual(self.before.cell(self.origin), 7)

    def test_reject_unexpected_direction_depth_flags_or_changes(self):
        self.change()
        for args in (("1", "west", "2", "511"), ("1", "east", "2", "512"),
                     ("1", "east", "3", "511"), ("8", "east", "2", "511")):
            with self.assertRaises(ValueError):
                self.replay.callback((-2, -62, 0), args)
        with self.assertRaises(ValueError):
            self.replay.change(self.origin, ("9", "7", "2"))

    def test_scheduling_deduplicates_equal_type_and_position(self):
        for order, accepted in enumerate((1, 0)):
            self.replay.schedule(self.origin, ("minecraft:water", "5", str(order), str(accepted), "0"))
        self.assertEqual(len(self.replay.queue["fluid_ticks"]), 1)
        with self.assertRaisesRegex(ValueError, "first-wins"):
            self.replay.schedule(self.origin, ("minecraft:water", "5", "2", "1", "0"))

    def test_revisited_bubble_and_sand_use_separate_block_queue(self):
        self.change()
        for i in range(6):
            self.replay.schedule(self.origin, ("minecraft:water", "5", str(i), str(int(i == 0)), "0"))
        self.replay.schedule(self.origin, ("minecraft:bubble_column", "5", "6", "1", "0"))
        self.replay.schedule((-2, -62, 0), ("minecraft:sand", "2", "7", "1", "0"))
        self.assertEqual(self.replay.queue["block_ticks"],
                         [["minecraft:bubble_column", *self.origin, 5, 0],
                          ["minecraft:sand", -2, -62, 0, 2, 0]])
        self.assertEqual(self.replay.queue["fluid_ticks"], [["minecraft:water", *self.origin, 5, 0]])
        with self.assertRaisesRegex(ValueError, "Unexpected tick"):
            self.replay.schedule(self.origin, ("minecraft:bubble_column", "2", "8", "0", "0"))

    def test_window_uses_distance_two_pending_and_pilot_for_all_outcomes(self):
        def trial(x, seed=12345):
            return bubble.Trial(Path("test"), (x, 1024), seed, 1, "easy")

        pilot, east, offset, west = (trial(x) for x in (1024, 1025, 1026, 1023))
        cases = bubble.window_cases(pilot, east, offset, west)
        self.assertEqual(len(cases), 9)
        for (x, z), (before, finals) in cases.items():
            self.assertEqual(before, {1023: east, 1024: offset, 1025: west}[x])
            self.assertEqual(before.distance((x, z)), 2)
            self.assertEqual(finals, [pilot])
        with self.assertRaises(ValueError):
            bubble.window_cases(pilot, west, offset, east)
        with self.assertRaises(ValueError):
            bubble.window_cases(pilot, east, offset, trial(1023, seed=9))

    def test_sand_control_uses_only_the_pilot_and_requested_square(self):
        args = SimpleNamespace(pilot=Path("pilot"), sand=True, window=False, stone=False, square=[Path("square")])
        pending = bubble.Trial(Path("p"), (1024, 1024), 12345, 1, "easy")
        final = bubble.Trial(Path("s"), (1024, 1024), 12345, 1, "easy")
        with patch.object(bubble, "trial", return_value=pending) as source, \
                patch.object(bubble, "square", return_value=final) as square:
            self.assertEqual(bubble.select_cases(args), {(1023, 1026): (pending, [final])})
            source.assert_called_once_with(args.pilot.resolve())
            square.assert_called_once_with(args.square[0].resolve(), (1023, 1026))

    def test_stone_controls_use_distance_two_from_the_eastern_pilot(self):
        args = SimpleNamespace(east=Path("east"), stone=True, window=False, square=[Path("square")])
        east = bubble.Trial(Path("e"), (1025, 1024), 12345, 1, "easy")
        final = bubble.Trial(Path("s"), (1024, 1024), 12345, 1, "easy")
        with patch.object(bubble, "trial", return_value=east) as source, \
                patch.object(bubble, "square", return_value=final):
            cases = bubble.select_cases(args)
            self.assertEqual(set(cases), {(1027, 1022), (1027, 1023)})
            for chunk, (pending, finals) in cases.items():
                self.assertEqual(pending.distance(chunk), 2)
                self.assertEqual(finals, [final])
            source.assert_called_once_with(args.east.resolve())
            source.return_value = final
            with self.assertRaises(ValueError):
                bubble.select_cases(args)


if __name__ == "__main__":
    unittest.main()
