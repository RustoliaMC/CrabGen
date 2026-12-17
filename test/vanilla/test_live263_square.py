"""Synthetic controls for bounded 26.3 owner square comparisons."""

from copy import deepcopy
import io
import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import nbtlib as nbt
import numpy as np

import live263_square as square
from test_live263_window import sample


class SquareTests(unittest.TestCase):
    def setUp(self):
        self.plan = dict(side=512, center=[0, 0], area=[[-16, 15], [-16, 15]])
        self.run = dict(before=1, batches=[dict(chunks=list(c), gametime=1)
                                           for c in square.batches(self.plan["area"])])

    def test_negative_selection_and_inclusive_bounds(self):
        full, area = square.selection(self.plan, self.run, None)
        self.assertEqual(area, (-16, -16, 15, 15))
        self.assertEqual(full, area)
        self.assertEqual(len(list(square.positions(full))), 1024)
        _, area = square.selection(self.plan, self.run, [-1, -1, 0, 0])
        self.assertEqual(list(square.positions(area)), [(-1, -1), (0, -1), (-1, 0), (0, 0)])
        for wrong in ([-17, -1, -1, 1], [-1, 1, -1, -1], [0, 0, 16, 0]):
            with self.assertRaisesRegex(ValueError, "Bounds"):
                square.selection(self.plan, self.run, wrong)

    def test_incomplete_or_ticking_coverage_is_rejected_before_decoding(self):
        for fault in ("missing", "clock", "alignment"):
            plan, run = deepcopy(self.plan), deepcopy(self.run)
            if fault == "missing":
                run["batches"].pop()
            elif fault == "clock":
                run["batches"][0]["gametime"] += 1
            else:
                plan["center"][0] += 1
            with self.assertRaises(ValueError):
                square.selection(plan, run, [-1, -1, -1, -1])
        with self.assertRaisesRegex(ValueError, "distinct"):
            square.references([Path("."), Path(".")], None, 0)

    def test_cells_and_queues_must_match_the_same_trial(self):
        def cells(owner, a, b):
            return square.window.compare_cells((-1, 0), "blocks", np.array(owner),
                                               [np.array(a), np.array(b)], ["a", "b"])

        row = {key: cells([0], [0], [0]) for key in square.window.ARRAYS}
        row.update({key: square.window.compare_events((-1, 0), key, [], [[], []])
                    for key in square.window.LISTS})
        self.assertEqual(square.exact_matches(row, 2), ("stable_equal", [0, 1]))
        row["blocks"] = cells([0, 1], [0, 0], [1, 1])
        self.assertEqual(row["blocks"]["counts"]["observed_variant"], 2)
        self.assertEqual(square.exact_matches(row, 2), ("unseen_variant", []))
        row["blocks"] = cells([1], [0], [1])
        self.assertEqual(square.exact_matches(row, 2), ("observed_variant", [1]))
        row["posts"] = square.window.compare_events((-1, 0), "posts", [], [[], [(1,)]])
        self.assertEqual(square.exact_matches(row, 2), ("unseen_variant", []))

    def test_bounded_record_and_shared_registry(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            region = [SimpleNamespace(time=1, region=base / name) for name in ("a", "b")]
            owner = sample()
            owner["rustolia:terrain"] = nbt.String("biome_features")
            nbt.File(owner).save(base / "-1.-1.nbt", gzipped=False)
            stock = sample()
            stock["LastUpdate"] = nbt.Long(1)
            for section in stock["sections"]:
                if "block_states" in section:
                    section["block_states"]["palette"][0] = nbt.String("minecraft:stone")
            tables = ({"minecraft:air": 0, "minecraft:stone": 1},
                      {"minecraft:plains": 0}, {0: "minecraft:air", 1: "minecraft:stone"})
            folders = [s.region for s in region]
            selected = (folders, (-16, -16, 15, 15), (-1, -1, -1, -1), region)
            stream = io.StringIO()
            with patch.object(square, "references", return_value=selected), \
                    patch.object(square.window, "registry", return_value=tables) as load, \
                    patch.object(square.compare, "read", return_value=stock) as read:
                summary = square.audit(None, base, folders, seed=0, stream=stream)
            load.assert_called_once()
            self.assertEqual(read.call_count, 2)
            self.assertEqual(summary["matching_chunks_per_trial"], [0, 0])
            self.assertEqual(summary["owner_chunks_with_posts"], 1)
            self.assertEqual(summary["totals"]["blocks"]["counts"]["stable_difference"], 98304)
            detail = json.loads(stream.getvalue())
            self.assertEqual(detail["category"], "stable_difference")
            self.assertEqual(detail["blocks"]["names"]["1"], "minecraft:stone")
            self.assertEqual(len(detail["blocks"]["examples"]), square.EXAMPLES)
            self.assertEqual(detail["blocks"]["examples"][0]["position"], [-16, -64, -16])

    def test_failed_audit_leaves_no_details_and_never_replaces_a_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            output = base / "rows.jsonl"
            args = SimpleNamespace(square=None, window=None, bounds=None, data=None, seed=0,
                                   details=output)
            with patch.object(square, "BASE", base), \
                    patch.object(square, "audit", side_effect=ValueError("bad input")):
                with self.assertRaisesRegex(ValueError, "bad input"):
                    square.generate(args)
                self.assertFalse(output.exists())
                output.write_text("prior")
                with self.assertRaisesRegex(ValueError, "new"):
                    square.generate(args)
                self.assertEqual(output.read_text(), "prior")


if __name__ == "__main__":
    unittest.main()
