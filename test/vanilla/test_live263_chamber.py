"""Synthetic chamber observations without a server, captures or registry files."""

import json
from pathlib import Path
import unittest
from unittest.mock import patch

import nbtlib as nbt

import live263_chamber as chamber


class PairTests(unittest.TestCase):
    def test_both_orders_and_conflicting_gravel(self):
        ranks = {p: i for i, p in enumerate(chamber.order.CHAMBER.witnesses)}
        before = dict(disk="sand", gravel="ordered_eight", rocks="diorite", lapis="lapis_ore")
        after = dict(disk="dirt", gravel="absent", rocks="granite", lapis="deepslate_lapis_ore")
        for positions, expected in [(ranks, before), ({p: 5 - i for p, i in ranks.items()}, after)]:
            pairs = chamber.pair_results(positions, expected)
            self.assertTrue(all(item["matched"] for item in pairs.values()))
        self.assertFalse(chamber.pair_results(ranks, dict(before, gravel="absent"))["disk"]["matched"])
        ranks[chamber.TARGET] -= 1
        with self.assertRaisesRegex(ValueError, "Ambiguous"):
            chamber.pair_results(ranks, before)


def plan():
    return dict(version="26.3", data_version=5023, sha256=chamber.JAVA_26_3.server,
                seed=12345, structures=True, preset="normal", difficulty="easy", dimension="overworld",
                center=[16360, 16472], side=16, area=[[1022, 1022], [1029, 1029]],
                trials=["01-frozen", "02-normal", "03-frozen"])


def run():
    return dict(frozen=True, before=5, after=5, elapsed_ticks=0,
                batches=[dict(chunks=[1022, 1029, 1022, 1029], gametime=5)])


def tick(p):
    return dict(i=nbt.String("minecraft:gravel"), **dict(zip("xyztp", map(nbt.Int, (*p, 2, 0)))))


def chunk(pos):
    x, z = pos
    structures = {"References": {chamber.CHAMBER: nbt.LongArray([4419521348606])}, "starts": {}}
    if pos == chamber.TARGET:
        structures["starts"][chamber.CHAMBER] = dict(id=chamber.CHAMBER, ChunkX=x, ChunkZ=z,
                                                     Children=[{}])
    return dict(DataVersion=5023, Status="minecraft:full", xPos=x, yPos=-4, zPos=z,
                InhabitedTime=0, LastUpdate=5, structures=structures, PostProcessing=[[] for _ in range(24)],
                block_ticks=[tick(p) for p in chamber.SITES["caps"] if chamber.owner(p) == pos],
                fluid_ticks=[], sections=[dict(Y=y, block_states=dict(palette=["minecraft:stone"]),
                                              biomes=dict(palette=["minecraft:plains"]))
                                         for y in range(-4, 20)])


class ControlInputs(unittest.TestCase):
    def test_controller_pin_and_active_ring(self):
        def read(**overrides):
            data = json.dumps(plan() | overrides)
            with patch.object(chamber, "limited_read", return_value=data):
                return chamber.plan_for(Path("study"))

        self.assertEqual(read(), plan())
        self.assertFalse(read(structures=False)["structures"])
        read(center=[16384, 16384], side=512, area=[[1008, 1039], [1008, 1039]])
        for bad in [dict(version="26.4"), dict(sha256="0"*64), dict(data_version=0),
                    dict(structures=1), dict(seed=0), dict(side=0), dict(preset="flat"),
                    dict(area=[[1021, 1022], [1029, 1029]]), dict(trials=["../01-frozen"]),
                    dict(trials=["01-frozen", "01-frozen"]),
                    dict(center=[16344, 16472], area=[[1021, 1021], [1029, 1029]])]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                read(**bad)

    def test_folder_alias_and_frozen_selection(self):
        root = Path("study")
        expected = [(root / f"{i:02d}-frozen").resolve() for i in (1, 3)]
        with patch.object(chamber, "plan_for", return_value=plan()):
            self.assertEqual(chamber.runs([root], []), expected)
            self.assertEqual(chamber.runs([], [expected[0] / "world", expected[1]]), expected)
            with self.assertRaises(ValueError):
                chamber.runs([root], [expected[0] / "world"])
        with self.assertRaises(ValueError):
            chamber.runs([], [])

    def test_frozen_clock_and_complete_requested_batches(self):
        self.assertEqual(chamber.clock(plan(), "01-frozen", run()), 5)
        for bad in [dict(frozen=False), dict(elapsed_ticks=1), dict(after=7), dict(batches=[]),
                    dict(batches=run()["batches"] * 2),
                    dict(batches=[dict(chunks=[1022, 1029, 1022, 1030], gametime=5)]),
                    dict(batches=[dict(chunks=[1022, 1029, 1022, 1029], gametime=4)])]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                chamber.clock(plan(), "01-frozen", run() | bad)
        for name in ("02-normal", "04-frozen"):
            with self.assertRaises(ValueError):
                chamber.clock(plan(), name, run())

    def test_owner_metadata_and_chamber_identity(self):
        pos = chamber.TARGET
        for bad in [dict(Status="minecraft:terrain"), dict(zPos=1028), dict(yPos=0),
                    dict(DataVersion=5000), dict(LastUpdate=4), dict(InhabitedTime=1),
                    {"rustolia:terrain": "trial_chambers"}]:
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                chamber.validate(chunk(pos) | bad, pos, 5, True)
        root = chunk(pos)
        root["structures"]["starts"][chamber.CHAMBER]["ChunkX"] += 1
        with self.assertRaisesRegex(ValueError, "start"):
            chamber.validate(root, pos, 5, True)
        root = chunk(pos)
        root["structures"]["References"][chamber.CHAMBER] = nbt.LongArray([4419521348607])
        with self.assertRaisesRegex(ValueError, "reference"):
            chamber.validate(root, pos, 5, True)
        with self.assertRaisesRegex(ValueError, "disabled"):
            chamber.validate(root, pos, 5, False)
        root["structures"] = {"starts": {}, "References": {}}
        chamber.validate(root, pos, 5, False)

    def test_duplicate_foreign_wrong_width_or_invalid_priority_tick(self):
        pos = chamber.TARGET
        for bad in [{}, {"z": nbt.Int(16480)}, {"t": nbt.Short(2)}, {"p": nbt.Int(4)}]:
            root = chunk(pos)
            root["block_ticks"].append(root["block_ticks"][0] | bad)
            with self.assertRaises(ValueError):
                chamber.validate(root, pos, 5, True)


