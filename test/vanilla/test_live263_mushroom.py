"""Pure Python controls for the 26.3 mushroom probe."""

import base64
import unittest
from copy import deepcopy

from live263_mushroom import FACES, SOURCE, TARGET, brightness, event, validate_attempt, validate_site


class MushroomTests(unittest.TestCase):
    def setUp(self):
        self.ids = {"minecraft:air": 0, "minecraft:brown_mushroom": 1, "minecraft:packed_ice": 2,
                    "minecraft:ice": 3, "minecraft:podzol": 4}

    def test_saved_nibbles_use_maximum_not_sum(self):
        def layer(value):
            return base64.b64encode(bytes([value]) * 2048).decode("ascii")

        sample = dict(x=-1, y=65, z=0, light=dict(sky=layer(0x53), block=layer(0x4C)))
        self.assertEqual(brightness(sample), 5)
        sample["x"] = -2
        self.assertEqual(brightness(sample), 12)
        sample["light"]["block"] = ""
        with self.assertRaisesRegex(ValueError, "Invalid light"):
            brightness(sample)

    def test_eager_shape_failure_still_visits_all_six_neighbors(self):
        site = dict(x=0, y=0, z=0, neighbors=[0, 0, 0, 0, 2, 0], mushroom=1)
        checks = [event("state", (0, -1, 0), 2), event("raw", (0, 0, 0), 13)]
        trace = [event("state", pos, value) for pos, value in zip(FACES, site["neighbors"])]
        trace[1:1] = checks
        row = dict(mode="sky", support=2, brightness=13, placed=False,
                   shape=0, placement=checks, updates=trace)
        validate_site(row, site, 2, 13, self.ids)
        row["updates"].pop()
        with self.assertRaisesRegex(ValueError, "Inconsistent"):
            validate_site(row, site, 2, 13, self.ids)

    def test_attempt_rejects_lost_marks_changed_seed_or_unexpected_write(self):
        x, y, z = TARGET
        data = dict(cells=[[*TARGET, 0], [x, y - 1, z, 2], [*SOURCE, 2],
                           [x + 1, y, z, 0], [x + 1, y - 1, z, 0]])
        events = [event("height", SOURCE, 63), event("biome", SOURCE, 0)]
        events += [event("state", (x + 1, y, z), 0), event("state", (x + 1, y - 1, z), 0),
                   event("raw", (x + 1, y, z), 0)] * 55
        events.extend([event("state", SOURCE, 2)] * 36)
        events.extend([event("state", TARGET, 0), event("state", (x, y - 1, z), 2),
                       event("raw", TARGET, 0), event("set", TARGET, 1), event("mark", TARGET, 2)])
        events.extend([event("state", SOURCE, 2)] * 4)
        sample = dict(mode="west", step=9, index=76, seed=-5742252937782009463, initial=15,
                      pending=15, visible=0, biome="minecraft:deep_frozen_ocean", placed=True,
                      events=events)
        validate_attempt(sample, "west", 0, data, self.ids)
        for fault in ("mark", "seed", "write"):
            changed = deepcopy(sample)
            if fault == "mark":
                changed["events"].pop(-5)
            elif fault == "seed":
                changed["seed"] += 1
            else:
                changed["events"].append(event("set", TARGET, 1))
            with self.assertRaises(ValueError):
                validate_attempt(changed, "west", 0, data, self.ids)


if __name__ == "__main__":
    unittest.main()
