"""Independent checks on stock 26.3 structure vectors, without a server JAR."""

from collections import Counter
import io
import struct
import unittest

from live263_check import VOLUME, requests
from live263_structures_check import (
    check_links, check_owner, check_target, inputs, neighborhood, ordered, packed,
)


class LiveStructureTest(unittest.TestCase):
    def test_support_radii(self):
        targets = [(1024, 1024)]
        self.assertEqual(len(neighborhood(targets, 1)), 9)
        self.assertEqual(len(neighborhood(targets, 9)), 361)
        self.assertEqual(len(neighborhood(targets + [(1025, 1024)], 9)), 19 * 20)
        self.assertEqual(requests("trial"), [(12345, 1022, 1029), (12345, 1022, 1030)])

    def test_mines_and_ocean_ruins_are_single_owner_queries(self):
        self.assertEqual(requests("mine"), [(12345, 1029, 1017)])
        self.assertEqual(requests("mesa"), [(12345, 1695175, -480231)])
        self.assertEqual(requests("rejected"), [(0, -480707, -146474)])
        self.assertEqual(requests("cold"), [(12345, 1021, 1020)])
        self.assertEqual(requests("warm"), [(0, -797358, 645129)])
        self.assertEqual(requests("cluster"), [(0, -142893, -646675)])

    def test_candidate_queries_use_native_seeds_and_chunk_coordinates(self):
        self.assertEqual(requests("mixed"), [(12345, 1004, 1041)])
        self.assertEqual(requests("mixed_pieces"), [(12345, -158061, -136669)])
        self.assertEqual(requests("city"), [(12345, 382850, -457023)])
        self.assertEqual(requests("forest_camp"), [(0, 11, -11)])
        self.assertEqual(requests("stronghold"), [(12345, -105, 124)])
        self.assertEqual(requests("stronghold_zero"), [(0, -13, -106)])
        self.assertEqual(requests("monument"), [(12345, 1037, 1014)])
        self.assertEqual(requests("swamp_portal"), [(12345, -1619698, -288098)])

    def test_remaining_structure_queries_use_absolute_candidate_chunks(self):
        self.assertEqual(requests("treasure"), [(0, 0, -22)])
        self.assertEqual(requests("temple"), [(12345, -1184976, 970253)])
        self.assertEqual(requests("jungle"), [(12345, 1545605, 665892)])
        self.assertEqual(requests("igloo"), [(12345, 1010, 1004)])
        self.assertEqual(requests("hut"), [(12345, -824433, -989290)])
        self.assertEqual(requests("ship"), [(12345, 1051, 1025)])
        self.assertEqual(requests("beached"), [(0, 14, 8)])
        self.assertEqual(requests("mansion"), [(12345, 390679, -1089234)])
        self.assertEqual(requests("mansion_alt"), [(12345, 1314733, 1010426)])
        self.assertEqual(requests("mansion_rejected"), [(12345, 273080, -377790)])

    def test_signed_packing_and_rehash(self):
        self.assertEqual(packed((-1, -1)), -1)
        self.assertEqual(packed((0, -1)), -(1 << 32))
        self.assertEqual(packed((-1, 0)), (1 << 32) - 1)
        points = sorted(neighborhood([(0, 0)], 8))
        links = ordered(points)
        self.assertEqual(links[0], 0)
        self.assertEqual(set(links), set(map(packed, points)))
        self.assertEqual(links, ordered(reversed(points)))

    def test_reference_array_and_traversal(self):
        name = "minecraft:mineshaft"
        pos = 0, 0
        near = 0, -1
        owners = {key: {"bounds": {}} for key in neighborhood([pos], 8)}
        for key in (pos, near):
            owners[key]["bounds"][name] = [15, -5, -16, 16, 4, 0]
        refs = {name: [0, -(1 << 32)]}
        owners[pos]["structures"] = {"References": refs}
        links = [{"id": name, "x": 0, "z": z} for z in (0, -1)]
        owners[pos]["traversal"] = links
        self.assertEqual(check_links(owners, pos), 2)
        links.reverse()
        with self.assertRaisesRegex(ValueError, "traversal"):
            check_links(owners, pos)
        refs[name].reverse()
        with self.assertRaisesRegex(ValueError, "reference arrays"):
            check_links(owners, pos)

    def test_rigid_bounds_and_strict_junction_margin(self):
        name = "minecraft:village_plains"
        joints = [{"source_x": x, "source_ground_y": 3, "source_z": 0}
                  for x in (-12, -11, 26, 27)]
        box = (-12, 1, 0, -12, 4, 2)
        piece = {"BB": box, "pool_element": {"projection": "rigid"},
                 "ground_level_delta": 2, "junctions": joints}
        start = {"id": name, "ChunkX": -1, "ChunkZ": 0, "references": 0, "Children": [piece]}
        owner = {"x": -1, "z": 0, "structures": {"starts": {name: start}},
                 "bounds": {name: [-24, -11, -12, 0, 16, 14]}}
        owners = {(-1, 0): owner, (0, 0): {"traversal": [{"id": name, "x": -1, "z": 0}]}}
        counts = Counter()
        check_owner(owner, counts)
        self.assertEqual(counts, {name: 1})
        accepted = [(-11, 3, 0), (26, 3, 0)]
        self.assertEqual(inputs(owners, (0, 0)), ([(box, "beard_thin", 2)], accepted))
        piece["pool_element"]["projection"] = "terrain_matching"
        self.assertEqual(inputs(owners, (0, 0)), ([], accepted))
        owner["bounds"][name][0] += 1
        with self.assertRaisesRegex(ValueError, "bounds"):
            check_owner(owner, Counter())

    def test_raw_density_targets_are_matched_by_position_and_source(self):
        box = (3, 4, 5, 6, 7, 8)
        name = "minecraft:stronghold"
        owner = {"structures": {"starts": {name: {"Children": [{"BB": box}]}}},
                 "traversal": [{"id": name, "x": 0, "z": 0}]}
        owners = {(0, 0): owner}
        request = (12345, 0, 0)
        target = {"x": 0, "z": 0, "rigid": [{"box": box, "adjustment": "bury", "delta": 0}],
                  "junctions": [], "nonzero": 1}

        def stream(seed, value):
            data = io.BytesIO(struct.pack(">qiif", seed, 0, 0, value) + bytes((VOLUME - 1) * 4))
            data.name = "control.beard.bin"
            return data

        self.assertEqual(check_target(owners, target, stream(12345, 0.5), request), (1, 0, 1))
        with self.assertRaisesRegex(ValueError, "Expected"):
            check_target(owners, target, stream(-1, 0.5), request)
        with self.assertRaisesRegex(ValueError, "nonfinite"):
            check_target(owners, target, stream(12345, float("inf")), request)
        target["rigid"][0]["delta"] = 1
        with self.assertRaisesRegex(ValueError, "density inputs"):
            check_target(owners, target, stream(12345, 0.5), request)
