"""Java-free controls for the 26.3 support and lava fixture protocol."""

from collections import Counter
from pathlib import Path
import tempfile
import unittest

import live263_supports as ref


def mock_ids():
    names = {"minecraft:stone", "minecraft:air", ref.FLOWING, ref.FALLING}
    for scene in ref.scenes().values():
        names.update(scene.states.values())
    return {name: i for i, name in enumerate(sorted(names))}


class SupportsTests(unittest.TestCase):
    def test_six_attachments_and_two_fluid_sentinels_per_support(self):
        names = list(ref.supports())
        self.assertEqual(len(names), 30)
        self.assertEqual(len(set(names)), len(names))
        self.assertEqual(sum("_ore" in name for name in names), 20)
        for prefix in ("", "deepslate_"):
            for flag in ("true", "false"):
                self.assertIn(f"minecraft:{prefix}redstone_ore[lit={flag}]", names)
        ground, lava = ref.scenes().values()
        for i, name in enumerate(names):
            position, water, *lichen = ground.visits[8 * i:8 * (i + 1)]
            self.assertEqual(ground.states[position], name)
            self.assertEqual(ground.states[water], ref.WATER)
            self.assertEqual(lava.states[position], ref.LAVA)
            for p, face in zip(lichen, ref.FACES, strict=True):
                self.assertEqual(ref.shift(position, face), p)
                self.assertEqual(ground.states[p], ref.wet(tuple(-v for v in face)))
                self.assertEqual(ground.states[ref.shift(water, face)], name)
                self.assertEqual(lava.states[p], name)
        ids = mock_ids()
        before, after = ground.grids(ids)
        self.assertEqual(len(ref.input_record(before)["marks"]), 240)
        self.assertEqual(len(after.root["fluid_ticks"]), 180)
        self.assertEqual(len(ref.input_record(lava.grids(ids)[0])["marks"]), 48)

    def test_lava_pair_order_and_no_attempts(self):
        lava = ref.scenes()["lava"]
        for i, face in enumerate(ref.FACES):
            a, b, c = lava.visits[30 + i * 3:33 + i * 3]
            self.assertEqual((ref.shift(a, face), a), (b, c))
        result = dict(reads=[[i, *ref.shift(pos, face)]
                             for i, pos in enumerate(lava.visits) for face in ref.SPREAD],
                      resolved=True, writes=[], attempts=[], block_ticks=[], fluid_ticks=[],
                      final_block_ticks=[], final_fluid_ticks=[])
        ref.validate_lava(lava, result)
        with self.assertRaisesRegex(ValueError, "Unexpected lava effect"):
            ref.validate_lava(lava, dict(result, attempts=[1]))
        result["reads"][0], result["reads"][1] = result["reads"][1], result["reads"][0]
        with self.assertRaisesRegex(ValueError, "read order"):
            ref.validate_lava(lava, result)

    def test_lava_controls_distinguish_missing_from_open(self):
        cases = list(ref.controls())
        self.assertEqual(Counter(c.reason for c in cases), {"open": 20, "missing": 5, "flowing": 2})
        self.assertEqual(len({c.label for c in cases}), len(cases))
        ids = mock_ids()
        for control in cases:
            data, _ = control.record(ids)
            cells = {tuple(row[:3]): row[3] for row in data["cells"]}
            self.assertEqual(cells[ref.CENTER], ids[control.center])
            if control.direction is not None:
                pos = ref.shift(ref.CENTER, ref.SPREAD[control.direction])
                if control.reason == "missing":
                    self.assertNotIn(pos, cells)
                else:
                    self.assertEqual(cells[pos], ids[control.neighbor])

    def test_first_open_face_and_trace_integrity(self):
        ids = mock_ids()
        case = next(c for c in ref.controls() if c.label == "air-east")
        data, rows = case.record(ids)
        section, packed = data["marks"][0]
        stone = ids["minecraft:stone"]
        records = [f"1\tmark\t-8\t-60\t-8\t{ids[ref.LAVA]}\t{section}\t{packed}",
                   f"1\tread\t-8\t-61\t-8\t{stone}", f"1\tread\t-8\t-60\t-9\t{stone}",
                   f"1\tread\t-7\t-60\t-8\t{ids['minecraft:air']}"]
        with tempfile.TemporaryDirectory() as folder:
            trace = Path(folder) / "case.tsv"

            def validate(lines):
                trace.write_text("\n".join(lines), encoding="utf-8")
                return ref.validate_control(case, data, rows, trace)

            result = validate([*records, "open"])
            self.assertFalse(result["resolved"])
            self.assertEqual(result["reads"][-1], (-7, -60, -8))
            for bad in (records, [*records, "resolved"], [*records[:-1], "open"],
                        [*records, records[-1], "open"], [*records, "write", "open"]):
                with self.assertRaises(ValueError):
                    validate(bad)


if __name__ == "__main__":
    unittest.main()
