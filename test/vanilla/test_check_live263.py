"""Synthetic Java 26.3 client and activation comparisons without game files."""

import struct
import unittest

import numpy as np

from check_live263 import event_diff, light_diff, validate_packet
from live263_packet import Wire, heights, lights, packet, padded, palette


def varint(n):
    parts = bytearray()
    while n > 127:
        parts.append((n & 127) | 128)
        n >>= 7
    parts.append(n)
    return bytes(parts)


def payload():
    header = struct.pack(">iiB", 1024, 1024, 3)
    for map_id in (1, 4, 5):
        header += bytes([map_id, 37]) + bytes(37 * 8)
    section = bytes(4) + bytes([0, 0, 0, 1])
    body = section * 24
    return header + varint(len(body)) + body + bytes(7)


class PacketTests(unittest.TestCase):
    def test_non_spanning_and_signed_storage(self):
        self.assertEqual(padded([-1, 12], 9, 8).tolist(), [511] * 7 + [12])
        self.assertEqual(heights([0] * 37).tolist(), [-64] * 256)
        with self.assertRaisesRegex(ValueError, "Height outside"):
            heights([-1] * 37)
        with self.assertRaisesRegex(ValueError, "array size"):
            padded([1], 9, 8)

    def test_singleton_local_and_direct(self):
        single = Wire(bytes([0]) + varint(6865))
        self.assertEqual(palette(single, 4096, 8, 35723).tolist(), [6865] * 4096)
        local = Wire(bytes([4, 2, 7, 10]) + struct.pack(">Q", 0x1011))
        self.assertEqual(palette(local, 4, 8, 100).tolist(), [10, 10, 7, 10])
        direct = Wire(bytes([16]) + struct.pack(">Q", 0xf0011))
        self.assertEqual(palette(direct, 2, 8, 100).tolist(), [17, 15])
        with self.assertRaisesRegex(ValueError, "Invalid palette index"):
            palette(Wire(bytes([1, 1, 0]) + struct.pack(">Q", 1)), 1, 3, 3)

    def test_strict_framing(self):
        with self.assertRaisesRegex(ValueError, "Truncated"):
            Wire(b"\x80").varint()
        with self.assertRaisesRegex(ValueError, "Unterminated"):
            Wire(b"\x80" * 5).varint()
        with self.assertRaisesRegex(ValueError, "Out-of-range"):
            Wire(varint(2**31)).varint()
        for data in (payload()[:-1], payload() + b"\0"):
            with self.assertRaises(ValueError):
                packet(data, (1024, 1024), 35723, 67)

    def test_masks_and_nibbles(self):
        masks = bytes([1, 1, 0, 0, 1, 2])
        layer = bytes([0x12]) + bytes(2047)
        result = lights(Wire(masks + b"\1" + varint(2048) + layer + b"\0"))
        self.assertEqual(result["BlockLight"][-4], bytes(2048))
        delta = light_diff({-5: bytes(2048)}, result["SkyLight"])
        self.assertEqual((delta["compared"], delta["different"]), (4096, 2))
        with self.assertRaisesRegex(ValueError, "Contradictory"):
            lights(Wire(bytes([1, 1, 0, 1, 1, 0])))

    def test_packet_snapshot(self):
        client = packet(payload(), (1024, 1024), 35723, 67)
        self.assertEqual(client["blocks"].size, 98304)
        self.assertEqual(client["biomes"].size, 1536)
        resident = dict(blocks=np.zeros(98304), biomes=np.ones(1536), heights={})
        validate_packet(client, resident)
        resident["blocks"][0] = 3
        with self.assertRaisesRegex(ValueError, "blocks differ"):
            validate_packet(client, resident)


class EventTests(unittest.TestCase):
    def test_multiplicity_and_order_are_separate(self):
        expected = dict(PostProcessing=[[3, 7, 3]], block_ticks=[], fluid_ticks=[])
        observed = dict(expected, PostProcessing=[[3, 3, 7]])
        result = event_diff(expected, observed)["posts"]
        self.assertFalse(result["ordered_equal"])
        self.assertFalse(result["missing"] or result["extra"])
        observed["PostProcessing"] = [[7, 3]]
        self.assertEqual(event_diff(expected, observed)["posts"]["missing"], [(-4, 3)])

    def test_tick_kind_time_and_priority(self):
        tick = dict(i="minecraft:water", x=1, y=0, z=-1, t=5, p=0)
        expected = dict(PostProcessing=[], block_ticks=[], fluid_ticks=[tick])
        observed = dict(expected, fluid_ticks=[dict(tick, p=-1)])
        delta = event_diff(expected, observed)["fluid_ticks"]
        self.assertEqual(delta["missing"], [("minecraft:water", 1, 0, -1, 5, 0)])
        self.assertEqual(delta["extra"], [("minecraft:water", 1, 0, -1, 5, -1)])
