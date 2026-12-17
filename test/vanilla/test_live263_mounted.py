"""Synthetic checks for the stock tick recorder. No save, server or JAR required."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import nbtlib as n

import live263_mounted as mounted


class MountedTest(unittest.TestCase):
    def test_owner_layout_and_typed_initial_queues(self):
        root = mounted.terrain(2, 2, 17)
        record = mounted.describe(root)
        self.assertEqual(record, dict(last_update=17, **mounted.expected(0)))
        self.assertEqual([row[0] for row in record["block_ticks"]],
                         ["minecraft:gravel", "minecraft:sand", "minecraft:bubble_column"])
        self.assertEqual([row[1:4] for row in record["fluid_ticks"]],
                         [[40, 65, 40], [40, 65, 39], [40, 64, 40]])
        self.assertEqual(record["cells"]["40 64 40"], "minecraft:stone")
        self.assertEqual(record["cells"]["40 65 40"], "minecraft:bubble_column[drag=true]")
        self.assertTrue(all(len(data) == 37 for data in root["Heightmaps"].values()))
        neighbor = mounted.terrain(3, 2, 17)
        self.assertFalse(neighbor["fluid_ticks"] or neighbor["block_ticks"])
        with self.assertRaises(ValueError):
            mounted.describe(neighbor)

    def test_version_and_tick_schema(self):
        root = mounted.terrain(2, 2, 1)
        for version in (n.Int(5136), n.Long(5023)):
            root["DataVersion"] = version
            with self.assertRaises(ValueError):
                mounted.describe(root)
        root["DataVersion"] = n.Int(5023)
        root["fluid_ticks"][0]["p"] = n.Short(0)
        with self.assertRaises(ValueError):
            mounted.describe(root)
        root["fluid_ticks"][0]["p"] = n.Int(0)
        root["PostProcessing"][8] = n.List([n.Short(0x818)])
        with self.assertRaises(ValueError):
            mounted.describe(root)

    def test_unrelated_edit_and_duplicate_tick(self):
        root = mounted.terrain(2, 2, 1)
        root["sections"][0]["block_states"]["palette"][0] = n.String("minecraft:dirt")
        with self.assertRaises(ValueError):
            mounted.describe(root)
        root = mounted.terrain(2, 2, 1)
        root["fluid_ticks"].append(root["fluid_ticks"][0])
        with self.assertRaises(ValueError):
            mounted.describe(root)

    def test_stock_step_boundaries(self):
        self.assertEqual([r[4] for r in mounted.expected(1)["block_ticks"]], [1, 1, 4])
        self.assertEqual(mounted.expected(2)["block_ticks"],
                         [["minecraft:bubble_column", 40, 65, 40, 3, 0]])
        self.assertEqual(mounted.expected(4)["cells"]["40 65 38"], "minecraft:air")
        step = mounted.expected(5)
        self.assertEqual(step["cells"]["40 65 38"], "minecraft:water[level=1]")
        self.assertEqual(step["cells"]["40 65 40"], "minecraft:water[level=0]")
        self.assertEqual(step["block_ticks"], [])
        self.assertEqual(step["fluid_ticks"], [["minecraft:flowing_water", 40, 65, 38, 5, 0],
                                               ["minecraft:water", 40, 65, 39, 5, 0]])
        self.assertEqual(mounted.expected(6)["fluid_ticks"][0][4], 4)
        self.assertEqual(mounted.expected(10)["fluid_ticks"], [])
        self.assertEqual(mounted.expected(10), mounted.expected(16))

    def test_record_rejects_reordering_wrong_time_and_inconsistent_json(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)
            raw, report = path / "step-00.nbt", path / "step-00.json"
            root = mounted.terrain(2, 2, 17)
            row = dict(step=0, forced_resave=False, **mounted.describe(root))
            report.write_text(json.dumps(row), encoding="utf8")
            with raw.open("wb") as stream:
                root.write(stream)

            def verify(clock):
                return mounted.verify_record(path, "step-00", 0, clock, row)

            self.assertEqual(verify(17), row)
            with self.assertRaises(ValueError):
                verify(18)
            report.write_text(json.dumps(dict(row, forced_resave=0)), encoding="utf8")
            with self.assertRaises(ValueError):
                verify(17)
            report.write_text(json.dumps(row), encoding="utf8")
            root["block_ticks"].reverse()
            with raw.open("wb") as stream:
                root.write(stream)
            with self.assertRaises(ValueError):
                verify(17)

    def test_prepared_metadata_pins(self):
        with tempfile.TemporaryDirectory() as directory:
            folder = Path(directory)
            root = mounted.terrain(2, 2, 1)
            (folder / "prepared.json").write_text(json.dumps(mounted.describe(root)), encoding="utf8")
            root["Heightmaps"]["WORLD_SURFACE"][0] = 0
            with (folder / "prepared.nbt").open("wb") as stream:
                root.write(stream)
            with self.assertRaises(ValueError):
                mounted.verify_record(folder, "prepared", 0, None)
            for key, value in [("version", "26.4"), ("data_version", 5136),
                               ("jar_sha256", "0" * 64), ("seed", 0), ("structures", 0)]:
                summary = dict(**mounted.VERSION, **mounted.PLAN, owner=list(mounted.OWNER),
                               frozen_start=2, observations=[{} for _ in mounted.STEPS])
                summary[key] = value
                (folder / "summary.json").write_text(json.dumps(summary), encoding="utf8")
                with self.assertRaisesRegex(ValueError, "release, server hash or world settings"):
                    mounted.verify(folder)

    def test_jar_and_destination_guards(self):
        with tempfile.TemporaryDirectory() as directory:
            base = Path(directory).resolve()
            folder = base / "mounted-control"
            folder.mkdir()
            fake = folder / "fake.jar"
            fake.write_bytes(b"wrong server")
            with self.assertRaises(ValueError):
                mounted.verify_jar(fake)
            with patch.object(mounted, "RUNS", base), patch.object(mounted, "OUTPUT", folder):
                self.assertEqual(mounted.destination(folder / "new"), folder / "new")
                for bad in (fake, base, folder / "nested" / "run", folder / ".." / "outside"):
                    with self.assertRaises(ValueError):
                        mounted.destination(bad)


if __name__ == "__main__":
    unittest.main()
