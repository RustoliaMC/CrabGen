"""Check dimension-local requests, section bounds and store selection."""
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock

from nbtlib import Int

import compare
from test_roundtrip import terrain, write_slot
from vanilla import Console, DIMENSIONS


class DimensionTests(unittest.TestCase):
    def test_tickets_and_readiness_checks_share_the_dimension(self):
        for dimension in DIMENSIONS:
            with self.subTest(dimension=dimension):
                console = Mock()
                console.wait.side_effect = [True, (None, "-1"), (None, None), True]
                Console.load(console, 3, -2, -1, -1, -1, dimension)
                commands = [call.args[0] for call in console.send.call_args_list]
                key = DIMENSIONS[dimension].key
                prefix = "" if dimension == "overworld" else f"execute in minecraft:{key} run "
                self.assertEqual(commands[0], prefix + "forceload add -32 -16 -1 -1")
                self.assertEqual(commands[1], prefix + "execute if loaded -24 64 -8 "
                                 "if loaded -8 64 -8 run say CG_ROW_3_-1")
                self.assertEqual(commands[-1], prefix + "forceload remove -32 -16 -1 -1")

    def test_read_native_store_and_vertical_range(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            for dimension, profile in DIMENSIONS.items():
                world = base / dimension
                sample = terrain()
                sample["yPos"] = Int(profile.sections.start)
                sample["sections"][:] = [s for s in sample["sections"]
                                         if s["Y"] in profile.sections]
                path = write_slot(world, "region", sample)
                target = world / profile.directory / "region" / path.name
                if target != path:
                    target.parent.mkdir(parents=True)
                    path.rename(target)
                values, _ = compare.chunk(world, (-1, -1), 5136, {}, dimension)
                for cells in values:
                    self.assertEqual(len(cells), profile.volume)
                if dimension != "overworld":
                    with self.assertRaises(ValueError):
                        compare.chunk(world, (-1, -1), 5136, {}, "overworld")
