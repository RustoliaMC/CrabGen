"""Synthetic controls for wet activation. No Java or game files needed."""

from collections import Counter
from pathlib import Path
import tempfile
import unittest

from live263_activation import unpack_offset
import live263_wet as wet


def grids(scene):
    names = sorted(set(scene.states.values()) | {"minecraft:stone"})
    return scene.grids({name: i for i, name in enumerate(names)})


class WetTests(unittest.TestCase):
    def test_each_pair_orientation_keeps_duplicates_and_pending_delay(self):
        pairs = wet.scenes()["wet"]
        before, after = grids(pairs)
        record = wet.input_record(before)
        visits = [unpack_offset(wet.CHUNK, *item) for item in record["marks"]]
        self.assertEqual(visits, pairs.visits)
        self.assertEqual(len(visits), 36)
        for i in range(12):
            p, q, repeated = visits[3 * i:3 * i + 3]
            self.assertEqual(p, repeated)
            self.assertEqual(q, wet.shift(p, wet.FACES[i % 6]))
            self.assertEqual(pairs.states[p] == wet.WATER, i < 6)
            self.assertIn("waterlogged=true", pairs.states[q])
        ordered = list(dict.fromkeys(pos for pos in visits if pairs.states[pos] != wet.WATER))
        self.assertEqual(len(ordered), 18)
        self.assertEqual(before.root["fluid_ticks"], [wet.water_tick(ordered[0], 10)])
        self.assertEqual(after.root["fluid_ticks"],
                         [wet.water_tick(p, 10 if i == 0 else 5) for i, p in enumerate(ordered)])

    def test_surface_supports_and_counts(self):
        cases = wet.scenes()
        counts = {
            "wet": dict(mark=36, read=360, attempt=12, schedule=144),
            "ground": dict(mark=15, read=111, attempt=3, schedule=18),
            "snow": dict(mark=16, read=144),
        }
        for name, expected in counts.items():
            scene = cases[name]
            before, after = grids(scene)
            for x, y, z, state in wet.input_record(before)["cells"]:
                self.assertEqual(state, after.cell((x, y, z)))
            self.assertEqual(Counter(e for _, e, _ in wet.expected_events(scene)), expected)
        ground = cases["ground"]
        self.assertEqual({ground.states[wet.shift(pos, wet.DOWN)] for pos in ground.visits
                          if ground.states[pos] == wet.WATER},
                         {"minecraft:ice", "minecraft:grass_block[snowy=false]", "minecraft:sandstone"})
        snow = cases["snow"]
        for layer, pos in enumerate(snow.visits[::2], 1):
            self.assertEqual(snow.states[pos], "minecraft:grass_block[snowy=true]")
            self.assertEqual(snow.states[wet.shift(pos, wet.UP)], f"minecraft:snow[layers={layer}]")

    def test_reject_wrong_interleaving_and_unresolved_attempts(self):
        scene = wet.Scene()
        pos = (-8, -25, -8)
        scene.set(pos, wet.WATER)
        scene.mark(pos)
        before, after = grids(scene)
        state = before.cell(pos)
        events = [f"1\tmark\t-8\t-25\t-8\t{state}\t-2\t2168"]
        for x, y, z in [(-8, -26, -8), (-8, -25, -9), (-7, -25, -8),
                        (-8, -25, -7), (-9, -25, -8), (-8, -26, -8), pos]:
            events.append(f"1\tread\t{x}\t{y}\t{z}\t{before.cell((x, y, z))}")
        events += [f"1\tattempt\t-8\t-25\t-8\t{state}\t2",
                   f"1\tread\t-8\t-24\t-8\t{before.cell((-8, -24, -8))}"]
        with tempfile.TemporaryDirectory() as folder:
            trace = Path(folder) / "case.tsv"

            def check(rows):
                trace.write_text("\n".join(rows), encoding="utf-8")
                wet.validate(scene, trace)
                return wet.project(trace, before, after)

            self.assertEqual(check([*events, "resolved"])["writes"], [[0, *pos, state, 2]])
            with self.assertRaisesRegex(ValueError, "Expected"):
                check([*events[:-2], events[-1], events[-2], "resolved"])
            with self.assertRaisesRegex(ValueError, "after packing"):
                check([events[0], "1\tfluid_ticks\t-8\t-25\t-8\tminecraft:water\t5\t0",
                       *events[1:], "resolved"])
            with self.assertRaisesRegex(ValueError, "Unverified replacement"):
                check([*events[:-2], "1\tattempt\t-8\t-25\t-8\t9\t2", events[-1], "resolved"])
            for suffix in ([], ["unresolved"], ["resolved", "resolved"]):
                with self.assertRaises(ValueError):
                    check([*events, *suffix])
            with self.assertRaisesRegex(ValueError, "Truncated"):
                check([*events[:-1], "resolved"])


if __name__ == "__main__":
    unittest.main()
