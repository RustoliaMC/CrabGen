"""Compare all requested Java 26.3 or 26.4 chunks after the vanilla processes exit."""
import argparse
from collections import Counter
from functools import lru_cache
import io
from itertools import combinations
import json
from pathlib import Path
from typing import NamedTuple
import zlib

import nbtlib
import numpy as np

from prepare_data import DATA_VERSION, JAVA_26_3, profile as release_profile
from vanilla import DIMENSIONS, structures_enabled


class ChunkLayout(NamedTuple):
    status_key: str
    biomes_per_section: int


def layout(data_version):
    if data_version == JAVA_26_3.data_version:
        return ChunkLayout("Status", 64)
    if data_version == DATA_VERSION:
        return ChunkLayout("status", 4096)
    raise ValueError(f"Unsupported chunk DataVersion {data_version}")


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


def unpack(container, min_bits, ids, *, count=4096):
    """Decode one section at the release's stored resolution in Y, Z, X order."""
    palette = []
    for item in container['palette']:
        name = state(item)
        palette.append(ids.setdefault(name, len(ids)))
    if not palette or len(palette) > count:
        raise ValueError('Invalid palette size')
    if len(palette) == 1:
        return np.full(count, palette[0], dtype=np.uint32)
    bits = max(min_bits, (len(palette)-1).bit_length())
    per_word = 64 // bits
    words = np.asarray(container['data']).astype(np.uint64)
    if len(words) != (count+per_word-1)//per_word:
        raise ValueError('Invalid packed palette length')
    shifts = np.arange(per_word, dtype=np.uint64)*bits
    indices = ((words[:, None] >> shifts) & ((1 << bits)-1)).ravel()[:count]
    if np.any(indices >= len(palette)):
        raise ValueError('Invalid packed palette index')
    return np.asarray(palette, dtype=np.uint32)[indices]


def chunk(world, pos, data_version, ids, dimension='overworld', *, status='minecraft:full'):
    profile = DIMENSIONS[dimension]
    encoding = layout(data_version)
    root = world / profile.directory
    data = read(root/'region', *pos)
    if (not data or data.get(encoding.status_key) != status or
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
    cells = [np.concatenate([unpack(s.pop(key), bits, ids, count=count) for s in real])
             for key, bits, count in [('block_states', 4, 4096),
                                      ('biomes', 1, encoding.biomes_per_section)]]
    fields = {key: canonical(val) for key, val in data.items()}
    for name in ('SkyLight', 'BlockLight'):
        fields[name] = tuple((int(s['Y']), s.pop(name).tobytes())
                             for s in sections if name in s)
    fields['other_section_data'] = canonical(sections)
    entity_data = read(root/'entities', *pos)
    poi = read(root/'poi', *pos)
    if entity_data is not None and (entity_data.get('DataVersion') != data_version
                                    or tuple(entity_data.get('Position', ())) != pos):
        raise ValueError(f'Incompatible entity chunk {pos} in {world}')
    if poi is not None and poi.get('DataVersion') != data_version:
        raise ValueError(f'Incompatible POI chunk {pos} in {world}')
    entities = (entity_data or {}).get('Entities', [])
    fields['entities_raw'] = canonical(entities)
    fields['entity_types'] = Counter(str(e['id']) for e in entities)
    fields['entities_without_uuid'] = sorted(
        (canonical({k:v for k,v in e.items() if k != 'UUID'}) for e in entities), key=repr)
    fields['poi'] = canonical(poi)
    return cells, fields


def release_for_plan(plan):
    release = release_profile(plan.get('version'))
    if plan.get('data_version') != release.data_version or plan.get('sha256') != release.server:
        raise ValueError(f'Plan does not match the pinned Java {release.version} server')
    return release


def check_settings(world, plan, release):
    level = nbtlib.load(world/'level.dat')['Data']
    settings = nbtlib.load(world/'data/minecraft/world_gen_settings.dat')
    version = level.get('Version', {})
    if (level.get('DataVersion') != release.data_version
            or settings.get('DataVersion') != release.data_version
            or version.get('Id') != release.data_version or version.get('Name') != release.version):
        raise ValueError(f'Expected Java {release.version} metadata in {world}')
    if 'difficulty' in plan and level['difficulty_settings']['difficulty'] != plan['difficulty']:
        raise ValueError(f'Unexpected saved difficulty in {world}')
    data = settings['data']
    if data['generate_structures'] != int(structures_enabled(plan)):
        raise ValueError(f'Unexpected structures setting in {world}')
    if data['seed'] != plan['seed'] or overworld_preset(data) != plan.get('preset', 'normal'):
        raise ValueError(f'Unexpected world settings in {world}')


def compare(root):
    plan = json.loads((root/'plan.json').read_text())
    release = release_for_plan(plan)
    dimension = plan.get('dimension', 'overworld')
    profile = DIMENSIONS[dimension]
    trials = plan['trials']
    runs = {}
    for name in trials:
        folder = root/name
        run = json.loads((folder/'run.json').read_text())
        check_settings(folder/'world', plan, release)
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
    biome_count = n * len(profile.sections) * layout(release.data_version).biomes_per_section
    result = dict(plan=plan, runs=runs, blocks_per_save=n*profile.volume, biomes_per_save=biome_count,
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
