import argparse
import unittest

import numpy as np

from compare import state, unpack
from vanilla import bounds, batches, server_properties, signed_seed


class PilotTests(unittest.TestCase):
    def test_properties_record_fresh_difficulty(self):
        base = dict(seed=-12345, preset='normal')
        self.assertIn('difficulty=easy', server_properties(base).splitlines())
        for value in ('peaceful', 'easy', 'normal', 'hard'):
            lines = server_properties(dict(base, difficulty=value)).splitlines()
            self.assertIn(f'difficulty={value}', lines)
            self.assertIn('level-seed=-12345', lines)
            self.assertIn('server-ip=127.0.0.1', lines)
        with self.assertRaises(ValueError):
            server_properties(dict(base, difficulty='hard\nserver-ip='))

    def test_signed_seeds(self):
        for seed in (0, -1, -(2**63), 2**63-1):
            self.assertEqual(signed_seed(str(seed)), seed)
        for seed in (-(2**63)-1, 2**63):
            with self.assertRaises(argparse.ArgumentTypeError):
                signed_seed(str(seed))

    def test_area_and_batches(self):
        area = [bounds(16384, 512)] * 2
        self.assertEqual(area[0], (1008, 1039))
        self.assertEqual(len(list(batches(area))), 4)
        for area in [area, [bounds(-1, 513), bounds(63, 513)]]:
            tiles = list(batches(area))
            points = [(x,z) for x0,z0,x1,z1 in tiles for x in range(x0,x1+1)
                      for z in range(z0,z1+1)]
            self.assertTrue(all((x1-x0+1)*(z1-z0+1) <= 256 for x0,z0,x1,z1 in tiles))
            self.assertEqual(len(points), len(set(points)))
            self.assertEqual(set(points), {(x,z) for x in range(area[0][0],area[0][1]+1)
                                          for z in range(area[1][0],area[1][1]+1)})
        self.assertEqual(bounds(-1, 1), (-1, -1))
        self.assertEqual(bounds(0, 10000), (-313, 312))
        with self.assertRaises(ValueError):
            bounds(0, 0)

    def test_block_state_forms(self):
        self.assertEqual(state({'': 'minecraft:air'}), state('minecraft:air'))
        self.assertEqual(state({'id':'log','properties':{'z':'1','a':'true'}}),
                         'log[a=true,z=1]')

    def test_padded_words_and_reordered_palettes(self):
        for n, minimum in [(2,1), (5,1), (3,4), (17,4), (36,4)]:
            bits = max(minimum,(n-1).bit_length())
            size = 64 // bits
            cells = [i % n for i in range(4096)]
            ids = {}
            for reverse in [False,True]:
                palette = [str(i) for i in range(n)]
                if reverse:
                    palette.reverse()
                data = []
                for start in range(0,len(cells),size):
                    word = sum(palette.index(str(v)) << (j*bits)
                               for j,v in enumerate(cells[start:start+size]))
                    data.append(word if word < 2**63 else word-2**64)
                result = unpack(dict(palette=palette,data=np.array(data,dtype='>i8')),
                                minimum,ids)
                np.testing.assert_array_equal(result,cells)
        with self.assertRaises(ValueError):
            unpack(dict(palette=['a','b'],data=[0]),1,{})


if __name__ == '__main__':
    unittest.main()
