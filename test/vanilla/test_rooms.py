"""Tests for the local pilot transcript comparison."""
import io
import struct
import unittest

from nbtlib import Byte, File, Int, Long, String

from check_rooms import collect, entities, number


def chest():
    return File(dict(id=String("minecraft:chest"), x=Int(16128), y=Int(-12),
                     z=Int(16130), LootTable=String("minecraft:chests/simple_dungeon"),
                     LootTableSeed=Long(-987)))


class RoomsTests(unittest.TestCase):
    def test_full_chunk_adds_only_unpacked_flag(self):
        replay, saved = {}, {}
        source = chest()
        collect(replay, [source], 1008, 1008, mines=True, full=False)
        source["keepPacked"] = Byte(0)
        collect(saved, [source], 1008, 1008, mines=True, full=True)
        self.assertEqual(saved, replay)
        self.assertEqual(len(saved), 1)
        source["keepPacked"] = Byte(1)
        with self.assertRaises(ValueError):
            collect({}, [source], 1008, 1008, mines=True, full=True)

    def test_rejects_wrong_owner_and_duplicates(self):
        with self.assertRaises(ValueError):
            collect({}, [chest()], 1009, 1008, mines=True, full=False)
        with self.assertRaises(ValueError):
            collect({}, [chest(), chest()], 1008, 1008, mines=True, full=False)

    def test_reads_nbt_and_checks_cart_payload(self):
        buf = io.BytesIO()
        chest().write(buf)
        payload = buf.getvalue()
        prefix = bytes(2 * (98304 + 6 * 256) + 26 * 4)
        row = prefix + struct.pack(">II", 1, len(payload)) + payload + struct.pack(">I", 1)
        with self.assertRaises(ValueError):
            list(entities(io.BytesIO(row), True))
        self.assertEqual(list(entities(io.BytesIO(row + bytes(20)), True)), [chest()])
        with self.assertRaises(ValueError):
            number(io.BytesIO(bytes(3)))
