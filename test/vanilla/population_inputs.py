"""Prepare live population inputs from a frozen 26.4 pilot and local block reports."""

import argparse
from collections import Counter
import json
from pathlib import Path
import struct

import numpy as np

from compare import read, state, unpack


def registry(data):
    reports = json.loads((data / 'reports/blocks.json').read_text())
    blocks = {}
    for name, block in reports.items():
        for item in block['states']:
            if item.get('default'):
                blocks[name] = item['id']
            if 'properties' in item:
                blocks[state({'id': name, 'properties': item['properties']})] = item['id']
    tags = data / 'data/minecraft/tags/worldgen/biome/is_overworld.json'
    biomes = {name: i for i, name in enumerate(json.loads(tags.read_text())['values'])}
    creatures = set()
    for biome in biomes:
        path = data / 'data/minecraft/worldgen/biome' / (biome.split(':')[1] + '.json')
        attributes = json.loads(path.read_text())['attributes']
        spawns = attributes['minecraft:gameplay/natural_mob_spawns']['argument']
        for entry in spawns['spawns_by_category'].get('creature', []):
            creatures.add(entry['type'])
    return blocks, biomes, creatures


def volume(out, sections, field, bits, ids):
    before = len(ids)
    values = np.concatenate([unpack(sections[y][field], bits, ids) for y in range(-4, 20)])
    if before != len(ids) or len(values) != 98304:
        raise ValueError(f'Unknown {field} or invalid volume')
    # Keep long runs compact, with explicit little-endian run length and ID.
    cut = np.r_[0, np.flatnonzero(values[1:] != values[:-1]) + 1, len(values)]
    pairs = np.column_stack((np.diff(cut), values[cut[:-1]])).astype('<u4')
    out.write(struct.pack('<I', len(pairs)))
    out.write(pairs.tobytes())


def entity(item):
    follow = next(a for a in item['attributes'] if a['id'] == 'minecraft:follow_range')
    bonus = next(m for m in follow['modifiers'] if m['id'] == 'minecraft:random_spawn_bonus')
    return {
        'id': str(item['id']),
        'position': list(map(float, item['Pos'])),
        'yaw': float(item['Rotation'][0]),
        'age': int(item['Age']),
        'bonus_bits': struct.unpack('<Q', struct.pack('<d', float(bonus['amount'])))[0],
        'left': bool(item['LeftHanded']),
        'variant': str(item.get('variant', item.get('Type', ''))),
        'sound': str(item.get('sound_variant', '')),
        'color': int(item.get('Color', item.get('RabbitType', -1))),
        'held': str(item.get('equipment', {}).get('mainhand', {}).get('id', '')),
    }


def sample(out, base, trial, data):
    blocks, biomes, creatures = registry(data)
    plan = json.loads((base / 'plan.json').read_text())
    if plan['version'] != '26.4' or plan['data_version'] != 5136 or trial not in plan['trials']:
        raise ValueError('Expected a known 26.4 trial')
    root = base / trial / 'world/dimensions/minecraft/overworld'
    (west, east), (north, south) = plan['area']
    out.write(struct.pack('<qI', plan['seed'], (east-west+1)*(south-north+1)))
    counts = Counter()
    for z in range(north, south+1):
        for x in range(west, east+1):
            chunk = read(root / 'region', x, z)
            if (not chunk or chunk['DataVersion'] != 5136 or not chunk['isLightOn']
                    or chunk['xPos'] != x or chunk['zPos'] != z):
                raise ValueError(f'Invalid or unlit terrain at {x}, {z}')
            out.write(struct.pack('<ii', x, z))
            sections = {int(s['Y']): s for s in chunk['sections']}
            volume(out, sections, 'block_states', 4, blocks)
            volume(out, sections, 'biomes', 1, biomes)
            for y in range(-5, 21):
                for key in ('SkyLight', 'BlockLight'):
                    light = sections.get(y, {}).get(key)
                    out.write(bytes([light is not None]))
                    if light is not None:
                        if len(light) != 2048:
                            raise ValueError('Bad light length')
                        out.write(light.tobytes())
            stored = (read(root / 'entities', x, z) or {}).get('Entities', [])
            expected = [entity(e) for e in stored if e['id'] in creatures]
            counts.update(e['id'] for e in expected)
            payload = json.dumps(expected, separators=(',', ':')).encode()
            out.write(struct.pack('<I', len(payload)))
            out.write(payload)
    print(plan['seed'], sum(counts.values()), dict(counts))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--runs', type=Path, default=Path('test/runs'))
    args = parser.parse_args()
    with args.output.open('xb') as out:
        for base, trial in [('pilot', '02-frozen'), ('zero-origin', '01-frozen')]:
            sample(out, args.runs / base, trial, args.runs / 'data-dev/26.4')


if __name__ == '__main__':
    main()
