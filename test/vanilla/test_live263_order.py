"""Synthetic checks for the one-ticket order extractor, without a JVM or a save."""

from dataclasses import replace
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import live263_order as order


def observations(control=order.FOREST):
    # One FULL spawn and a 5x5 FULL region around the force-loaded target.
    start = 1_700_000_000_000_000_000
    rows = []
    for stage, radius in order.STAGES.items():
        for x, z in sorted(order.square(control.spawn_chunk, radius) | order.square(control.target, radius + 2)):
            rows.append(f"minecraft:{stage}\t{x}\t{z}\t{start}\t5\t31")
            start += 10
    return rows


class OrderTests(unittest.TestCase):
    def test_chamber_order_is_disjoint_from_forest_control(self):
        control = order.CHAMBER
        self.assertEqual(control.spawn_chunk, (6, -2))
        rows = "\n".join(observations(control))
        with self.assertRaisesRegex(ValueError, "Missing"):
            order.parse(rows)
        stages = order.parse(rows, control)
        sources = order.select(stages["features"], control)
        self.assertEqual(len(sources), 49)
        stats = order.sequence_stats(sources, control)
        self.assertEqual(set(stats["witnesses"]), set(map(str, control.witnesses)))
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            order.select(stages["features"])

    def test_owner_comparison_uses_each_recorded_clock_and_exact_target(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            (folder / "plan.json").write_text("{}", encoding="utf-8")
            for control in (order.FOREST, order.CHAMBER, order.SPRUCE):
                with patch.object(order, "metadata", side_effect=[(2, 0, 0), (3, 0, 0)]), \
                        patch.object(order, "registry", return_value=({}, {"forest": 1}, {})), \
                        patch.object(order, "chunk_row", return_value={"category": "unseen_variant"}) as compare:
                    result = order.compare_owner(folder, folder / "owner", folder / "data", control)
                self.assertEqual(result["category"], "unseen_variant")
                self.assertEqual(compare.call_args.args[1], control.target)
                self.assertEqual(compare.call_args.kwargs["structures"], control.structures)
                inputs = compare.call_args.args[2]
                self.assertEqual([s.time for s in inputs], [2, 3])
                self.assertEqual([s.region for s in inputs],
                                 [order.region_folder(folder / name) for name in order.TRIALS])

    def test_structure_controls_require_start_and_references(self):
        key = "minecraft:trial_chambers"
        x, z = order.CHAMBER.target
        start = dict(id=key, ChunkX=x, ChunkZ=z, Children=[{}])
        data = dict(starts={key: start}, References={key: [x | (z << 32)]})
        order.check_structures(data, (x, z), order.CHAMBER)
        with self.assertRaisesRegex(ValueError, "Unexpected"):
            order.check_structures(data, (x, z), order.FOREST)
        with self.assertRaisesRegex(ValueError, "reference"):
            order.check_structures(dict(data, References={key: [42]}), (x, z), order.CHAMBER)
        start["ChunkX"] += 1
        with self.assertRaisesRegex(ValueError, "start"):
            order.check_structures(data, (x, z), order.CHAMBER)

    def test_sorted_export_excludes_spawn_and_preserves_nanoseconds(self):
        stages = order.parse("\n".join(reversed(observations())))
        self.assertEqual(len(stages["structure_starts"]), 998)
        self.assertEqual(len(stages["features"]), 58)
        selected = order.select(stages["features"])
        expected = sorted((x, z) for x in range(7) for z in range(-15, -8))
        self.assertEqual([v.pos for v in selected], expected)
        self.assertEqual(order.order_bytes(selected), "".join(f"{x} {z}\n" for x, z in expected).encode())
        self.assertEqual(order.sequence_stats(selected)["min_adjacent_gap_ns"], 5)

    def test_missing_repeated_and_unexpected_status(self):
        rows = observations()
        for text in ["\n".join(rows[1:]), "\n".join(rows + [rows[0]]),
                     "minecraft:unknown\t0\t0\t1\t1\t1", "minecraft:features\t3\t-12\t1\t0\t5"]:
            with self.assertRaises(ValueError):
                order.parse(text)

    def test_read_before_neighbor_terrain_finished(self):
        rows = observations()
        i = next(i for i, row in enumerate(rows) if row.startswith("minecraft:terrain\t-1\t-16\t"))
        fields = rows[i].split("\t")
        fields[4] = "1000000"
        rows[i] = "\t".join(fields)
        with self.assertRaisesRegex(ValueError, "before terrain"):
            order.parse("\n".join(rows))

    def test_missing_center_and_unrecorded_neighbor_writers(self):
        features = order.parse("\n".join(observations()))["features"]
        missing = features.copy()
        del missing[order.TARGET]
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            order.select(missing)
        # A source five chunks from the target can still write to ring four.
        extra = (8, -12)
        features[extra] = order.Visit(extra, 1, 1, 1)
        with self.assertRaisesRegex(ValueError, "Another source"):
            order.select(features)

    def test_overlapping_windows_or_ties_are_not_ordered(self):
        features = order.parse("\n".join(observations()))["features"]
        first, second, third = order.select(features)[:3]
        features[first.pos] = replace(first, duration=third.start - first.start + 1)
        with self.assertRaisesRegex(ValueError, "Overlapping"):
            order.select(features)
        features[first.pos] = replace(first, start=second.start)
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            order.select(features)

    def test_inversion_counts_distinguish_dependency_distance(self):
        visits = [order.Visit(p, i, 1, 1) for i, p in enumerate([(0, -15), (2, -15), (5, -15)])]
        result = order.sequence_diff(visits, visits[::-1])
        self.assertEqual(result, dict(changed_ranks=2, reversed_pairs=3, reversed_pairs_with_shared_chunks=1))

    def test_tick_changes_do_not_depend_on_a_common_prefix(self):
        a = ["minecraft:oak_leaves", 49, 82, -221, 0, 0]
        b = ["minecraft:oak_leaves", 50, 82, -221, 0, 0]
        c = ["minecraft:birch_leaves", *a[1:]]
        self.assertEqual(order.tick_diff([a, b], [b, c, [*a[:4], 1, -1]]), dict(
            different_queues=1, first_only=0, second_only=1, timing_changes=1, common_reordered=1))
        self.assertEqual(order.tick_diff([a, b, c], [b, c])["common_reordered"], 0)

    def test_reject_path_reuse_escape_and_invalid_plan_before_java(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root).resolve()
            study = base / "study"
            source = study / "one"
            source.mkdir(parents=True)
            (source / "plan.json").write_text("{}", encoding="utf-8")
            with patch.object(order, "BASE", base), patch.object(order, "STUDY", study), \
                    patch.object(order, "extract") as extract:
                for out in [source, source / "nested", study, study / ".." / "outside"]:
                    with self.assertRaises(ValueError):
                        order.validate_paths(source, out, False)
                with self.assertRaises((ValueError, KeyError)):
                    order.inspect(source, study / "new", None)
                self.assertFalse((study / "new").exists())
                extract.assert_not_called()


class RockTransitions(unittest.TestCase):
    def setUp(self):
        self.ids = {"minecraft:stone": 1, "minecraft:diorite": 4,
                    "minecraft:andesite": 6, "minecraft:granite": 2}
        self.before = np.ones(256 * 129, dtype=np.uint32)

    def test_absolute_positions_negative_z_order_and_upper_cutoff(self):
        first, second = self.before.copy(), self.before.copy()
        first[[0, 273, 32767, 32768]] = [4, 6, 4, 7]
        second[[0, 273, 32767]] = 2
        self.assertEqual(order.rock_rows(self.before, first, second, self.ids),
                         b"48\t-64\t-192\t1\t4\t2\n49\t-63\t-191\t1\t6\t2\n63\t63\t-177\t1\t4\t2\n")

    def test_missing_or_unrelated_changes_cannot_enter_the_control(self):
        first, second = self.before.copy(), self.before.copy()
        for before, a, b in [(1, 4, 4), (1, 7, 2), (2, 4, 2)]:
            self.before[0], first[0], second[0] = before, a, b
            with self.assertRaises(ValueError):
                order.rock_rows(self.before, first, second, self.ids)
        with self.assertRaises(ValueError):
            order.rock_rows(self.before[:-512], first, second, self.ids)


if __name__ == "__main__":
    unittest.main()
