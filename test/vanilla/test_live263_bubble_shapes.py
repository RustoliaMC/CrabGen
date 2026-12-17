"""Java-free protocol controls for the one-column shape replay."""

from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest

import live263_bubble_shapes as shapes


IDS = {"minecraft:" + name: number for number, name in enumerate(
    ("stone", "water", "magma_block", "ice", "gravel", "sand", "air", "snow", "bubble_column[drag=true]")
)}


def predict(label):
    grid = shapes.synthetic(label, IDS)
    data = shapes.prepare(grid)
    changed, requests = shapes.expected(grid, data)
    return data, changed, requests


class BubbleShapeTests(unittest.TestCase):
    def test_falling_receivers_and_caps(self):
        for name in ("gravel", "sand"):
            data, changes, requests = predict(name)
            self.assertEqual(data["marks"], [[-1, 2184], [-1, 2216], [-1, 2200], [-1, 2184], [-1, 2216]])
            self.assertEqual(changes, [(-8, y, -8) for y in (-8, -7, -6)])
            falling = [(i, r) for i, r in enumerate(requests) if r[1] == f"minecraft:{name}"]
            self.assertEqual([i for i, _ in falling], [1, 2, 3, 4, 8])
            self.assertEqual([r[2:5] for _, r in falling],
                             [(-9, -7, -8), (-7, -7, -8), (-8, -7, -9), (-8, -7, -7), (-8, -5, -8)])
            self.assertTrue(all(r[0] == 0 and r[5:] == (2, 0) for _, r in falling))
            self.assertEqual(len(requests), 37)

    def test_repeat_checks_over_dragging_and_magma(self):
        for label in ("air", "stone", "ice"):
            _, _, requests = predict(label)
            self.assertEqual(len(requests), 32)
            for visit, y in enumerate((-6, -7, -8, -6), 1):
                group = [r[1:] for r in requests if r[0] == visit]
                expected = [(shapes.WATER, -8, y, -8, 5, 0)] * 6
                expected.insert(5, (shapes.BUBBLE, -8, y, -8, 5, 0))
                self.assertEqual(group, expected)

    def test_mixed_single_and_pending_duplicate(self):
        _, changes, requests = predict("single")
        self.assertEqual(changes, [shapes.BASE_POS])
        self.assertEqual(requests[:3], [(0, "minecraft:gravel", -9, -8, -8, 2, 0),
                                        (0, "minecraft:sand", -7, -8, -8, 2, 0),
                                        (0, "minecraft:sand", -8, -7, -8, 2, 0)])
        data, _, requests = predict("pending")
        self.assertEqual(data["blocks"], [dict(id="minecraft:gravel", x=-8, y=-5, z=-8, delay=11, priority=0)])
        self.assertEqual(requests[8], (0, "minecraft:gravel", -8, -5, -8, 2, 0))

    def test_wrong_callback_order_or_missing_changes_fail(self):
        grid = shapes.synthetic("sand", IDS)
        data, changes, requests = predict("sand")
        trace = SimpleNamespace(changes=[[0, *p] for p in changes],
                                attempts=[[i, False, True, tick] for i, *tick in requests])
        shapes.validate(grid, data, trace)
        trace.attempts[1], trace.attempts[2] = trace.attempts[2], trace.attempts[1]
        with self.assertRaisesRegex(ValueError, "request"):
            shapes.validate(grid, data, trace)
        trace.changes.pop()
        with self.assertRaisesRegex(ValueError, "growth"):
            shapes.validate(grid, data, trace)

    def test_negative_snow_control_never_publishes(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "snow.tsv"
            end = "1\tdestroy\t-8\t-5\t-8\ttrue\n"
            path.write_text(end)
            shapes.check_rejected(path)
            for text in ("", "resolved\n", "1\tblock_ticks\t-8\t-5\t-8\n" + end, end + "resolved\n"):
                path.write_text(text)
                with self.assertRaises(ValueError):
                    shapes.check_rejected(path)


if __name__ == "__main__":
    unittest.main()
