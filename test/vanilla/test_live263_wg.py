"""Synthetic controls for the stopped 26.3 generation-height comparison."""

import unittest

import nbtlib
import numpy as np

import live263_wg as wg


def chunk(pos, stage):
    layers = {}
    for kind in wg.KINDS:
        layers[kind] = nbtlib.LongArray([0] * 37)
        if stage != "full":
            layers[kind + "_WG"] = nbtlib.LongArray([0] * 37)
    return dict(DataVersion=5023, xPos=pos[0], yPos=-4, zPos=pos[1],
                Status="minecraft:" + stage, Heightmaps=layers)


class GenerationHeights(unittest.TestCase):
    def setUp(self):
        self.before = np.full((4, 256), -64, dtype=np.int16)

    def test_first_free_offset_word_boundary_and_last_cell(self):
        pos = -1, -16
        root = chunk(pos, "terrain")
        words = root["Heightmaps"]["WORLD_SURFACE_WG"]
        words[0], words[1], words[36] = 384 << 54, 64, 171 << 27
        self.before[0, [6, 7, 255]] = [320, 0, 107]
        self.before[3, 0] = 93
        stage, counts = wg.saved(root, pos, self.before)
        self.assertEqual(stage, "terrain")
        self.assertEqual(counts["wg_columns"], 256)
        self.assertEqual(counts["WORLD_SURFACE_WG_vs_terrain_wg"], 0)
        self.assertEqual(counts["WORLD_SURFACE_WG_vs_saved_live"], 3)
        self.assertEqual(counts["OCEAN_FLOOR_live_vs_terrain_live"], 1)

    def test_live_and_generation_mismatches_stay_separate(self):
        pos = 3, -15
        root = chunk(pos, "initialize_light")
        root["Heightmaps"]["OCEAN_FLOOR_WG"][0] = 1
        root["Heightmaps"]["WORLD_SURFACE"][0] = 1
        _, counts = wg.saved(root, pos, self.before)
        self.assertEqual(counts["OCEAN_FLOOR_WG_vs_terrain_wg"], 1)
        self.assertEqual(counts["WORLD_SURFACE_WG_vs_terrain_wg"], 0)
        self.assertEqual(counts["WORLD_SURFACE_WG_vs_saved_live"], 1)

    def test_full_never_substitutes_live_for_generation(self):
        pos = wg.order.TARGET
        root = chunk(pos, "full")
        root["Heightmaps"]["WORLD_SURFACE"][0] = 1
        _, counts = wg.saved(root, pos, self.before)
        self.assertEqual(counts["wg_columns"], 0)
        self.assertEqual(counts["WORLD_SURFACE_live_vs_terrain_live"], 1)
        self.assertNotIn("WORLD_SURFACE_WG_vs_terrain_wg", counts)
        root["Heightmaps"]["WORLD_SURFACE_WG"] = nbtlib.LongArray([0] * 37)
        with self.assertRaisesRegex(ValueError, "FULL"):
            wg.saved(root, pos, self.before)

    def test_pinned_status_rings_count_only_saved_generation_snapshots(self):
        observed = {}
        for radius, stage in [(2, "full"), (3, "initialize_light"), (4, "terrain")]:
            for pos in wg.order.square(wg.order.TARGET, radius) - observed.keys():
                _, counts = wg.saved(chunk(pos, stage), pos, self.before)
                observed[pos] = counts
        self.assertEqual(sum(c["live_columns"] for c in observed.values()), 81 * 256)
        self.assertEqual(sum(c["wg_columns"] for c in observed.values()), 56 * 256)

    def test_wrong_status_missing_or_malformed_maps(self):
        for pos, stage in [((3, -16), "terrain"), ((3, -15), "initialize_light"),
                           (wg.order.TARGET, "full")]:
            for bad in [None, chunk(pos, "features"), dict(chunk(pos, stage), Heightmaps=None)]:
                with self.assertRaises(ValueError):
                    wg.saved(bad, pos, self.before)
            for key in chunk(pos, stage)["Heightmaps"]:
                root = chunk(pos, stage)
                del root["Heightmaps"][key]
                with self.assertRaisesRegex(ValueError, key):
                    wg.saved(root, pos, self.before)
                for bad in (nbtlib.IntArray([0] * 37), nbtlib.LongArray([0] * 36),
                            nbtlib.LongArray([385] + [0] * 36)):
                    root["Heightmaps"][key] = bad
                    with self.assertRaises(ValueError):
                        wg.saved(root, pos, self.before)

    def test_complete_distinct_seed_zero_window(self):
        fields = (None, None, None, None, self.before, None)
        rows = [((0, *pos), fields) for pos in wg.WINDOW]
        self.assertEqual(len(wg.window(rows)), 81)
        for invalid in (rows[1:], rows + rows[:1], [((1, *wg.order.TARGET), fields)]):
            with self.assertRaises(ValueError):
                wg.window(invalid)


if __name__ == "__main__":
    unittest.main()