TABLES = ({"minecraft:stone": 0, "minecraft:gravel": 1}, {"minecraft:plains": 0},
          {0: "minecraft:stone", 1: "minecraft:gravel"})


class ChamberObservations(unittest.TestCase):
    def test_cross_owner_section_indices_and_real_palette_reads(self):
        self.assertEqual(chamber.OWNERS, [(1023, 1028), (1021, 1029), (1022, 1029), (1022, 1030)])
        self.assertEqual(len(chamber.POINTS), 34)
        self.assertEqual(len(chamber.SITES["disk"]), 13)
        self.assertEqual(chamber.index((1021, 1029), (16351, -4, 16478)), 60*256 + 239)
        self.assertEqual(chamber.index((1022, 1029), (16352, -3, 16479)), 61*256 + 240)
        with self.assertRaises(ValueError):
            chamber.index((1021, 1029), (16352, -3, 16479))
        pos = 1022, 1030
        root = chunk(pos)
        words = nbt.LongArray([0] * 256)
        words[0] = 1 << (14 * 4)  # X=14, Z=0, local Y=0 in section 3.
        root["sections"][7]["block_states"] = dict(palette=list(TABLES[0]), data=words)
        root["block_ticks"].insert(0, tick((16364, 49, 16481)))
        states, events = chamber.observation(root, pos, 5, True, TABLES)
        self.assertEqual([p for p, s in states.items() if s == "minecraft:gravel"], [(16366, 48, 16480)])
        self.assertEqual(events["block_ticks"]["total"], 4)
        self.assertEqual([r[0] for r in events["block_ticks"]["witnesses"]], [1, 2, 3])
        root["PostProcessing"][7].append(nbt.Short(14))
        with self.assertRaisesRegex(ValueError, "Pending"):
            chamber.observation(root, pos, 5, True, TABLES)

    def setUp(self):
        self.states = {}
        self.events = {}
        for pos in chamber.OWNERS:
            _, self.events[pos] = chamber.observation(chunk(pos), pos, 5, True, TABLES)
        for group, name in dict(rocks="diorite", caps="gravel", above="water[level=0]",
                                disk="sand", lapis="lapis_ore").items():
            self.paint(group, name)

    def paint(self, group, name):
        for p in chamber.SITES[group]:
            self.states[p] = "minecraft:" + name

    def report(self, structures=True):
        return chamber.signatures(self.states, self.events, structures)

    def test_each_overlap_can_change_independently(self):
        self.assertTrue(self.report()["known"])
        self.paint("rocks", "granite")
        self.assertTrue(self.report()["known"])
        self.paint("lapis", "deepslate_lapis_ore")
        self.assertTrue(self.report()["known"])
        self.paint("disk", "dirt")
        self.assertFalse(self.report()["known"])
        for events in self.events.values():
            events["block_ticks"]["witnesses"] = []
        self.assertTrue(self.report()["known"])
        self.assertEqual(self.report()["gravel"], "absent")
        self.assertFalse(self.report(False)["known"])
        for p, name in zip(chamber.SITES["lapis"], ("air", "air", "granite"), strict=True):
            self.states[p] = "minecraft:" + name
        self.assertTrue(self.report(False)["known"])
        self.assertFalse(self.report()["known"])

    def test_changed_clock_priority_order_or_fluid_is_not_a_matching_queue(self):
        ticks = self.events[chamber.TARGET]["block_ticks"]["witnesses"]
        ticks.reverse()
        self.assertFalse(self.report()["known"])
        ticks.reverse()
        for index in (-1, -2):
            ticks[0][index] += 1
            self.assertFalse(self.report()["known"])
            ticks[0][index] -= 1
        self.events[chamber.TARGET]["fluid_ticks"]["witnesses"] = [[0, "minecraft:water", 16365, 50,
                                                                   16478, 5, 0]]
        self.assertFalse(self.report()["known"])

    def test_partial_states_and_missing_owner_are_distinct(self):
        self.states[chamber.SITES["above"][0]] = "minecraft:water[level=1]"
        self.assertEqual(self.report()["above"], "other")
        self.assertFalse(self.report()["known"])
        del self.events[chamber.TARGET]
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.report()


if __name__ == "__main__":
    unittest.main()
