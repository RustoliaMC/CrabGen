"""Small synthetic order and tick controls, without Java or host files."""

from pathlib import Path
import struct
import tempfile
import unittest
from unittest.mock import patch

import numpy as np

import live263_order_host as host
from live263_order import Visit, square


def write_columns(path, positions, seed=0):
    # The fixture is assembled independently from the reader's shape constants.
    with path.open("wb") as out:
        out.write(struct.pack("<8siqI", b"CG263ORD", 5023, seed, len(positions)))
        for x, z in positions:
            out.write(struct.pack("<ii", x, z))
            out.write(struct.pack("<I", 1))
            out.write(bytes(4 * (16 * 16 * 384 - 1)))
            out.write(struct.pack("<I", 17) * (4 * 4 * 96))


class HostTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.file = self.folder / "capture"

    def test_spruce_seed_and_coordinates_are_checked_separately(self):
        control = host.order.SPRUCE
        points = [(x, z) for z in range(1030, 1035) for x in range(1009, 1014)]
        write_columns(self.file, points, seed=12345)
        result = [pos for pos, _, _ in host.columns(self.file, 2, {17: 5}, control)]
        self.assertEqual(result, points)
        with self.assertRaisesRegex(ValueError, "seed"):
            list(host.columns(self.file, 2, {17: 5}))
        write_columns(self.file, host.CHUNKS, seed=12345)
        with self.assertRaisesRegex(ValueError, "column"):
            list(host.columns(self.file, 2, {17: 5}, control))
        self.file.write_bytes("".join(f"{x} {z}\n" for z in range(1029, 1036)
                                      for x in range(1008, 1015)).encode())
        host.check_order(self.file, "x-fast", self.folder, control)
        with self.assertRaisesRegex(ValueError, "source order"):
            host.check_order(self.file, "x-fast", self.folder)

    def test_x_fast_and_matching_observed_bytes(self):
        lines = [f"{x} {z}\n" for z in range(-15, -8) for x in range(7)]
        control = "".join(lines).encode()
        observed = "".join(lines[::-1]).encode()
        saved = self.folder / "01-frozen"
        saved.mkdir()
        (saved / "order.txt").write_bytes(observed)
        self.file.write_bytes(control)
        host.check_order(self.file, "x-fast", self.folder)
        with self.assertRaisesRegex(ValueError, "order"):
            host.check_order(self.file, "01-frozen", self.folder)
        self.file.write_bytes(observed)
        host.check_order(self.file, "01-frozen", self.folder)
        for wrong in (observed, control.rstrip(), control + b"0 -15\n", control.replace(b"\n", b"\r\n")):
            self.file.write_bytes(wrong)
            with self.assertRaisesRegex(ValueError, "order"):
                host.check_order(self.file, "x-fast", self.folder)

    def test_block_and_biome_registry_checks(self):
        self.file.write_bytes(b"0\tminecraft:air\t\n1\tminecraft:water\tlevel=0\n")
        names = {0: "minecraft:air", 1: "minecraft:water[level=0]"}
        self.assertEqual(host.block_names(self.file, names), {"minecraft:air", "minecraft:water"})
        with self.assertRaisesRegex(ValueError, "states"):
            host.block_names(self.file, {0: "minecraft:air", 1: "minecraft:water[level=1]"})
        known = {"minecraft:plains": 5}
        self.file.write_bytes(b"17\tminecraft:plains\n")
        self.assertEqual(host.biome_map(self.file, known), {17: 5})
        for bad in ["1\tminecraft:void", "-1\tminecraft:plains", "1\tminecraft:plains\n1\tminecraft:plains",
                    "17\tminecraft:plains\n42\tminecraft:plains"]:
            self.file.write_text(bad, encoding="utf-8")
            with self.assertRaises(ValueError):
                host.biome_map(self.file, known)

    def test_binary_header_bounds_and_order(self):
        p = (3, -12)
        with patch.object(host, "CHUNKS", (p,)):
            write_columns(self.file, [p])
            [(pos, blocks, biomes)] = list(host.columns(self.file, 2, {17: 5}))
            self.assertEqual((pos, len(blocks), len(biomes)), (p, 98304, 1536))
            self.assertEqual(int(blocks[0]), 1)
            self.assertTrue(np.all(biomes == 5))
            with self.assertRaisesRegex(ValueError, "state"):
                list(host.columns(self.file, 1, {17: 5}))
            with self.assertRaisesRegex(ValueError, "biome"):
                list(host.columns(self.file, 2, {5: 17}))
            clean = self.file.read_bytes()
            for at, bad in [(0, b"X"), (8, b"\xff"), (12, b"\x01"), (20, b"\x00"), (24, b"\x05")]:
                self.file.write_bytes(clean[:at] + bad + clean[at + 1:])
                with self.assertRaises(ValueError):
                    list(host.columns(self.file, 2, {17: 5}))
            for wrong in (clean[:-1], clean + b"\n"):
                self.file.write_bytes(wrong)
                with self.assertRaisesRegex(ValueError, "length"):
                    list(host.columns(self.file, 2, {17: 5}))

    def test_first_tick_survives_and_common_order_is_compared(self):
        saved = [["minecraft:stone", 50, 70, -188, 0, 0], ["minecraft:air", 50, 70, -188, 0, 0]]
        lines = [f"3\t-12\t{i}\t50\t70\t-188\t{key}\t{delay}\t{priority}" for i, (key, delay, priority)
                 in enumerate([("minecraft:air", 1, 0), ("minecraft:air", 9, 2), ("minecraft:stone", 0, 0)])]
        self.file.write_text("\n".join(lines), encoding="utf-8")
        queue = host.read_ticks(self.file, {"minecraft:stone", "minecraft:air"})[(3, -12)]
        comparison = host.Ticks()
        comparison.add((3, -12), queue, saved)
        stats = comparison.report()
        self.assertEqual(stats["raw_requests"], 3)
        self.assertEqual(stats["duplicate_requests"], 1)
        self.assertEqual(stats["distinct_keys"], 2)
        self.assertEqual(stats["shared_keys"], 2)
        self.assertEqual(stats["common_reordered_chunks"], 1)
        self.assertEqual(stats["common_timing_differences"], 1)
        self.assertEqual(stats["ordered_key_matches"], 0)
        self.assertEqual(stats["prefix_keys"], 0)
        self.assertEqual(stats["first_key_mismatch"]["host"][4:], (1, 0))
        self.assertEqual(stats["saved_timings"], [dict(delay=0, priority=0, count=2)])
        comparison.add((3, -12), queue, [saved[0], ["minecraft:gravel", 50, 70, -188, 2, 0]])
        stats = comparison.report()
        self.assertEqual(stats["host_only_types"], {"minecraft:air": 1})
        self.assertEqual(stats["stock_only_types"], {"minecraft:gravel": 1})

    def test_tick_length_index_position_id_and_priority(self):
        good = ["3", "-12", "0", "50", "70", "-188", "minecraft:air", "1", "0"]
        for i, value in [(0, "0"), (1, "-11"), (2, "1"), (3, "47"), (4, "-65"), (4, "320"),
                         (5, "-193"), (6, "unknown"), (7, "-1"), (8, "4"), (8, "0\textra")]:
            bad = good.copy()
            bad[i] = value
            self.file.write_text("\t".join(bad), encoding="utf-8")
            with self.subTest(index=i, value=value), self.assertRaises(ValueError):
                host.read_ticks(self.file, {"minecraft:air"})

    def test_quart_position_and_named_transition(self):
        records = host.Cells()
        data = np.zeros(1536, dtype=np.uint32)
        saved = data.copy()
        saved[-1] = 7
        records.add((3, -12), 4, data, saved)
        report = records.report({0: "minecraft:forest", 7: "minecraft:river"})
        self.assertEqual(report["equal"], 1535)
        self.assertEqual(report["top_transitions"], [
            dict(host="minecraft:forest", stock="minecraft:river", count=1, first_position=(60, 316, -180))])

    def test_full_window_and_center_are_scored_against_both_trials(self):
        scene = self.folder / "x-fast"
        scene.mkdir()
        (scene / "order.txt").write_bytes("".join(f"{x} {z}\n" for z in range(-15, -8)
                                                  for x in range(7)).encode())
        (scene / "block_ticks.tsv").write_bytes(b"")
        points = [(x, z) for z in range(-14, -9) for x in range(1, 6)]
        write_columns(scene / "columns.bin", points)
        tables = ({}, {"minecraft:plains": 5}, {0: "minecraft:air", 1: "minecraft:stone"})

        def reference(region, pos, _):
            blocks = np.zeros(98304, dtype=np.uint32)
            if "02-frozen" in region.parts and pos == (3, -12):
                blocks[0] = 1
            return dict(blocks=blocks, biomes=np.full(1536, 5, dtype=np.uint32), block_ticks=[])

        with patch.object(host.order, "read_column", side_effect=reference):
            results = host.compare_scene(scene, self.folder, self.folder, tables, set(), {17: 5})
        first, second = results.values()
        self.assertEqual(first["full"]["blocks"]["compared"], 2457600)
        self.assertEqual(first["full"]["blocks"]["different"], 25)
        self.assertEqual(first["full"]["biomes"]["equal"], 38400)
        self.assertEqual(first["full"]["block_ticks"]["ordered_key_matches"], 25)
        self.assertEqual(first["center"]["blocks"]["different"], 1)
        self.assertEqual(second["full"]["blocks"]["different"], 24)
        self.assertEqual(second["center"]["blocks"]["different"], 0)


