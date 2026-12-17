"""Format tests for the Java 26.3 reference. These do not require a server JAR."""

import io
from pathlib import Path
import struct
import tempfile
import unittest

from live263 import unpack
from live263_check import VOLUME, dictionary, entry, header, requests


def source(data):
    stream = io.BytesIO(data)
    stream.name = "fixture.bin"
    return stream


class LiveTerrainTest(unittest.TestCase):
    def test_isolated_release_and_framing(self):
        with self.assertRaisesRegex(ValueError, "pinned vanilla 26.3"):
            unpack(b"unexpected", Path("."))
        data = struct.pack(">8sii", b"CG263TER", 5023, 1)
        header(source(data), 1)
        with self.assertRaisesRegex(ValueError, "Wrong 26.3 header"):
            header(source(data), 2)
        with self.assertRaisesRegex(ValueError, "Wrong 26.3 header"):
            header(source(data.replace(b"263", b"264")), 1)
        with self.assertRaisesRegex(ValueError, "Truncated"):
            header(source(data[:-1]), 1)

    def test_disjoint_scales_and_order(self):
        self.assertEqual(requests("negative"), [(0, -1, -1)])
        self.assertEqual(requests("pilot"), [(12345, 1024, 1024)])
        self.assertEqual(requests("square")[31:33], [(12345, 1039, 1008), (12345, 1008, 1009)])
        self.assertEqual(requests("square")[-1], (12345, 1039, 1039))
        self.assertEqual(len(set(requests("zero"))), 1024)

    @staticmethod
    def read(flags, pending):
        request = (7, 2, -4)
        prefix = struct.pack(">qii", *request) + bytes(2 * VOLUME + 3072)
        raw = prefix + flags + bytes(1024) + pending
        return entry(source(raw), source(bytes(2 * VOLUME)), source(bytes(2048)), request)

    def test_mark_projection_preserves_order_and_duplicates(self):
        flags = bytearray(VOLUME)
        flags[4096 + 3 + 16 * 1 + 256 * 2] = 1
        flags[4096 + 6 + 16 * 4 + 256 * 5] = 1
        offsets = struct.pack(">HHH", 0x456, 0x123, 0x456)
        pending = struct.pack(">II", 0, 3) + offsets + bytes(22 * 4)
        *_, maps, ordered = self.read(flags, pending)
        self.assertEqual(maps.shape, (6, 256))
        self.assertEqual(ordered, [b"", offsets] + [b""] * 22)
        with self.assertRaisesRegex(ValueError, "flag projection"):
            self.read(bytes(VOLUME), pending)

    def test_bounded_offsets(self):
        with self.assertRaisesRegex(ValueError, "oversized"):
            self.read(bytes(VOLUME), struct.pack(">I", 0xffff_ffff))
        with self.assertRaisesRegex(ValueError, "invalid packed"):
            self.read(bytes(VOLUME), struct.pack(">IH", 1, 4096))
        with self.assertRaisesRegex(ValueError, "Truncated"):
            self.read(bytes(VOLUME), struct.pack(">IH", 3, 0))

    def test_dense_dictionary(self):
        with tempfile.TemporaryDirectory() as temp:
            path = Path(temp) / "table.tsv"
            path.write_text("0\tfirst\n1\tsecond\n", encoding="ascii")
            self.assertEqual(dictionary(path, 2), [("first",), ("second",)])
            path.write_text("0\tfirst\n2\tsecond\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "Bad row"):
                dictionary(path, 2)
            path.write_text("0\tfirst\n1\tfirst\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "Invalid table"):
                dictionary(path, 2)
