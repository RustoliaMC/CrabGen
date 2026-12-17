"""Compare all requested 26.4 chunks after the vanilla processes exit."""
import argparse
from collections import Counter
from functools import lru_cache
import io
from itertools import combinations
import json
from pathlib import Path
import zlib

import nbtlib
import numpy as np

from vanilla import DIMENSIONS


@lru_cache(maxsize=16)
def region(path):
    return path.read_bytes() if path.exists() else b''


def read(folder, x, z):
    raw = region(folder / f'r.{x//32}.{z//32}.mca')
    if not raw:
        return None
    slot = 4 * (x % 32 + 32 * (z % 32))
    offset = int.from_bytes(raw[slot:slot+3], 'big') * 4096
    if not offset:
        return None
    size = int.from_bytes(raw[offset:offset+4], 'big')
    if (offset < 8192 or size < 2 or offset+4+size > len(raw)
            or size + 4 > raw[slot+3]*4096 or raw[offset+4] != 2):
        raise ValueError(f'Expected inline zlib chunk at {folder} {x},{z}')
    return nbtlib.File.parse(io.BytesIO(zlib.decompress(raw[offset+5:offset+4+size])))


def canonical(obj):
    """Ignore compound key order, preserve list order, field types and array bytes."""
    if isinstance(obj, dict):
        return tuple(sorted((k, canonical(v)) for k, v in obj.items()))
    if isinstance(obj, list):
        return tuple(canonical(v) for v in obj)
    if isinstance(obj, np.ndarray):
        return (obj.dtype.str, obj.tobytes())
    return (type(obj).__name__, obj)


def overworld_preset(settings):
    """Decode only supported stock Overworld settings before comparing records."""
    dimension = settings['dimensions']['minecraft:overworld']
    generator = dimension['generator']
    if dimension['type'] != 'minecraft:overworld':
        raise ValueError("Wrong dimension type")
    if generator['type'] == 'minecraft:flat':
        layers = [('bedrock', 1), ('dirt', 2), ('grass_block', 1)]
        expected = {
            'biome': nbtlib.String('minecraft:plains'),
            'features': nbtlib.Byte(0), 'lakes': nbtlib.Byte(0),
            'layers': [dict(block=nbtlib.String('minecraft:' + name), height=nbtlib.Int(height))
                       for name, height in layers],
            'structure_overrides': [nbtlib.String('minecraft:' + name)
                                    for name in ('strongholds', 'villages')],
        }
        if canonical(generator['settings']) == canonical(expected):
            return 'flat'
    elif (generator['type'] == 'minecraft:noise'
          and generator['biome_source'] == {'type': 'minecraft:multi_noise',
                                            'preset': 'minecraft:overworld'}):
        for key in ('overworld', 'large_biomes', 'amplified'):
            if generator['settings'] == 'minecraft:' + key:
                return 'normal' if key == 'overworld' else key
    raise ValueError("Unsupported Overworld generator settings")


def state(tag):
    if isinstance(tag, str):
        return str(tag)
    if set(tag) == {''}:
        return str(tag[''])
    props = ','.join(f'{k}={v}' for k,v in sorted(tag.get('properties', {}).items()))
    return str(tag['id']) + (f'[{props}]' if props else '')


def unpack(container, min_bits, ids):
    count = 4096  # 26.4 saves both blocks and biomes at block resolution.
    palette = []
    for item in container['palette']:
        name = state(item)
        palette.append(ids.setdefault(name, len(ids)))
    if len(palette) == 1:
        return np.full(count, palette[0], dtype=np.uint32)
    bits = max(min_bits, (len(palette)-1).bit_length())
    per_word = 64 // bits
    words = np.asarray(container['data']).astype(np.uint64)
    if len(words) != (count+per_word-1)//per_word:
        raise ValueError('Invalid packed palette length')
    shifts = np.arange(per_word, dtype=np.uint64)*bits
    indices = ((words[:, None] >> shifts) & ((1 << bits)-1)).ravel()[:count]
    return np.asarray(palette, dtype=np.uint32)[indices]


