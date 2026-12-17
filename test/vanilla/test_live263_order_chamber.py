"""Small synthetic chamber replay controls, without a game, host or reports."""

import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import nbtlib as nbt
import numpy as np

import live263_order_chamber as check

POS = check.CONTROL.target
AIR = "minecraft:air"
PLAINS = "minecraft:plains"
TABLES = ({AIR: 0}, {PLAINS: 0}, {0: AIR})


def column(pos=POS, *, stock=False):
    owner = POS[0] | POS[1] << 32
    starts = nbt.Compound()
    if pos == POS:
        starts[check.CHAMBER] = nbt.Compound(
            id=nbt.String(check.CHAMBER), ChunkX=nbt.Int(pos[0]), ChunkZ=nbt.Int(pos[1]),
            Children=nbt.List[nbt.Compound]([nbt.Compound(length=nbt.Int(2))]))
    structures = nbt.Compound(starts=starts, References=nbt.Compound({check.CHAMBER: nbt.LongArray([owner])}))
    root = dict(DataVersion=5023, xPos=pos[0], zPos=pos[1], yPos=-4, LastUpdate=0, InhabitedTime=0,
                Status="minecraft:full" if stock else "minecraft:biomes",
                structures=structures, block_entities=nbt.List[nbt.Compound](),
                PostProcessing=[[] for _ in range(24)], block_ticks=[], fluid_ticks=[],
                sections=[dict(Y=y, block_states={"palette": [{"id": AIR}]},
                               biomes={"palette": [nbt.String(PLAINS)]}) for y in range(-4, 20)])
    if not stock:
        root["rustolia:terrain"] = "trial_chambers"
    return root


def sources():
    return sorted(check.order.square(POS, 3))


