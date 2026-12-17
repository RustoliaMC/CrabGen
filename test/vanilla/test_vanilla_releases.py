"""Synthetic controller and stopped-save checks for both pinned Java releases."""
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import nbtlib as nbt

import compare
import prepare_data
from test_roundtrip import terrain, write_settings, write_slot
import vanilla


class ReleaseTrials(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.addCleanup(compare.region.cache_clear)
        self.root = Path(tmp.name)

    def run_mock(self, version, *flags):
        folder = self.root / version
        jar = self.root / f"vanilla{version}server.jar"
        jar.write_bytes(b"synthetic test archive")
        expected = prepare_data.profile(version)
        pin = replace(expected, server=prepare_data.digest(jar.read_bytes()))
        args = ["vanilla.py", "--out", str(folder), "--accept-eula", *flags]
        with patch.object(sys, "argv", args), patch.object(vanilla, "ROOT", self.root), \
                patch.object(vanilla, "profile", return_value=pin) as select, \
                patch.object(vanilla.subprocess, "check_output", return_value="test JVM"), \
                patch.object(vanilla, "trial") as trial:
            vanilla.main()
        select.assert_called_once_with(version)
        plan = json.loads((folder / "plan.json").read_text())
        self.assertEqual((plan["version"], plan["data_version"], plan["sha256"]),
                         (version, pin.data_version, pin.server))
        self.assertEqual(plan["command"][-2], str(jar.resolve()))
        self.assertEqual(trial.call_count, len(plan["trials"]))
        return plan

    def test_default_is_still_26_4_with_structures(self):
        plan = self.run_mock("26.4")
        self.assertTrue(plan["structures"])
        self.assertEqual(plan["trials"], ["01-normal", "02-frozen", "03-frozen", "04-normal"])
        self.assertIn("generate-structures=true", vanilla.server_properties(plan).splitlines())
        self.assertEqual(vanilla.SHA256, prepare_data.profile("26.4").server)

    def test_one_26_3_target_without_structures(self):
        plan = self.run_mock("26.3", "--version", "26.3", "--no-structures",
                             "--difficulty", "normal", "--center", "16392", "16392",
                             "--side", "16", "--modes", "frozen", "frozen")
        self.assertEqual(plan["area"], [[1024, 1024], [1024, 1024]])
        self.assertFalse(plan["structures"])
        self.assertEqual(plan["trials"], ["01-frozen", "02-frozen"])
        self.assertIn("generate-structures=false", vanilla.server_properties(plan).splitlines())
        self.assertIn("difficulty=normal", vanilla.server_properties(plan).splitlines())
        with self.assertRaisesRegex(ValueError, "boolean"):
            vanilla.server_properties({**plan, "structures": "false"})

    def test_wrong_jar_is_rejected_before_java_or_directory_creation(self):
        jar = self.root / "mislabeled.jar"
        jar.write_bytes(b"wrong release")
        output = self.root / "experiment"
        for version in ("26.3", "26.4"):
            args = ["vanilla.py", "--version", version, "--out", str(output),
                    "--jar", str(jar), "--accept-eula"]
            with self.subTest(version=version), patch.object(sys, "argv", args), \
                    patch.object(vanilla.subprocess, "check_output") as launch, \
                    redirect_stderr(io.StringIO()) as stderr, self.assertRaises(SystemExit):
                vanilla.main()
            launch.assert_not_called()
            self.assertIn(f"server JAR for {version}", stderr.getvalue())
            self.assertFalse(output.exists())

    def world(self, name, version="26.3", structures=False):
        folder = self.root / name
        world = folder / "world"
        world.mkdir(parents=True)
        (folder / "run.json").write_text(json.dumps({"frozen": True}))
        write_settings(world)
        release = prepare_data.profile(version)
        level = nbt.load(world / "level.dat")
        level["Data"]["DataVersion"] = nbt.Int(release.data_version)
        level["Data"]["Version"] = nbt.Compound(
            Id=nbt.Int(release.data_version), Name=nbt.String(version))
        level["Data"]["difficulty_settings"] = nbt.Compound(difficulty=nbt.String("normal"))
        level.save()
        settings = nbt.load(world / "data/minecraft/world_gen_settings.dat")
        settings["DataVersion"] = nbt.Int(release.data_version)
        settings["data"]["generate_structures"] = nbt.Byte(structures)
        settings.save()
        sample = terrain()
        sample["DataVersion"] = nbt.Int(release.data_version)
        sample["yPos"] = nbt.Int(-4)
        if version == "26.3":
            sample["Status"] = sample.pop("status")
        return world, sample

    def plan(self, version, *trials, **extra):
        release = prepare_data.profile(version)
        plan = dict(version=version, sha256=release.server, data_version=release.data_version,
                    seed=12345, area=[[-1, -1], [-1, -1]], trials=trials)
        plan.update(extra)
        (self.root / "plan.json").write_text(json.dumps(plan))
        return plan

    def audit(self):
        with redirect_stdout(io.StringIO()):
            return compare.compare(self.root)

    def test_legacy_plan_without_new_fields(self):
        world, sample = self.world("old", "26.4", structures=True)
        write_slot(world, "region", sample)
        self.plan("26.4", "old")
        report = self.audit()
        self.assertEqual(report["blocks_per_save"], 98304)
        self.assertEqual(report["biomes_per_save"], 98304)

    def test_26_3_counts_quarts_and_audits_structure_flag(self):
        for i, name in enumerate(("first", "second")):
            world, sample = self.world(name)
            sample["sections"][0]["biomes"] = nbt.Compound(
                palette=nbt.List[nbt.String](map(nbt.String, ("minecraft:plains", "minecraft:forest"))),
                data=nbt.LongArray([i << 41]))
            write_slot(world, "region", sample)
        self.plan("26.3", "first", "second", structures=False, difficulty="normal")
        report = self.audit()
        self.assertEqual(report["blocks_per_save"], 98304)
        self.assertEqual(report["biomes_per_save"], 1536)
        pair = report["comparisons"]["first vs second"]
        self.assertEqual(pair["blocks"], 0)
        self.assertEqual(pair["biomes"], 1)
        self.assertEqual(pair["coordinates"], {"-1,-1": ["biomes"]})
        self.plan("26.3", "first", "second", structures=True)
        with self.assertRaisesRegex(ValueError, "structures"):
            self.audit()

    def test_wrong_version_or_layout_is_rejected(self):
        world, sample = self.world("wrong")
        sample["status"] = sample.pop("Status")
        write_slot(world, "region", sample)
        plan = self.plan("26.3", "wrong", structures=False)
        with self.assertRaisesRegex(ValueError, "incompatible chunk"):
            self.audit()
        for key, other in (("version", "26.4"), ("data_version", 5136), ("sha256", "bad")):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "pinned"):
                compare.release_for_plan({**plan, key: other})
        self.plan("26.4", "wrong", structures=False)
        with self.assertRaisesRegex(ValueError, "metadata"):
            self.audit()
        with self.assertRaisesRegex(ValueError, "packed palette length"):
            compare.unpack({"palette": ["a", "b"], "data": [0]*64}, 1, {}, count=64)

    def test_optional_store_records_cannot_cross_releases(self):
        for store in ("poi", "entities"):
            world, sample = self.world(store)
            write_slot(world, "region", sample)
            write_slot(world, store, nbt.Compound(
                DataVersion=nbt.Int(5136), Position=nbt.IntArray([-1, -1])))
            self.plan("26.3", store, structures=False)
            with self.subTest(store=store), self.assertRaisesRegex(ValueError, "Incompatible"):
                self.audit()
