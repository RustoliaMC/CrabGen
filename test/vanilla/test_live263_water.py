"""Small verifier controls. Does not load a world, a registry or a JVM."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import live263_water as water


def accepted_case(prior=False):
    scene = water.site("prior" if prior else "west")
    source, target = tuple(scene["source"]), tuple(scene["target"])
    cells = {tuple(row[:3]): row[3] for row in scene["cells"]}
    events = [["read", *pos, state] for pos, state in cells.items()]
    for face in water.SPREAD:
        pos = water.add(source, face)
        events.append(["outlet", *pos, cells[pos] == water.AIR])
    cells[target] = water.SHALLOW
    events.extend(water.expected_events(source, target, cells, prior))
    prior_tick = [water.FLOW, *target, 11, -1]
    packed = [prior_tick if prior else [water.FLOW, *target, 5, 0], [water.STILL, *source, 5, 0]]
    return scene, dict(name=scene["name"], accepted=True, events=events, packed=packed, result=water.SHALLOW)


class WaterTest(unittest.TestCase):
    def test_positions(self):
        scenes = list(water.sites())
        self.assertEqual(len({s["name"] for s in scenes}), 13)
        for scene in scenes:
            self.assertEqual(len(scene["cells"]), 12)
        self.assertEqual(water.containing(water.SOURCE), water.CHUNK)
        self.assertEqual(water.containing(scenes[1]["source"]), (-1, -1))
        self.assertEqual(water.index((0, -64, 0)), 0)
        self.assertEqual(water.index((-1, 319, -1)), 98303)
        with self.assertRaises(ValueError):
            water.index((0, 320, 0))

    def test_callbacks_and_deduplication(self):
        for prior in [False, True]:
            scene, trace = accepted_case(prior)
            water.validate_case(scene, trace)
            tick, duplicate = [e for e in trace["events"] if e[0] == "schedule"][1:]
            self.assertEqual(tick[4:], [water.STILL, 5, "neighborChanged", 1])
            self.assertEqual(duplicate[4:], [water.STILL, 5, "updateShape", 0])
            trace["packed"][0][4] = 5 if prior else 11
            with self.assertRaises(ValueError):
                water.validate_case(scene, trace)

    def test_wrong_callbacks(self):
        for kind, index, change in [("write", 5, 276), ("write", 6, 511), ("schedule", 4, water.STILL),
                                    ("shape", 5, 3), ("outlet", 1, 500), ("flow", 4, 1)]:
            with self.subTest(kind=kind, index=index):
                scene, trace = accepted_case()
                next(e for e in trace["events"] if e[0] == kind)[index] = change
                with self.assertRaises(ValueError):
                    water.validate_case(scene, trace)

    def test_second_ring_required(self):
        scene, trace = accepted_case()
        wall = water.add(scene["target"], water.WEST)
        trace["events"].remove(["read", *wall, water.STONE])
        with self.assertRaises(ValueError):
            water.validate_case(scene, trace)

    def test_excluded_geometry_has_no_effects(self):
        scene = water.site("occupied")
        target = scene["target"]
        checks = [["read", *scene["source"], water.WATER], ["read", *target, water.SHALLOW],
                  ["outlet", *target, True], ["read", *target, water.SHALLOW]]
        trace = dict(name="occupied", accepted=False, events=checks,
                     packed=[], result=water.SHALLOW)
        water.validate_case(scene, trace)
        trace["packed"].append([water.FLOW, *target, 5, 0])
        with self.assertRaises(ValueError):
            water.validate_case(scene, trace)

    def test_only_new_ignored_outputs(self):
        with tempfile.TemporaryDirectory() as root:
            base = Path(root).resolve()
            output = base / "water-study"
            output.mkdir()
            with patch.object(water, "BASE", base), patch.object(water, "OUTPUT", output):
                self.assertEqual(water.new_directory(output / "new"), output / "new")
                for invalid in [output, output / ".." / "other", base, base.parent / "outside"]:
                    with self.assertRaises(ValueError):
                        water.new_directory(invalid)


if __name__ == "__main__":
    unittest.main()