class ChamberTests(unittest.TestCase):
    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.blocks = np.zeros(check.host.BLOCKS, dtype=np.uint32)
        self.biomes = np.zeros(check.host.QUARTS, dtype=np.uint32)

    def test_layout_is_exact(self):
        (self.root / "biomes.tsv").touch()
        for name in check.TRIALS:
            scene = self.root / name
            window = scene / "window"
            window.mkdir(parents=True)
            for x, z in check.CHUNKS:
                (window / f"{x}.{z}.nbt").touch()
            for item in ("order.txt", "columns.bin", "block_ticks.tsv"):
                (scene / item).touch()
        check.layout(self.root)
        extra = self.root / "x-fast"
        extra.mkdir()
        with self.assertRaisesRegex(ValueError, "entries"):
            check.layout(self.root)
        extra.rmdir()
        (window / "1022.1029.nbt").rename(window / "1022.1032.nbt")
        with self.assertRaisesRegex(ValueError, "entries"):
            check.layout(self.root)

    def test_source_order_and_permutation_checked_independently(self):
        scene = self.root / check.TRIALS[0]
        reference = self.root / "evidence" / scene.name
        scene.mkdir()
        reference.mkdir(parents=True)

        def encode(rows):
            return "".join(f"{x} {z}\n" for x, z in rows).encode("ascii")

        points = sources()
        for folder in (scene, reference):
            (folder / "order.txt").write_bytes(encode(points))
        self.assertEqual(check.check_sources(scene, reference.parent)[points[17]], 17)
        (scene / "order.txt").write_bytes(encode(points[::-1]))
        with self.assertRaisesRegex(ValueError, "order"):
            check.check_sources(scene, reference.parent)
        for folder in (scene, reference):
            (folder / "order.txt").write_bytes(encode(points[:-1] + [points[0]]))
        with self.assertRaisesRegex(ValueError, "49 sources"):
            check.check_sources(scene, reference.parent)

    def test_stock_guard_covers_outer_writer(self):
        def read(_, x, z):
            result = column((x, z), stock=True)
            if (x, z) == sources()[-1]:
                result["structures"]["References"]["minecraft:mineshaft"] = nbt.LongArray([0])
            return result

        with patch.object(check.compare, "read", side_effect=read):
            with self.assertRaisesRegex(ValueError, "stock structures"):
                check.check_stock(self.root, check.TRIALS[0])

    def test_preview_binds_binary_and_tick_order(self):
        root = column()
        root["PostProcessing"][0] = [nbt.Short(4), nbt.Short(4)]
        tick = dict(i="minecraft:gravel", x=16365, y=49, z=16478, t=2, p=0)
        root["block_ticks"] = [tick]
        requests = check.host.Requests(first={("minecraft:gravel", 16365, 49, 16478): (2, 0)}, count=2)

        def decode():
            return check.preview(root, POS, TABLES, self.blocks, self.biomes, requests)

        self.assertEqual(len(decode()["posts"]), 2)
        self.assertEqual(root["Status"], "minecraft:biomes")
        self.blocks[13] = 1
        with self.assertRaisesRegex(ValueError, "blocks"):
            decode()
        self.blocks[13] = 0
        self.biomes[27] = 1
        with self.assertRaisesRegex(ValueError, "biomes"):
            decode()
        self.biomes[27] = 0
        tick["t"] = 1
        with self.assertRaisesRegex(ValueError, "queue"):
            decode()
        root["Status"] = "minecraft:full"
        with self.assertRaisesRegex(ValueError, "preview"):
            decode()

    def test_typed_records_and_order_are_separate(self):
        roots = [column(), column(stock=True), column(stock=True)]
        for index, root in enumerate(roots):
            vault = nbt.Compound(id=nbt.String("minecraft:vault"), x=nbt.Int(16361),
                                 y=nbt.Int(-23), z=nbt.Int(16475))
            if index:
                vault["keepPacked"] = nbt.Byte(0)
            root["block_entities"].append(vault)
        roots[-1]["structures"]["starts"][check.CHAMBER]["ChunkX"] = nbt.Long(POS[0])
        rows = {key: dict(posts=[(1, 2), (1, 3)], block_ticks=[], fluid_ticks=[])
                for key in ("host", *check.TRIALS)}
        rows["host"]["posts"].reverse()
        totals, differences = {}, []
        check.collect(POS, roots, rows, totals, differences)
        self.assertEqual(totals["posts"][check.TRIALS[0]]["ordered_matches"], 0)
        row = differences[0]
        self.assertEqual([r["equal"] for r in row["structures"]["per_trial"]], [True, False])
        self.assertEqual(row["block_entities"]["per_trial"][0]["keep_packed_only"], 1)
        self.assertFalse(row["block_entities"]["per_trial"][0]["equal"])
        json.dumps([totals, differences], sort_keys=True)

    def test_complete_scene_compares_both_stops_and_keeps_pair_deltas(self):
        def read(region, x, z):
            root = column((x, z), stock=True)
            if check.TRIALS[1] in region.parts and (x, z) == POS:
                root["block_ticks"].append(dict(i="minecraft:gravel", x=16365, y=49, z=16478, t=2, p=0))
            return root

        (self.root / "block_ticks.tsv").touch()
        ranks = {p: i for i, p in enumerate(sources())}
        columns = [(pos, self.blocks, self.biomes) for pos in check.CHUNKS]
        with patch.object(check.host, "columns", return_value=columns), \
                patch.object(check.window, "owner_file", side_effect=lambda _, p: column(p)), \
                patch.object(check.compare, "read", side_effect=read):
            results, records = check.scene(self.root, self.root, TABLES, set(), {}, ranks)
        first, second = check.TRIALS
        self.assertEqual(results[first]["full"]["chunks"], 25)
        self.assertEqual(results[second]["center"]["block_ticks"]["stock_only"], 1)
        self.assertEqual(results[first]["center"]["block_ticks"]["stock_only"], 0)
        self.assertEqual(records["pairs"]["disk"]["caps"][0]["events"][second]["ticks"][0][-2:], (2, 0))
        self.assertEqual(len(records["pairs"]["lapis"]["cells"]), 3)
        json.dumps([results, records], sort_keys=True)


if __name__ == "__main__":
    unittest.main()
