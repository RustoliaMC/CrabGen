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

    def test_structure_mode_requires_explicit_and_unmixed_trials(self):
        with self.assertRaisesRegex(ValueError, "explicit --square"):
            square.generate(SimpleNamespace(square=None, structures=True))
        release = square.JAVA_26_3
        plan = dict(self.plan, version=release.version, sha256=release.server,
                    data_version=release.data_version, preset="normal", dimension="overworld",
                    trials=["01-frozen"], seed=0, difficulty="easy")
        run = dict(self.run, frozen=True, after=1, elapsed_ticks=0)
        with tempfile.TemporaryDirectory() as tmp, patch.object(square.compare, "check_settings"):
            folders = []
            for enabled in (True, False):
                folder = Path(tmp) / str(enabled) / "01-frozen"
                region = folder / "world/dimensions/minecraft/overworld/region"
                region.mkdir(parents=True)
                (region / "r.0.0.mca").write_bytes(bytes(8192))
                (folder.parent / "plan.json").write_text(json.dumps(dict(plan, structures=enabled)))
                (folder / "run.json").write_text(json.dumps(run))
                folders.append(folder)
            for enabled in (True, False):
                with self.assertRaisesRegex(ValueError, "structures"):
                    square.references(folders, (0, 0, 0, 0), 0, structures=enabled)

    def test_structure_diagnostics_are_independent_of_five_fields(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            sources = [SimpleNamespace(time=1, region=base / name) for name in ("a", "b")]
            owner = sample()
            owner["rustolia:terrain"] = nbt.String("trial_chambers")
            owner["block_entities"] = nbt.List[nbt.Compound]([entity(-1)])
            refs = nbt.Compound({"test:structure": nbt.LongArray([1, 3, 1])})
            owner["structures"] = nbt.Compound(starts=nbt.Compound(), References=refs)
            nbt.File(owner).save(base / "-1.-1.nbt", gzipped=False)
            stock = deepcopy(owner)
            stock["LastUpdate"] = nbt.Long(1)
            stock["block_entities"][0]["keepPacked"] = nbt.Byte(0)
            stock["structures"]["References"]["test:structure"] = nbt.LongArray([1, 1, 3])
            tables = ({"minecraft:air": 0}, {"minecraft:plains": 0}, {0: "minecraft:air"})
            labels = {"blocks": tables[2], "biomes": {0: "minecraft:plains"}}
            with patch.object(square.compare, "read", return_value=stock):
                with self.assertRaisesRegex(ValueError, "stage"):
                    square.chunk_row(base, (-1, -1), sources, tables, labels)
                row = square.chunk_row(base, (-1, -1), sources, tables, labels, structures=True)
            self.assertEqual(row["matching_trials"], [0, 1])
            self.assertEqual(row["category"], "stable_equal")
            self.assertNotIn("diagnostics", square.compact(row))
            records = {}
            square.accumulate(records, row)
            square.accumulate(records, row)
            self.assertEqual(records["structures"]["chunks"]["stable_difference"], 2)
            self.assertEqual(records["structures"]["owner_references"], 6)
            self.assertEqual(records["block_entities"]["per_trial"][1]["keep_packed_only"], 2)


def entity(x, **fields):
    return nbt.Compound(id=nbt.String("minecraft:vault"), x=nbt.Int(x), y=nbt.Int(0), z=nbt.Int(-1),
                        **fields)


def entities(*items):
    return square.entity_records({"block_entities": nbt.List[nbt.Compound](items)}, (-1, -1))


class EntityTests(unittest.TestCase):
    def test_typed_by_position_and_raw_list_order(self):
        a = entity(-1, config=nbt.Compound(a=nbt.Int(1), b=nbt.Int(2)))
        b = entity(-2)
        changed_order = entity(-1, config=nbt.Compound(b=nbt.Int(2), a=nbt.Int(1)))
        ref = entities(a, b)
        for other in (entities(changed_order, b), entities(b, a)):
            result = square.compare_entities(ref, [other, other])
            self.assertEqual(result["category"], "stable_equal")
            self.assertEqual(result["ordered_category"], "stable_difference")
            self.assertEqual(result["per_trial"][0]["changed"], 0)
        changed_width = entities(entity(-1, config=nbt.Compound(a=nbt.Long(1), b=nbt.Int(2))), b)
        self.assertEqual(square.compare_entities(ref, [ref, changed_width])["category"], "observed_variant")

    def test_only_absent_byte_zero_is_a_keep_packed_only_difference(self):
        owner = entities(entity(-1), entity(-2))
        good = entities(entity(-1, keepPacked=nbt.Byte(0)), entity(-3))
        for bad in (entity(-1, keepPacked=nbt.Int(0)), entity(-1, keepPacked=nbt.Byte(1)),
                    entity(-1, keepPacked=nbt.Byte(0), config=nbt.Compound())):
            result = square.compare_entities(owner, [good, entities(bad, entity(-3))])
            self.assertEqual(result["category"], "unseen_variant")
            one, two = result["per_trial"]
            self.assertEqual((one["changed"], one["missing"], one["extra"]), (1, 1, 1))
            self.assertEqual((one["keep_packed_only"], two["keep_packed_only"]), (1, 0))

    def test_coordinate_validation_and_bounded_examples(self):
        for invalid in ((entity(-1), entity(-1)), (entity(0),), (entity(-17),)):
            with self.assertRaisesRegex(ValueError, "block entity"):
                entities(*invalid)
        records = entities(*(entity(x) for x in range(-16, 0)))
        result = square.compare_entities(entities(), [records, records])
        self.assertEqual(result["per_trial"][0]["missing"], 16)
        self.assertEqual(len(result["per_trial"][0]["first_missing"]), square.EXAMPLES)


if __name__ == "__main__":
    unittest.main()
