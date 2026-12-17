"""Regression tests for the independent 26.4 copy checker."""
import io
from pathlib import Path
import shutil
import struct
import tempfile
import unittest
import zlib

from nbtlib import Byte, Compound, File, Int, IntArray, List, Long, String

from check_roundtrip import OVERWORLD, SECTOR, VERSION, check_roundtrip, compare_tags, document


def write_slot(world, store, data, *, timestamp=123, position=(-1, -1)):
    """One inline zlib slot in an otherwise empty region file."""
    x, z = position
    path = world / OVERWORLD / store / f"r.{x // 32}.{z // 32}.mca"
    path.parent.mkdir(parents=True, exist_ok=True)
    stream = io.BytesIO()
    File(data).write(stream)
    payload = zlib.compress(stream.getvalue())
    raw = bytearray(SECTOR * 3)
    slot = 4 * (x % 32 + 32 * (z % 32))
    struct.pack_into(">I", raw, slot, 2 * 256 + 1)
    struct.pack_into(">I", raw, SECTOR + slot, timestamp)
    struct.pack_into(">IB", raw, SECTOR * 2, len(payload) + 1, 2)
    raw[SECTOR * 2 + 5:SECTOR * 2 + 5 + len(payload)] = payload
    path.write_bytes(raw)
    return path


def write_settings(world):
    version = Compound(Id=Int(VERSION), Name=String("26.4"))
    File({"Data": Compound(DataVersion=Int(VERSION), Version=version)}).save(
        world / "level.dat", gzipped=True)
    name = String("minecraft:overworld")
    generator = Compound(
        type=String("minecraft:noise"), settings=name,
        biome_source=Compound(type=String("minecraft:multi_noise"), preset=name))
    dimensions = Compound({str(name): Compound(type=name, generator=generator)})
    path = world / "data/minecraft/world_gen_settings.dat"
    path.parent.mkdir(parents=True)
    settings = Compound(seed=Long(12345), generate_structures=Byte(1), dimensions=dimensions)
    File({"data": settings, "DataVersion": Int(VERSION)}).save(path, gzipped=True)


def terrain():
    blocks = Compound(palette=List[String]([String("minecraft:air")]))
    biomes = Compound(palette=List[String]([String("minecraft:plains")]))
    sections = List[Compound]([Compound(Y=Byte(i), block_states=blocks, biomes=biomes)
                               for i in range(-4, 20)])
    return Compound(DataVersion=Int(VERSION), xPos=Int(-1), zPos=Int(-1),
                    status=String("minecraft:full"), sections=sections)


class RoundTripTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.source = Path(temp.name) / "source"
        self.copied = Path(temp.name) / "copied"
        self.source.mkdir()
        write_settings(self.source)
        write_slot(self.source, "region", terrain())
        shutil.copytree(self.source, self.copied)

    def check(self, seed=12345):
        return check_roundtrip(self.source, self.copied, seed, side=1, center=(-1, -1))

    def test_exact_copy_handles_missing_optional_stores_and_reordered_fields(self):
        write_slot(self.copied, "region", dict(reversed(terrain().items())))
        self.assertEqual(self.check(), {"region": 1, "entities": 0, "poi": 0})

    def test_seed_and_metadata(self):
        with self.assertRaisesRegex(ValueError, "seed"):
            self.check(seed=0)
        path = self.copied / "level.dat"
        File({"Data": Compound()}).save(path, gzipped=True)
        with self.assertRaisesRegex(ValueError, "level.dat"):
            self.check()

    def test_preserves_timestamp_and_all_stores(self):
        write_slot(self.copied, "region", terrain(), timestamp=124)
        with self.assertRaisesRegex(ValueError, "timestamp"):
            self.check()
        write_slot(self.copied, "region", terrain())
        entities = Compound(DataVersion=Int(VERSION), Position=IntArray([-1, -1]))
        poi = Compound(DataVersion=Int(VERSION), Sections=Compound())
        for store, value in [("entities", entities), ("poi", poi)]:
            write_slot(self.source, store, value)
            with self.assertRaisesRegex(ValueError, "copy missing"):
                self.check()
            write_slot(self.copied, store, value)
        self.assertEqual(self.check(), {"region": 1, "entities": 1, "poi": 1})
        poi["Other"] = Int(5)
        write_slot(self.copied, "poi", poi)
        with self.assertRaisesRegex(ValueError, "changed fields"):
            self.check()

    def test_rejects_extra_slots_and_regions(self):
        path = write_slot(self.copied, "poi", {}, position=(-2, -1))
        with self.assertRaisesRegex(ValueError, "unexpected slot"):
            self.check()
        path.unlink()
        write_slot(self.copied, "region", terrain(), position=(0, 0))
        with self.assertRaisesRegex(ValueError, "unexpected region file"):
            self.check()

    def test_optional_source_record_outside_selection_is_ignored(self):
        write_slot(self.source, "poi", {}, position=(-2, -1))
        self.assertEqual(self.check()["poi"], 0)

    def test_rejects_overlapping_sectors(self):
        path = write_slot(self.copied, "region", terrain())
        raw = bytearray(path.read_bytes())
        raw[:4] = raw[SECTOR - 4:SECTOR]
        path.write_bytes(raw)
        with self.assertRaisesRegex(ValueError, "invalid sector allocation"):
            self.check()

    def test_rejects_incomplete_source_and_copy(self):
        data = terrain()
        data["status"] = String("minecraft:noise")
        write_slot(self.copied, "region", data)
        with self.assertRaisesRegex(ValueError, "status"):
            self.check()
        write_slot(self.source, "region", data)
        with self.assertRaisesRegex(ValueError, "incomplete terrain"):
            self.check()

    def test_invalid_payloads_and_typed_empty_lists(self):
        duplicate = b"\x0a\0\0" + b"\x01\0\0\x01" * 2 + b"\0"
        for raw in [b"\x0a\0\0", b"\x0a\0\0\0\0", duplicate]:
            with self.assertRaises(ValueError):
                document(zlib.compress(raw), "test")
        with self.assertRaisesRegex(ValueError, "changed"):
            compare_tags(List[Int](), List[Long](), "empty")


if __name__ == "__main__":
    unittest.main()
