"""Deterministic tree edge controls. No JDK, server, JAR or world is required."""

from copy import deepcopy
from pathlib import Path
import tempfile
import unittest

import live263_tree_edges as edges


def attempts(trace):
    return [row for row in trace["events"] if row[0] in {"block", "fluid"}]


class TreeEdgeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cases = list(edges.scenes())
        cls.traces = [edges.expected(case) for case in cls.cases]
        cls.by_name = {trace["name"]: trace for trace in cls.traces}

    def test_prediction_matches_pinned_stock_trace(self):
        # SHA-256 of the canonical traces.json from the 26.3 JVM, including raw
        # callbacks, duplicate attempts and the ordered, per-chunk proto queues.
        result = edges.summary(self.cases, self.traces)
        self.assertEqual(result["counts"], dict(cases=27, callbacks=388, prior=5,
                                                requests=248, saved_block=38, saved_fluid=38))
        self.assertEqual(result["traces_sha256"],
                         "4b4471cd7ce25d9f082903d01d7d27e4901e45ba867e3d1ff8d34f57a3de342f")

    def test_supports_suppress_only_distance_one_and_never_water(self):
        for distance in range(1, 8):
            for wet in (False, True):
                name = f"{'wet' if wet else 'dry'}_{distance}_logs"
                trace = self.by_name[name]
                pair = [("fluid", "minecraft:water", 5)] if wet else []
                if distance != 1:
                    pair.append(("block", "minecraft:spruce_leaves", 1))
                self.assertEqual([(e[0], e[4], e[5]) for e in attempts(trace)], pair * 6)
                self.assertEqual(sum(e[-1] for e in attempts(trace)), len(pair))
        # A persistent leaf at distance two outside the log also requests a block tick.
        self.assertIn(["block", -2, 64, -1, "minecraft:spruce_leaves", 1, 0, 4, 1],
                      attempts(self.by_name["outside_leaves"]))

    def test_both_sides_and_falling_blocks_in_face_order(self):
        trace = self.by_name["mixed_fringe"]
        reads = [e[1:4] for e in trace["events"] if e[0] == "read"]
        self.assertEqual(reads[::2], [[-1, 64, -1]] * 6)
        self.assertEqual(reads[1::2], [[-1, 64, -2], [-1, 64, 0], [-1, 63, -1],
                                      [-1, 65, -1], [-2, 64, -1], [0, 64, -1]])
        self.assertEqual(attempts(trace)[:4], [
            ["fluid", -1, 64, -1, "minecraft:water", 5, 0, 0, 1],
            ["fluid", -1, 64, -1, "minecraft:water", 5, 0, 1, 0],
            ["block", -1, 64, -1, "minecraft:spruce_leaves", 1, 0, 2, 1],
            ["block", -1, 64, 0, "minecraft:azalea_leaves", 1, 0, 3, 1],
        ])
        self.assertEqual([r[3] for r in trace["packed"]["block:-1,-1"]],
                         ["minecraft:spruce_leaves", "minecraft:sand", "minecraft:gravel",
                          "minecraft:red_sand"])
        self.assertEqual([e[5] for e in attempts(trace) if e[4] in (
            "minecraft:sand", "minecraft:gravel", "minecraft:red_sand")], [2, 2, 2])

    def test_dedup_across_passes_retains_first_priority_and_each_type(self):
        trace = self.by_name["two_passes"]
        pending = trace["packed"]
        self.assertEqual(pending["fluid:-1,-1"], [
            [-1, 64, -1, "minecraft:flowing_water", 0, 1],
            [-1, 64, -1, "minecraft:water", 0, -2],
        ])
        self.assertEqual(pending["block:-1,-1"][:2], [
            [-1, 64, -1, "minecraft:spruce_leaves", 0, -1],
            [-1, 64, -1, "minecraft:oak_leaves", 0, 2],
        ])
        requests = attempts(trace)
        self.assertEqual([t[7] for t in requests], list(range(37)))
        self.assertEqual([t[-1] for t in requests[:5]], [1, 0, 1, 1, 1])
        self.assertEqual([t[-1] for t in requests[-16:]], [0] * 16)
        self.assertTrue(all(t[5] > 0 for t in requests))
        self.assertTrue(all(t[4] == 0 for queue in pending.values() for t in queue))

    def test_sources_flowing_and_waterlogged_roots(self):
        self.assertFalse(attempts(self.by_name["no_source"]))
        inside = attempts(self.by_name["source_inside"])
        self.assertEqual([t[4] for t in inside], ["minecraft:water", "minecraft:flowing_water"] * 6)
        self.assertEqual(sum(t[-1] for t in inside), 7)
        outside = attempts(self.by_name["source_outside"])
        self.assertEqual([t[4] for t in outside[:4]],
                         ["minecraft:flowing_water", "minecraft:water"] * 2)
        self.assertEqual([t[5] for t in attempts(self.by_name["flowing_lava"])], [30, 5, 30, 30])
        self.assertFalse(attempts(self.by_name["dry_roots"]))
        self.assertEqual([t[-1] for t in attempts(self.by_name["wet_roots"])], [1, 0, 0, 0, 0])
        self.assertEqual(self.by_name["outside_root"]["packed"],
                         {"fluid:0,-1": [[0, 64, -1, "minecraft:water", 0, 0]]})

    def test_bubble_support_queues_block_and_fluid_at_same_cell(self):
        for name, y in [("source_over_magma", 64), ("source_over_soul_sand", 65)]:
            trace = self.by_name[name]
            self.assertEqual([(e[0], e[5]) for e in attempts(trace) if e[-1]],
                             [("fluid", 5), ("block", 20)])
            self.assertEqual(trace["packed"], {
                kind + ":-1,-1": [[-1, y, -1, "minecraft:water", 0, 0]]
                for kind in ("block", "fluid")
            })

    def test_concave_canopy_skips_internal_faces_and_reuses_gravel(self):
        trace = self.by_name["canopy"]
        self.assertEqual(sum(e[0] == "read" for e in trace["events"]), 48)
        gravel = [e for e in attempts(trace) if e[4] == "minecraft:gravel"]
        self.assertEqual([e[-1] for e in gravel], [1, 0])
        self.assertEqual(trace["packed"]["block:-2,1"],
                         [[-17, 65, 16, "minecraft:gravel", 0, 0]])
        reversed_case = deepcopy(self.cases[-1])
        reversed_case["cells"].reverse()
        self.assertEqual(edges.expected(reversed_case), trace)

    def test_rejects_missing_callbacks_reordered_attempts_and_changed_queue(self):
        trace = self.by_name["mixed_fringe"]
        case = next(c for c in self.cases if c["name"] == trace["name"])
        with self.assertRaisesRegex(ValueError, "cases"):
            edges.audit([case], [trace, trace])
        with self.assertRaisesRegex(ValueError, "event count"):
            edges.audit([case], [dict(trace, events=trace["events"][:-1])])
        reordered = deepcopy(trace)
        events = reordered["events"]
        events[0], events[1] = events[1], events[0]
        with self.assertRaisesRegex(ValueError, "event 0"):
            edges.audit([case], [reordered])
        changed = deepcopy(trace)
        first = attempts(changed)[0]
        first[-1] = 0
        with self.assertRaisesRegex(ValueError, "event "):
            edges.audit([case], [changed])
        changed = deepcopy(trace)
        changed["packed"]["block:-1,-1"].reverse()
        with self.assertRaisesRegex(ValueError, "packed queue"):
            edges.audit([case], [changed])

    def test_artifacts_round_trip_and_detect_modifications(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            result = edges.summary(self.cases, self.traces)
            for name, data in (("scenes", self.cases), ("traces", self.traces), ("summary", result)):
                (root / f"{name}.json").write_bytes(edges.encode(data))
            self.assertEqual(edges.verify(root), result)
            (root / "scenes.json").write_text("[]", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Changed scenes"):
                edges.verify(root)
            with self.assertRaisesRegex(ValueError, "new output directory"):
                edges.generate(root, root / "missing.jar")


if __name__ == "__main__":
    unittest.main()