class MatchedOrderTest(unittest.TestCase):
    def test_each_matching_area_must_be_complete_including_tick_order(self):
        def window():
            return dict(chunks=25, blocks=dict(compared=2457600, different=0),
                        biomes=dict(compared=38400, different=0), block_ticks=dict(exact_queue_matches=25))

        report = {"comparisons": {name: {name: {"full": window()}} for name in host.order.TRIALS}}
        host.require_matched(report)
        for name in host.order.TRIALS:
            for field, metric, value in [("blocks", "different", 1), ("biomes", "compared", 38399),
                                         ("block_ticks", "exact_queue_matches", 24)]:
                area = report["comparisons"][name][name]
                area["full"][field][metric] = value
                with self.assertRaises(ValueError):
                    host.require_matched(report)
                area["full"] = window()


class FullBoundsTest(unittest.TestCase):
    def setUp(self):
        self.target = (3, -12)
        self.features = {p: Visit(p, 7, 3, 27) for p in square(self.target, 3)}
        self.full = {p: Visit(p, 11, 1, 31) for p in square(self.target, 2)}

    def test_waits_for_each_holder_own_nine_full_completions(self):
        # The center is in every participating 3x3. An early start does
        # not make it ready. Include one unrelated spawn and a tied end.
        self.full[self.target] = Visit(self.target, 9, 11, 31)
        far = (-2, 0)
        self.features[far] = Visit(far, 1, 90, 27)
        self.full[far] = Visit(far, 100, 90, 31)
        self.full[(1, -14)] = Visit((1, -14), 12, 8, 32)
        report = host.full_bounds(self.features, self.full)
        self.assertEqual(report["earliest_minus_last_feature_ns"], 10)
        self.assertEqual(report["first_full_start_minus_last_feature_ns"], -1)
        self.assertEqual(len(report["earliest_holders"]), 9)
        self.assertEqual(report["holders"][0]["last_full_neighbors"], [(1, -14), self.target])
        self.assertTrue(report["activation_overlap_excluded"])

    def test_outer_corner_only_delays_its_adjacent_holder(self):
        self.full[(1, -14)] = Visit((1, -14), 11, 20, 31)
        report = host.full_bounds(self.features, self.full)
        self.assertEqual(len(report["earliest_holders"]), 8)
        self.assertNotIn((2, -13), report["earliest_holders"])
        self.assertEqual(report["earliest_prerequisites_end_ns"], 12)
        self.assertEqual(report["holders"][0]["prerequisites_end_ns"], 31)

    def test_nonpositive_margin_does_not_imply_a_callback(self):
        p = (0, -15)
        self.features[p] = Visit(p, 10, 3, 27)
        report = host.full_bounds(self.features, self.full)
        self.assertEqual(report["earliest_minus_last_feature_ns"], -1)
        self.assertFalse(report["activation_overlap_excluded"])
        self.assertEqual(report["holders"][0]["features_finished"], 48)
        self.features[p] = Visit(p, 10, 2, 27)
        self.assertEqual(host.full_bounds(self.features, self.full)["earliest_minus_last_feature_ns"], 0)
        self.assertFalse(host.full_bounds(self.features, self.full)["activation_overlap_excluded"])

    def test_missing_or_malformed_event_fails_closed(self):
        for events, p in ((self.features, (0, -15)), (self.full, (5, -10))):
            original = events.pop(p)
            with self.assertRaisesRegex(ValueError, "Missing"):
                host.full_bounds(self.features, self.full)
            for bad in (Visit(p, 4, 0, 1), Visit((1, 1), 4, 1, 1)):
                events[p] = bad
                with self.assertRaisesRegex(ValueError, "Invalid"):
                    host.full_bounds(self.features, self.full)
            events[p] = original


if __name__ == "__main__":
    unittest.main()