def chunk(world, pos, data_version, ids, dimension='overworld', *, status='minecraft:full'):
    profile = DIMENSIONS[dimension]
    root = world / profile.directory
    data = read(root/'region', *pos)
    if (not data or data.get('status') != status or
            (data['xPos'], data['zPos']) != pos or data['DataVersion'] != data_version or
            data.get('yPos') != profile.sections.start):
        raise ValueError(f'Missing, incomplete or incompatible chunk {pos} in {world}')
    sections = sorted(data.pop('sections'), key=lambda s: s['Y'])
    lower, upper = profile.sections.start - 1, profile.sections.stop
    if (len({s['Y'] for s in sections}) != len(sections) or
            any(s['Y'] not in profile.sections and
                (s['Y'] not in (lower, upper) or 'block_states' in s or 'biomes' in s)
                for s in sections)):
        raise ValueError(f'Bad boundary section at {pos} in {world}')
    real = [s for s in sections if s['Y'] in profile.sections]
    if [s['Y'] for s in real] != list(profile.sections):
        raise ValueError(f'Bad section range at {pos} in {world}')
    cells = [np.concatenate([unpack(s.pop(key), bits, ids) for s in real])
             for key, bits in [('block_states', 4), ('biomes', 1)]]
    fields = {key: canonical(val) for key, val in data.items()}
    for name in ('SkyLight', 'BlockLight'):
        fields[name] = tuple((int(s['Y']), s.pop(name).tobytes())
                             for s in sections if name in s)
    fields['other_section_data'] = canonical(sections)
    entities = (read(root/'entities', *pos) or {}).get('Entities', [])
    fields['entities_raw'] = canonical(entities)
    fields['entity_types'] = Counter(str(e['id']) for e in entities)
    fields['entities_without_uuid'] = sorted(
        (canonical({k:v for k,v in e.items() if k != 'UUID'}) for e in entities), key=repr)
    fields['poi'] = canonical(read(root/'poi', *pos))
    return cells, fields


def compare(root):
    plan = json.loads((root/'plan.json').read_text())
    dimension = plan.get('dimension', 'overworld')
    profile = DIMENSIONS[dimension]
    trials = plan['trials']
    runs = {}
    for name in trials:
        folder = root/name
        run = json.loads((folder/'run.json').read_text())
        if 'difficulty' in plan:
            level = nbtlib.load(folder/'world/level.dat')['Data']
            if level['difficulty_settings']['difficulty'] != plan['difficulty']:
                raise ValueError(f'Unexpected saved difficulty for {name}')
        settings = nbtlib.load(folder/'world/data/minecraft/world_gen_settings.dat')['data']
        if (settings['seed'] != plan['seed'] or not settings['generate_structures']
                or overworld_preset(settings) != plan.get('preset', 'normal')):
            raise ValueError(f'Unexpected world settings for {name}')
        runs[name] = {**run, 'full_chunks':0, 'entities':Counter()}
    pairs = {(a,b):dict(blocks=0, biomes=0, different_chunks=Counter(), examples=[],
                        transitions=Counter(), coordinates={}) for a,b in combinations(trials, 2)}
    normal = [name for name in trials if not runs[name]['frozen']]
    frozen = [name for name in trials if runs[name]['frozen']]
    mode_differences = Counter()
    (x0,x1),(z0,z1) = plan['area']
    n = (x1-x0+1)*(z1-z0+1)
    for z in range(z0,z1+1):
        for x in range(x0,x1+1):
            ids = {}
            chunks = {}
            for name in trials:
                cells, fields = chunk(root/name/'world', (x,z), plan['data_version'], ids, dimension)
                chunks[name] = (cells,fields)
                runs[name]['full_chunks'] += 1
                runs[name]['entities'].update(fields['entity_types'])
            if len(normal) >= 2 and len(frozen) >= 2:
                # A candidate effect of ticking must at least repeat within each mode.
                first = chunks[normal[0]][0][0]
                second = chunks[frozen[0]][0][0]
                mask = first != second
                for group, reference in [(normal, first), (frozen, second)]:
                    for name in group[1:]:
                        mask &= chunks[name][0][0] == reference
                labels = list(ids)
                for j in np.flatnonzero(mask):
                    mode_differences[labels[second[j]]+' -> '+labels[first[j]]] += 1
            for (a,b), out in pairs.items():
                (left, f), (right, g) = chunks[a], chunks[b]
                diff = [k for k in f.keys()|g.keys() if f.get(k) != g.get(k)]
                for i, key in enumerate(('blocks','biomes')):
                    indices = np.flatnonzero(left[i] != right[i])
                    if not indices.size:
                        continue
                    diff.append(key)
                    out[key] += int(indices.size)
                    if i == 0:
                        names = list(ids)
                        for j in indices:
                            before, after = names[left[i][j]], names[right[i][j]]
                            out['transitions'][before+' -> '+after] += 1
                            if len(out['examples']) < 10:
                                y, h = divmod(int(j),256)
                                out['examples'].append([x*16+h%16, y+profile.sections.start*16,
                                                        z*16+h//16, before, after])
                out['different_chunks'].update(diff)
                if diff:
                    out['coordinates'][f'{x},{z}'] = sorted(diff)
        print(f'Checked {(z-z0+1)*(x1-x0+1)}/{n} per save', flush=True)
    result = dict(plan=plan, runs=runs, blocks_per_save=n*profile.volume, biomes_per_save=n*profile.volume,
                  comparisons={a+' vs '+b:v for (a,b),v in pairs.items()})
    if len(normal) >= 2 and len(frozen) >= 2:
        result['consistent_frozen_to_normal'] = mode_differences
    (root/'comparison.json').write_text(json.dumps(result, indent=2, sort_keys=True))
    for (a,b),v in pairs.items():
        print(a,b,v['blocks'],v['biomes'],dict(v['different_chunks']))
    return result


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('root',type=Path)
    compare(parser.parse_args().root)
