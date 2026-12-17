"""Server-free controls for Java 26.3 forest trace verification."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import live263_forest as forest


class ForestTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name).resolve()
        self.path = self.base / "slot.txt"
        self.rows = [
            f"source 3 -15 9 28 {forest.SLOT} -6998474136181851680",
            "3865 write 57 78 -223 0 33703 19", "end true 4732 3264",
            f"source 3 -14 9 28 {forest.SLOT} -6645421494210030480",
            "3 OCEAN_FLOOR 57 78 -223 9 33703",
            "3 WORLD_SURFACE 57 79 -223 33703 0",
            "5 biome 62 79 -215 minecraft:forest",
            "11 write 62 79 -215 0 140 19", "end true 3952 2368",
        ]
        air = np.zeros(98304, dtype=np.uint16)
        air[forest.index((57, 77, -223))] = 9
        zoom = np.full(98304, 22, dtype=np.uint16)
        self.controls = {(3, -14): (air, None, zoom), (3, -15): (air.copy(), None, zoom)}

    def replay(self, rows, order=(-15, -14)):
        self.path.write_text("\n".join(rows) + "\n", encoding="utf-8")
        return forest.replay(self.path, self.controls, list(order))[1]

    def test_carries_neighbor_mutation_but_resets_draw_counter(self):
        result = self.replay(self.rows)
        self.assertEqual(result["columns"], {"first": [33703, 0], "second": [140, 1], "north": [0, 0]})
        self.assertEqual(result["draws"], {-15: 4732, -14: 3952})
        self.assertEqual(self.controls[(3, -14)][0][forest.index((57, 78, -223))], 0)

    def test_reject_corrupt_traces_and_order(self):
        for i, bad in [(0, "source 3 -15 9 27 wrong 0"), (1, "3865 write 57 78 -223 9 33703 19"),
                       (1, "3865 write 57 78 -223 0 65535 19"), (1, "3865 write 57 321 -223 0 1 19"),
                       (1, "3865 write 57 78 -321 0 1 19"), (4, "3 OCEAN_FLOOR 57 78 -223 9 0"),
                       (6, "5 biome 62 79 -215 minecraft:plains"), (7, "4 write 62 79 -215 0 140 19")]:
            rows = self.rows.copy()
            rows[i] = bad
            with self.subTest(row=bad), self.assertRaises(ValueError):
                self.replay(rows)
        with self.assertRaisesRegex(ValueError, "order"):
            self.replay(self.rows, (-14, -15))
        with self.assertRaisesRegex(ValueError, "order"):
            self.replay(self.rows[:-1])

    def test_inactive_border_is_outside_current_source(self):
        self.controls[(3, -13)] = self.controls[(3, -14)]
        rows = self.rows.copy()
        rows[1] = "3865 write 57 78 -208 0 33703 19"
        with self.assertRaisesRegex(ValueError, "Out of bounds"):
            self.replay(rows)

    def test_routes_first_request_by_id_and_position_across_sources(self):
        trace = {
            -15: ["7 tick 49 81 -222 minecraft:oak_leaves 1", "8 tick 49 81 -225 minecraft:oak_leaves 1"],
            -14: ["3 biome 57 78 -223 minecraft:forest", "4 tick 49 81 -222 minecraft:oak_leaves 1",
                  "5 tick 49 81 -222 minecraft:birch_leaves 1", "6 tick 64 82 -217 minecraft:oak_leaves 1"],
        }
        requests = forest.tick_requests(trace)
        self.assertEqual([len(requests[c]) for c in forest.TICK_OWNERS], [1, 2, 1])
        south = requests[(3, -14)]
        self.assertEqual([(r.source_z, r.draw) for r in south], [(-15, 7), (-14, 5)])
        self.assertEqual([r.key[0] for r in south], ["minecraft:oak_leaves", "minecraft:birch_leaves"])
        packed = [("minecraft:sand", 60, 71, -219, 2, 0), (*south[0].key, 0, 0), (*south[1].key, 3, -1)]
        report = forest.tick_runs(south, packed)
        self.assertEqual(report["longest_across_sources"], 2)
        run = report["witness"]
        self.assertEqual(run["requests"], [0, 2])
        self.assertEqual(run["saved"], [1, 3])
        self.assertEqual([s["chunk"] for s in run["sources"]], [[3, -15], [3, -14]])
        self.assertEqual(run["requested_delay_counts"], [(1, 2)])
        self.assertEqual(run["saved_delay_priority_counts"], [[0, 0, 1], [3, -1, 1]])

    def test_cross_source_witness_uses_contiguous_keys_only(self):
        requests = [forest.TickRequest(("minecraft:oak_leaves", 48 + i, 81, -222),
                                      -15 if i < 4 else -14, i + 1, 1) for i in range(5)]
        saved = [(*r.key, 0, 0) for r in requests]
        gap = ("minecraft:sand", 55, 75, -222, 1, 0)
        result = forest.tick_runs(requests, saved[:3] + [gap] + saved[3:])
        self.assertEqual(result["longest"], 3)
        self.assertEqual(result["longest_across_sources"], 2)
        self.assertEqual(result["witness"]["requests"], [3, 5])
        self.assertEqual(result["witness"]["saved"], [4, 6])
        for altered in [saved[:4] + [gap] + saved[4:], saved[:3] + saved[4:], saved[::-1]]:
            with self.subTest(altered=altered):
                self.assertEqual(forest.tick_runs(requests, altered)["longest_across_sources"], 0)
        self.assertIsNone(forest.tick_runs(requests, [])["witness"])
        with self.assertRaisesRegex(ValueError, "Duplicate packed"):
            forest.tick_runs(requests, saved + [(*requests[0].key, 5, 1)])

    def test_reject_reuse_escape_and_wrong_bundle_before_subprocess(self):
        output = self.base / "forest"
        output.mkdir()
        used = output / "used"
        used.mkdir()
        with patch.object(forest, "BASE", self.base), patch.object(forest, "OUTPUT", output), \
                patch.object(forest.subprocess, "run") as run:
            for value in (self.base, output, used, output / ".." / "outside"):
                with self.subTest(path=value), self.assertRaises(ValueError):
                    forest.capture(value, self.base / "absent.jar")
            jar = self.base / "bad.jar"
            jar.write_bytes(b"wrong release")
            with self.assertRaisesRegex(ValueError, "pinned vanilla"):
                forest.capture(output / "new", jar)
            self.assertFalse((output / "new").exists())
            run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
