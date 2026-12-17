"""Synthetic queue and handoff tests. No Java installation or trial data needed."""

from copy import deepcopy
from pathlib import Path
from types import SimpleNamespace
import unittest

import live263_edge as edge


def snapshot(chunk):
    root = dict(xPos=chunk[0], zPos=chunk[1], block_ticks=[], fluid_ticks=[])
    return SimpleNamespace(chunk=chunk, ids={"minecraft:water": 7, "minecraft:bubble_column[drag=true]": 8},
                           root=root, source=SimpleNamespace(time=1, seed=12345))


class EdgeTests(unittest.TestCase):
    def setUp(self):
        self.left = (16591, -1, 16249)
        self.right = (16592, -1, 16249)
        self.initial = {"cells": [[*self.left, 7], [*self.right, 7]]}
        self.east = snapshot(edge.RECEIVER)
        self.source = edge.EdgeReplay(snapshot(edge.SOURCE), self.initial)
        self.source.visit = 69
        self.callback = [69, *self.right, 7, "west", 2, 511]
        self.tick = ["minecraft:water", *self.right, 5, 0]
        self.request = ("minecraft:water", "5", "0", "1", "0")

    def test_receiver_queue_and_overlay_preserve_initial_inputs(self):
        original = deepcopy(self.initial)
        self.source.states[self.left] = 8
        self.source.callbacks.append(self.callback)
        self.source.schedule(self.right, self.request)
        self.source.schedule(self.left, ("minecraft:water", "5", "1", "1", "0"))
        self.source.schedule(self.right, ("minecraft:water", "5", "2", "0", "0"))
        self.assertEqual(self.source.crossings, [0, 2])
        self.assertEqual(self.source.outgoing, [self.tick])
        self.assertEqual(self.source.queue["fluid_ticks"], [["minecraft:water", *self.left, 5, 0]])
        view, data = edge.handoff(self.source, self.east, self.initial)
        receiver = edge.EdgeReplay(view, data)
        self.assertEqual(receiver.states, {self.left: 8, self.right: 7})
        self.assertEqual(receiver.queue["fluid_ticks"], [self.tick])
        receiver.schedule(self.right, ("minecraft:water", "5", "0", "0", "0"))
        self.assertEqual(receiver.queue["fluid_ticks"], [self.tick])
        self.assertEqual(self.east.root["fluid_ticks"], [])
        self.assertEqual(self.initial, original)

    def test_crossing_requires_east_water_and_latest_callback(self):
        for callback in ([], [[69, *self.right, 7, "east", 2, 511]],
                         [[68, *self.right, 7, "west", 2, 511]]):
            self.source.callbacks = callback
            with self.assertRaisesRegex(ValueError, "shape callback"):
                self.source.schedule(self.right, self.request)
        self.source.callbacks = [self.callback]
        with self.assertRaisesRegex(ValueError, "cross-chunk"):
            self.source.schedule(self.right, ("minecraft:gravel", "2", "0", "1", "0"))
        with self.assertRaisesRegex(ValueError, "cross-chunk"):
            self.source.schedule((16592, -1, 16256), self.request)
        with self.assertRaisesRegex(ValueError, "mutation"):
            self.source.change(self.right, ("7", "8", "2"))
        self.assertFalse(self.source.attempts)
        self.assertFalse(self.source.outgoing)

    def test_mismatched_overlap_and_nonempty_start_are_rejected(self):
        stale = {"cells": [[*self.left, 9]]}
        with self.assertRaisesRegex(ValueError, "original"):
            edge.handoff(self.source, self.east, stale)
        self.east.root["fluid_ticks"].append(dict(zip("ixyztp", self.tick)))
        with self.assertRaisesRegex(ValueError, "pending"):
            edge.handoff(self.source, self.east, self.initial)
        with self.assertRaisesRegex(ValueError, "distinct"):
            edge.finals([Path("."), Path(".")], None)

    def test_verified_witness_rejects_wrong_order_and_stale_output(self):
        self.source.outgoing = [["minecraft:water", 16592, y, 16249, 5, 0] for y in (-1, 0, 1)]
        self.source.crossings = [1, 5, 11]
        receiver = edge.EdgeReplay(self.east, self.initial)
        receiver.packed["fluid_ticks"] = list(self.source.outgoing)
        edge.verify_crossings(self.source, receiver)
        receiver.packed["fluid_ticks"].reverse()
        with self.assertRaisesRegex(ValueError, "retain"):
            edge.verify_crossings(self.source, receiver)
        receiver.packed["fluid_ticks"].reverse()
        receiver.states[self.left] = 9
        with self.assertRaisesRegex(ValueError, "final overlap"):
            edge.verify_crossings(self.source, receiver)
        self.source.crossings.reverse()
        with self.assertRaisesRegex(ValueError, "order"):
            edge.verify_crossings(self.source, receiver)


if __name__ == "__main__":
    unittest.main()
