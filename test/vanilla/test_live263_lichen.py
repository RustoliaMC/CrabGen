"""Synthetic dry-face and malformed input controls. No JAR, data cache or saved world."""

from copy import deepcopy
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import live263_lichen as probe


class LichenTests(unittest.TestCase):
    def setUp(self):
        self.ids = {"minecraft:air": 0, "minecraft:stone": 1, "minecraft:polished_tuff": 2}
        self.table = {mask: mask for mask in range(64)}
        self.scenes = list(probe.sites(self.ids, self.table))
        self.trace = dict(name="east_up", results=[32, 32], ticks=0,
                          steps=[[34, 32, 32, 32, 32, 32], [32] * 6],
                          light=[False, False], heights=[False, False], randomCalls=[6, 6])

    def test_every_original_and_remaining_mask(self):
        pairs = set()
        unrelated = 0
        for row in self.scenes[2:]:
            remaining = sum(1 << i for i, n in enumerate(row["neighbors"]) if n)
            unrelated += bool(remaining & ~row["initial"])
            pairs.add((row["initial"], remaining & row["initial"]))
        self.assertGreater(unrelated, 0)
        self.assertEqual(len(self.scenes), 730)
        self.assertEqual(pairs, {(a, b) for a in range(1, 64) for b in range(64) if b & a == b})

    def test_remove_only_lost_faces_and_revisit_changed_state(self):
        row = self.scenes[1]
        got = probe.validate(row, self.trace, self.table, self.ids)
        self.assertEqual(got["results"], [32, 32])
        self.assertEqual(row["neighbors"], [0, 0, 0, 0, 0, 2])
        for field, value in [("ticks", 1), ("results", [34, 32]), ("steps", [[34] * 6] * 2),
                             ("light", [True, False]), ("heights", [False]), ("name", "wrong"),
                             ("randomCalls", [6, 5]), ("additional", True)]:
            with self.subTest(key=field), self.assertRaises(ValueError):
                probe.validate(row, {**self.trace, field: value}, self.table, self.ids)

    def test_removing_last_face_changes_light_and_height_once(self):
        row = {**self.scenes[0], "marks": 2}
        trace = dict(name="east", results=[0, 0], ticks=0, randomCalls=[6, 6],
                     steps=[[2, 0, 0, 0, 0, 0], [0] * 6],
                     light=[True, False], heights=[True, False])
        probe.validate(row, trace, self.table, self.ids)
        for i in (0, 1):
            bad = deepcopy(trace)
            bad["light"][i] = not bad["light"][i]
            with self.assertRaises(ValueError):
                probe.validate(row, bad, self.table, self.ids)
        unsupported = {**row, "neighbors": [3] * 6}
        with self.assertRaisesRegex(ValueError, "Unknown attachment"):
            probe.validate(unsupported, trace, self.table, self.ids)

    def test_unrelated_support_does_not_add_an_attachment(self):
        row = self.scenes[2]
        self.assertEqual(row["name"], "faces-1-0")
        self.assertEqual(row["neighbors"], [0, 1, 1, 1, 1, 1])
        trace = dict(name=row["name"], results=[0, 0], ticks=0, randomCalls=[6, 6],
                     steps=[[0] * 6, [0] * 6], light=[True, False], heights=[True, False])
        probe.validate(row, trace, self.table, self.ids)
        with self.assertRaisesRegex(ValueError, "Wrong final state"):
            probe.validate(row, {**trace, "results": [62, 62]}, self.table, self.ids)

    def test_fresh_directory_and_distinct_frozen_saves(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            output = base / "lichen-study"
            output.mkdir()
            (output / "first").mkdir()
            with patch.object(probe, "BASE", base), patch.object(probe, "OUTPUT", output):
                self.assertEqual(probe.destination(output / "ok"), output / "ok")
                for path in (output, output / "first", output / ".." / "outside"):
                    with self.assertRaises(ValueError):
                        probe.destination(path)
            with self.assertRaisesRegex(ValueError, "two separate"):
                probe.compare_sites(None, [output, output / "."], (), self.scenes)


if __name__ == "__main__":
    unittest.main()
