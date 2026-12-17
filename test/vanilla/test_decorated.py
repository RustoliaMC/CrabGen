"""The stock witness must preserve all original data except the chosen counter."""
from collections import Counter
from pathlib import Path
import tempfile
import unittest

from nbtlib import Long

import compare
from check_decorated import DIM, check_log, circle_targets, compare_entities, compare_residents, counter, planned_area, stage_at, witness
from vanilla import DIMENSIONS, SHA256
from check_dependencies import footprint, inventory
from test_roundtrip import terrain, write_slot


class DecoratedTests(unittest.TestCase):
    def test_direct_footprint(self):
        slots = dict(footprint((-97, 5)))
        self.assertEqual(len(slots), 529)
        self.assertEqual(Counter(slots.values()), Counter(full=1, initialize_light=8,
                         terrain=16, noise_biomes=24, structure_starts=480))
        for (x, z), stage in slots.items():
            self.assertEqual(stage_at(max(abs(x + 97), abs(z - 5))), "minecraft:" + stage)
        self.assertIsNone(stage_at(12))
        with tempfile.TemporaryDirectory() as tmp:
            folder = write_slot(Path(tmp), "region", terrain()).parent
            self.assertEqual(inventory(folder), {(-1, -1)})

    def test_circle_selects_only_positive_area_intersections(self):
        plan = dict(area=[[-4, 3], [-4, 3]], side=128, center=[0, 0])
        target = circle_targets(plan)
        self.assertEqual(len(target), 60)
        self.assertNotIn((-4, -4), target)
        self.assertIn((-4, -3), target)
        # A corner at three and four chunks is tangent to a radius of five.
        plan.update(area=[[-5, 4], [-5, 4]], side=160)
        self.assertNotIn((3, 4), circle_targets(plan))
        plan.update(area=[[-1, -1], [-1, -1]], side=1, center=[-1, -1])
        self.assertEqual(circle_targets(plan), {(-1, -1)})

    def test_negative_chunk_witness_preserves_original(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            raw = terrain()
            raw["InhabitedTime"] = Long(0)
            path = write_slot(base, "region", raw)
            # Chunk (-1, -1) is the only member of this region when the
            # 32-chunk square starts at -1 and extends through 30.
            target = base / "copy" / path.name
            target.parent.mkdir()
            target.write_bytes(witness(path, [[-1, 30]] * 2))
            before = compare.read(base / DIM / "region", -1, -1)
            after = compare.read(target.parent, -1, -1)
            self.assertEqual(before.pop("InhabitedTime"), 0)
            self.assertEqual(after.pop("InhabitedTime"), 987654321)
            self.assertEqual(compare.canonical(before), compare.canonical(after))

    def test_witness_reads_only_the_requested_dimension(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            raw = terrain()
            raw["InhabitedTime"] = Long(0)
            path = write_slot(base, "region", raw)
            target = base / DIMENSIONS["end"].directory / "region" / path.name
            target.parent.mkdir(parents=True)
            path.rename(target)
            copy = base / "copy" / target.name
            copy.parent.mkdir()
            copy.write_bytes(witness(target, [[-1, -1]] * 2))
            self.assertEqual(compare.read(target.parent, -1, -1)["InhabitedTime"], 0)
            self.assertEqual(compare.read(copy.parent, -1, -1)["InhabitedTime"], 987654321)

    def test_witness_preserves_support_outside_requested_square(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            raw = terrain()
            raw["InhabitedTime"] = Long(0)
            path = write_slot(base, "region", raw)
            target = base / "copy" / path.name
            target.parent.mkdir()
            target.write_bytes(witness(path, [[0, 31]] * 2))
            actual = compare.read(target.parent, -1, -1)
            self.assertEqual(compare.canonical(actual), compare.canonical(raw))

    def test_distinguishes_payload_edits_from_different_positions(self):
        a, b, c = [compare.canonical(dict(x=x, y=12, z=-1)) for x in range(3)]
        totals = Counter()
        compare_entities(totals, [a, b], [c, a])
        self.assertEqual(totals, Counter(generated=2, reference=2, common=1))
        compare_entities(totals, [b], [compare.canonical(dict(x=1, y=12, z=-1, item=0))])
        self.assertEqual(totals["unequal"], 1)
        with self.assertRaises(ValueError):
            compare_entities(totals, [a, a], [])

    def test_residents_preserve_uuid_and_report_ambiguous_or_missing_positions(self):
        def mob(x, uid):
            return compare.canonical(dict(id="pig", Pos=[x, 64., 0.], UUID=uid))

        a, b, c, d = [mob(float(x), x) for x in range(4)]
        totals = Counter()
        compare_residents(totals, [a, b, c], [mob(0., 42), c, c, d])
        self.assertEqual(totals["pig differing UUID"], 1)
        self.assertEqual(totals["pig pairs"], 1)
        self.assertEqual(totals["pig generated only"], 1)
        self.assertEqual(totals["pig reference only"], 1)
        self.assertEqual(totals["pig ambiguous positions"], 1)

    def test_offline_plan_recomputes_both_axes_and_checks_seed(self):
        plan = dict(version="26.4", sha256=SHA256, seed=-7, data_version=5136,
                    side=32, center=[-1, 16], area=[[-2, 0], [0, 1]])
        self.assertEqual(planned_area(plan, -7), [[-2, 0], [0, 1]])
        amplified = plan | dict(preset="amplified")
        self.assertEqual(planned_area(amplified, -7, "amplified"), plan["area"])
        for change in [dict(preset="amplified"), dict(seed=0), dict(area=[[0, 1], [-2, 0]]), dict(sha256="bad"),
                       dict(side=512, area=[[-17, 15], [-15, 16]])]:
            with self.assertRaises(ValueError):
                planned_area(plan | change, -7)

    def test_presets_need_the_overworld_biome_source(self):
        source = dict(type="minecraft:multi_noise", preset="minecraft:overworld")
        generator = dict(type="minecraft:noise", biome_source=source)
        dimension = dict(type="minecraft:overworld", generator=generator)
        settings = dict(dimensions={"minecraft:overworld": dimension})
        for key in ("overworld", "large_biomes", "amplified"):
            generator["settings"] = "minecraft:" + key
            self.assertEqual(compare.overworld_preset(settings),
                             "normal" if key == "overworld" else key)
        source["preset"] = "minecraft:amplified"
        with self.assertRaises(ValueError):
            compare.overworld_preset(settings)
        generator.update(type="minecraft:flat", settings={"layers": []})
        with self.assertRaises(ValueError):
            compare.overworld_preset(settings)

    def test_host_diagnostic_does_not_hide_save_errors(self):
        with tempfile.TemporaryDirectory() as tmp:
            log = Path(tmp) / "log"
            host = "[02:42:53] [ServerMain/ERROR]: Failed to enumerate Processes. Error code: 0"
            log.write_text(host)
            check_log(log)
            for error in ("[Server thread/ERROR]: bad chunk", "failed to read world", "corrupt data"):
                log.write_text(host + "\n" + error)
                with self.assertRaises(ValueError):
                    check_log(log)

    def test_counters_use_actual_width_and_origin(self):
        area = [[5, 6], [-194, -192]]
        self.assertEqual([counter(x, z, area) for z in range(-194, -191) for x in (5, 6)],
                         list(range(987654321, 987654327)))

    def test_distinct_counters_across_four_regions(self):
        self.assertEqual({counter(x, z, [[-16, 15]] * 2) for z in range(-16, 16) for x in range(-16, 16)},
                         set(range(987654321, 987654321 + 1024)))
