"""Display-free controls for the 26.3 east-edge mushroom replay."""

import base64
from copy import deepcopy
import unittest

from live263_mushroom_edge import TARGET, check_owner, check_site, dimmed, guarded_calls, method


class EdgeMushroomTests(unittest.TestCase):
    def setUp(self):
        self.ids = {"minecraft:air": 0, "minecraft:grass_block": 9, "minecraft:brown_mushroom": 3828}
        x, y, z = TARGET
        self.site = dict(x=x, y=y, z=z, mushroom=3828, recorded=0,
                         neighbors=[0, 0, 0, 0, 9, 0],
                         light=dict(x=x // 16, y=y // 16, z=z // 16,
                                    sky=base64.b64encode(bytes([0xD7]) * 2048).decode("ascii"),
                                    block=base64.b64encode(bytes(2048)).decode("ascii")))

    def test_dim_control_preserves_neighbor_and_original_light(self):
        check_site(self.site, self.ids)
        before = deepcopy(self.site)
        control = dimmed(self.site)
        self.assertEqual(before, self.site)
        sky = base64.b64decode(control["light"]["sky"])
        self.assertEqual(sky.count(0xC7), 1)
        self.assertEqual(sky.count(0xD7), 2047)
        with self.assertRaisesRegex(ValueError, "brightness"):
            check_site(control, self.ids)

    def test_reject_changed_support_neighbor_and_section(self):
        for index in (1, 4):
            sample = deepcopy(self.site)
            sample["neighbors"][index] = 1
            with self.assertRaisesRegex(ValueError, "support"):
                check_site(sample, self.ids)
        self.site["light"]["x"] += 1
        with self.assertRaisesRegex(ValueError, "east edge"):
            check_site(self.site, self.ids)

    def test_owner_requires_single_mark_matching_block_and_ordered_ticks(self):
        after = dict(block_ticks=[("one",), ("two",)], fluid_ticks=[])
        before = dict(state=3828, posts=[(4, 2399, *TARGET)], neighbors=self.site["neighbors"], **after)
        check_owner(before, after, self.site)
        for bad in (dict(posts=[]), dict(posts=before["posts"] * 2), dict(state=0),
                    dict(neighbors=[0] * 6), dict(fluid_ticks=[("water",)]),
                    dict(block_ticks=after["block_ticks"][::-1])):
            with self.assertRaises(ValueError):
                check_owner({**before, **bad}, after, self.site)

    def test_require_all_callbacks_inside_the_guard(self):
        body = method("mock sample()\n0: iload_3\n1: bipush   16\n3: iand\n"
                      "4: ifne 10\n7: invokevirtual #1 // Method notify:()V\n10: return",
                      " sample(")
        guarded_calls(body, 16, "ifne", ["notify"])
        with self.assertRaisesRegex(ValueError, "guard"):
            guarded_calls(body, 16, "ifeq", ["notify"])
        with self.assertRaisesRegex(ValueError, "unguarded"):
            guarded_calls(body + [(12, "invokevirtual #1 // Method notify:()V")],
                          16, "ifne", ["notify"])


if __name__ == "__main__":
    unittest.main()
