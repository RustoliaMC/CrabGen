"""The stock witness must preserve all original data except the chosen counter."""
from collections import Counter
from pathlib import Path
import tempfile
import unittest

from nbtlib import Long

import compare
from check_decorated import DIM, compare_entities, counter, witness
from test_roundtrip import terrain, write_slot


class DecoratedTests(unittest.TestCase):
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
            target.write_bytes(witness(base, path, -1))
            before = compare.read(base / DIM / "region", -1, -1)
            after = compare.read(target.parent, -1, -1)
            self.assertEqual(before.pop("InhabitedTime"), 0)
            self.assertEqual(after.pop("InhabitedTime"), 987654321)
            self.assertEqual(compare.canonical(before), compare.canonical(after))

    def test_witness_preserves_support_outside_requested_square(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            raw = terrain()
            raw["InhabitedTime"] = Long(0)
            path = write_slot(base, "region", raw)
            target = base / "copy" / path.name
            target.parent.mkdir()
            target.write_bytes(witness(base, path, 0))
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

    def test_distinct_counters_across_four_regions(self):
        self.assertEqual({counter(x, z, -16) for z in range(-16, 16) for x in range(-16, 16)},
                         set(range(987654321, 987654321 + 1024)))
