"""Offline synthetic checks for the six-sample spruce comparison."""

import unittest

import live263_spruce as spruce


class SpruceTests(unittest.TestCase):
    def test_rarity_offset_order_and_saved_height_hypothesis(self):
        heights = [0] * 256
        heights[7 * 16 + 6] = 69
        at, candidates = spruce.proposals((1010, 1033), 83, heights)
        self.assertEqual(at, (16166, 69, 16535))
        self.assertEqual(len(candidates), 96)
        self.assertIn((16159, 69, 16537), candidates)
        heights[7 * 16 + 6] -= 4
        shifted, other = spruce.proposals((1010, 1033), 83, heights)
        self.assertEqual(shifted[1], 65)
        self.assertEqual(other, [(x, y - 4, z) for x, y, z in candidates])
        _, west = spruce.proposals((1013, 1031), 83, [69] * 256)
        self.assertEqual(west[34], (16206, 68, 16503))

    def test_status_interval_boundaries_and_one_chunk_radius(self):
        visit = spruce.order.Visit
        stages = {
            "features": {(0, 0): visit((0, 0), 10, 10, 2)},
            "initialize_light": {(1, 1): visit((1, 1), 4, 6, 3),
                                 (0, -1): visit((0, -1), 4, 7, 3),
                                 (2, 0): visit((2, 0), 1, 1, 3)},
            "light": {(1, 0): visit((1, 0), 20, 5, 3)},
            "full": {},
        }
        spans = spruce.timing(stages, (0, 0))
        self.assertEqual(spans["initialize_light"], dict(finished_before=1, overlapping=1))
        self.assertEqual(spans["light"], dict(finished_before=0, overlapping=0))

    def test_changes_must_pair_each_snow_with_its_own_grass(self):
        ids = {f"minecraft:{name}": i for i, name in enumerate(
            ["air", "brown_mushroom", "snow[layers=1]", "grass_block[snowy=false]", "grass_block[snowy=true]"])}
        sites = {(x, 69, 0): (1, 2 if x < 19 else 0) for x in range(35)}
        changes = {**sites, **{(x, 68, 0): (3, 4) for x in range(19)}}
        self.assertEqual(spruce.witness(changes, ids), list(sites))
        for wrong in [sites, {**changes, (0, 68, 0): (4, 3)}, {**changes, (1, 10, 0): (3, 4)}]:
            with self.assertRaises(ValueError):
                spruce.witness(wrong, ids)

    def test_survivor_overlap_is_by_position_not_only_total(self):
        dark, bright = [dict(state="air", saved_raw=v, marked=False) for v in (12, 13)]
        brown = dict(state="brown_mushroom", saved_raw=11, marked=False)
        samples = {name: {0: dark, 1: bright} for name in spruce.order.TRIALS}
        samples.update(aligned={0: brown, 1: bright}, moved={0: dark, 1: brown})
        result = spruce.contrast(samples)
        self.assertEqual(result["single_ticket_dim_air"], 1)
        self.assertEqual(result["outcomes"]["aligned"]["mushrooms_at_dim_air_sites"], 1)
        self.assertEqual(result["outcomes"]["moved"]["mushrooms_elsewhere"], 1)
        samples["moved"].pop(0)
        with self.assertRaisesRegex(ValueError, "Different sampled positions"):
            spruce.contrast(samples)
        samples["02-frozen"][0] = brown
        with self.assertRaisesRegex(ValueError, "Single-ticket"):
            spruce.contrast(samples)


if __name__ == "__main__":
    unittest.main()
