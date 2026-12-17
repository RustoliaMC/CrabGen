"""Small 26.3 window comparisons without a world, game data or Java."""

import io
import json
from pathlib import Path
import tempfile
import unittest

import nbtlib as nbt
import numpy as np

import live263_window as window
from test_roundtrip import terrain


def sample():
    root = terrain()
    root["Status"] = root.pop("status")
    root["DataVersion"] = nbt.Int(5023)
    root["yPos"] = nbt.Int(-4)
    root["LastUpdate"] = nbt.Long(0)
    root["block_ticks"] = nbt.List[nbt.Compound]()
    root["fluid_ticks"] = nbt.List[nbt.Compound]()
    rows = [nbt.List[nbt.Short]() for _ in range(24)]
    rows[0].extend([nbt.Short(4095), nbt.Short(4095)])
    root["PostProcessing"] = nbt.List[nbt.List](rows)
    return root


class WindowTests(unittest.TestCase):
    def test_coordinates_and_quart_origins(self):
        self.assertEqual(window.positions((0, 0))[0], (-1, -1))
        self.assertEqual(window.positions((0, 0))[-1], (1, 1))
        self.assertEqual(window.block_position((-1, -2), 98303, 16), (-1, 319, -17))
        self.assertEqual(window.block_position((-1, -2), 1535, 4), (-4, 316, -20))

    def test_owner_name_position_and_shape(self):
        tables = ({"minecraft:air": 0}, {"minecraft:plains": 2}, {})
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "-1.-1.nbt"
            nbt.File(sample()).save(path, gzipped=False)
            root = window.owner_file(path.parent, (-1, -1))
            decoded = window.decode(root, (-1, -1), tables)
            self.assertEqual(decoded["blocks"].shape, (98304,))
            self.assertEqual(decoded["biomes"].shape, (1536,))
            self.assertEqual(decoded["posts"], [(-4, 4095, -1, -49, -1)] * 2)
            with self.assertRaisesRegex(ValueError, "coordinates"):
                window.decode(root, (0, 0), tables)
            with path.open("ab") as stream:
                stream.write(b"extra")
            with self.assertRaisesRegex(ValueError, "Trailing"):
                window.owner_file(path.parent, (-1, -1))

    def test_incompatible_records_rejected(self):
        tables = ({"minecraft:air": 0}, {"minecraft:plains": 2}, {})
        for key, value in (("DataVersion", 5136), ("Status", "minecraft:terrain"), ("yPos", 0)):
            root = sample()
            root[key] = value
            with self.assertRaisesRegex(ValueError, "version"):
                window.decode(root, (-1, -1), tables)
        root = sample()
        root["sections"].pop()
        with self.assertRaisesRegex(ValueError, "section"):
            window.decode(root, (-1, -1), tables)
        root = sample()
        root["block_ticks"] = [dict(i="minecraft:gravel", x=0, y=50, z=-1, t=2, p=0)]
        with self.assertRaisesRegex(ValueError, "tick"):
            window.decode(root, (-1, -1), tables)

    def test_four_cell_classes_and_exact_details(self):
        owner = np.array([1, 0, 2, 0])
        stock = [np.array([1, 1, 1, 1]), np.array([1, 1, 2, 2]), np.array([1, 1, 2, 1])]
        out = io.StringIO()
        result = window.compare_cells((-1, -1), "blocks", owner, stock, ["air", "a", "b"], out)
        self.assertEqual(result["counts"], {key: 1 for key in window.CLASSES})
        self.assertEqual(result["per_trial_differences"], [3, 2, 2])
        self.assertEqual(result["stock_pairwise_differences"], [2, 1, 1])
        rows = [json.loads(line) for line in out.getvalue().splitlines()]
        self.assertEqual(len(rows), 3)
        self.assertEqual(rows[0]["position"], [-15, -64, -16])
        self.assertEqual(rows[1]["category"], "observed_variant")
        self.assertEqual(rows[2]["stock"], ["a", "b", "a"])

    def test_queue_order_and_multiplicity(self):
        a = ("minecraft:water", 1, 0, 1, 5, 0)
        b = (*a[:-1], 1)
        out = io.StringIO()
        record = window.compare_events((0, 0), "fluid_ticks", [b, a], [[a, b], [b, a], [a, b]], out)
        self.assertEqual(record["category"], "observed_variant")
        mismatch = record["comparisons"][0]
        self.assertEqual(mismatch["trials"], [0, 2])
        self.assertEqual((mismatch["missing"], mismatch["extra"]), (0, 0))
        self.assertEqual(mismatch["first_difference"]["index"], 0)
        self.assertEqual(json.loads(out.getvalue())["stock"][0], list(a))

        mark = (-1, 0, 0, -16, 0)
        record = window.compare_events((0, 0), "posts", [mark, mark], [[mark], []])
        self.assertEqual(record["category"], "unseen_variant")
        self.assertEqual([v["extra"] for v in record["comparisons"]], [1, 2])

    def test_totals_keep_equal_groups_and_per_reference_counts(self):
        row = {field: window.compare_cells((0, 0), field, np.array([1]), [np.array([0])] * 2, ["a", "b"])
               for field in window.ARRAYS}
        row.update({key: window.compare_events((0, 0), key, [], [[(1,)], [(1,)]]) for key in window.LISTS})
        totals = window.summarize([row, row], 2)
        self.assertEqual(totals["blocks"]["counts"]["stable_difference"], 2)
        self.assertEqual(totals["biomes"]["per_trial_differences"], [2, 2])
        self.assertEqual(totals["posts"]["chunks"], {"stable_difference": 2})
        self.assertEqual(totals["block_ticks"]["per_trial"][1]["missing"], 2)

    def test_duplicate_trial_cannot_stand_in_for_independent_reference(self):
        with self.assertRaisesRegex(ValueError, "distinct"):
            window.audit(None, None, (0, 0), [Path("."), Path(".")])


if __name__ == "__main__":
    unittest.main()
