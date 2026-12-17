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
