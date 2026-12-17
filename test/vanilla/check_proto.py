"""Verify the isolated proto_world fixture, optionally starting stock 26.4 in fresh copies."""
import argparse
from collections import Counter
import hashlib
import io
from itertools import product
import json
import os
from pathlib import Path
import re
import tempfile
import zlib

import nbtlib
import numpy as np

import compare
from vanilla import Console, ROOT, SHA256

BASE = ROOT.parent / 'runs/proto-dev'
GENERATION = Path('data/minecraft/world_gen_settings.dat')
REGION = Path('dimensions/minecraft/overworld/region/r.31.31.mca')
POSITIONS = list(product(range(1003, 1006), range(1019, 1022)))
# Ordered terrain fields from the isolated stock probe described in docs/project/proto.md.
REFERENCE = '1def97410acdea924f0e2ad5d6b9bd095e4c69538afa3f02a573ae06128feba2'


def require(condition, message):
    if not condition:
        raise ValueError(message)


def block_ids(data):
    states = json.loads((data / 'reports/blocks.json').read_text(encoding='utf8'))
    result = {}
    for name, block in states.items():
        for state in block['states']:
            props = ','.join(f'{k}={v}' for k, v in sorted(state.get('properties', {}).items()))
            if state.get('default'):
                result[name] = state['id']
            result[name + (f'[{props}]' if props else '')] = state['id']
    return result


def quarts(section):
    container = section['noise_biomes']
    names = container['palette']
    require(1 <= len(names) <= 64, 'Invalid noise biome palette')
    if len(names) == 1:
        require('data' not in container, 'Unexpected packed quarts')
        return [names[0]] * 64
    bits = (len(names) - 1).bit_length()
    per = 64 // bits
    words = container['data']
    require(len(words) == (64 + per - 1) // per, 'Wrong quart word count')
    return [names[(int(words[i // per]) >> (bits * (i % per))) & ((1 << bits) - 1)] for i in range(64)]


def audit(world, data):
    require(BASE.resolve() == BASE and world == world.resolve() and world.parent.parent.samefile(BASE)
            and re.fullmatch(r'run-\d+-\d+', world.parent.name) and world.name == 'world',
            'Expected a fresh proto_world directory under test/runs/proto-dev')
    for path in (world / 'level.dat', world / GENERATION, world / REGION):
        require(path.resolve() == path and path.is_file(), f'Expected ordinary file {path}')
    level = nbtlib.load(world / 'level.dat')['Data']
    generation = nbtlib.load(world / GENERATION)
    settings = generation['data']
    require(level['DataVersion'] == generation['DataVersion'] == 5136
            and level['LevelName'] == 'CrabGen terrain probe' and settings['seed'] == 12345
            and settings['generate_structures'] == 0, 'Wrong fixture metadata')
    raw = compare.region(world / REGION)
    require(sum(any(raw[i:i + 4]) for i in range(0, 4096, 4)) == 9, 'Unexpected slot count')
    states = block_ids(data)
    digest = hashlib.sha256()
    for x, z in POSITIONS:
        chunk = compare.read(world / REGION.parent, x, z)
        require(chunk and (chunk['xPos'], chunk['yPos'], chunk['zPos']) == (x, -4, z)
                and chunk['DataVersion'] == 5136 and chunk['status'] == 'minecraft:terrain'
                and 'isLightOn' not in chunk, f'Invalid partial record at {x},{z}')
        require(chunk['structures'] == {'starts': {}, 'References': {}}
                and all(not chunk[k] for k in ('entities', 'block_entities', 'block_ticks',
                                                'fluid_ticks', 'LastUpdate', 'InhabitedTime')),
                'Unexpected gameplay or placement data')
        sections = chunk['sections']
        require([s['Y'] for s in sections] == list(range(-4, 20))
                and all(set(s) == {'Y', 'block_states', 'biomes', 'noise_biomes'} for s in sections),
                'Wrong terrain sections')
        for s in sections:
            digest.update(compare.unpack(s['block_states'], 4, states).astype('>u4').tobytes())
        for s in sections:
            ids = {}
            indices = compare.unpack(s['biomes'], 1, ids)
            names = list(ids)
            digest.update(''.join(names[i] + '\n' for i in indices).encode())
        for s in sections:
            digest.update(''.join(name + '\n' for name in quarts(s)).encode())
        maps = chunk['Heightmaps']
        require(set(maps) == {'WORLD_SURFACE', 'OCEAN_FLOOR', 'WORLD_SURFACE_WG', 'OCEAN_FLOOR_WG',
                              'MOTION_BLOCKING', 'MOTION_BLOCKING_NO_LEAVES'}, 'Wrong heightmap keys')
        for key in sorted(maps):
            require(len(maps[key]) == 37, 'Wrong heightmap length')
            digest.update(np.asarray(maps[key], dtype='>i8').tobytes())
        digest.update(json.dumps([list(map(int, row)) for row in chunk['PostProcessing']]).encode())
    require(digest.hexdigest() == REFERENCE, f'Terrain mismatch {digest.hexdigest()}')
    print('Matched all nine decoded terrain records against the stock reference', flush=True)


def witness(world):
    # Repack only a separate trial copy with unique counters to detect discarded records.
    raw = bytearray(8192)
    for i, (x, z) in enumerate(POSITIONS):
        chunk = compare.read(world / REGION.parent, x, z)
        chunk['InhabitedTime'] = nbtlib.Long(987654321 + i)
        payload = io.BytesIO()
        chunk.write(payload)
        body = b'\x02' + zlib.compress(payload.getvalue())
        record = len(body).to_bytes(4, 'big') + body
        sectors = (len(record) + 4095) // 4096
        slot = 4 * ((x % 32) + 32 * (z % 32))
        raw[slot:slot + 4] = (len(raw) // 4096 * 256 + sectors).to_bytes(4, 'big')
        raw.extend(record.ljust(sectors * 4096, b'\0'))
    return raw


def launch(folder, command, index):
    server = Console(folder, command)
    try:
        server.wait(r'Done \(', 180)
        server.send('tick freeze')
        server.wait('The game is frozen', 15)
        server.send('seed')
        require(int(server.wait(r'Seed: \[?(-?\d+)', 20)[1]) == 12345, 'Seed fallback')
        before = server.clock()
        server.load(index, 1003, 1019, 1005, 1021)
        server.send('save-all flush')
        server.wait('Saved the game', 120)
        require(before == server.clock(), 'Unexpected gameplay ticks')
    finally:
        server.close()
    log = folder / f'start-{index}.log'
    server.path.rename(log)
    require(not re.search(r'/ERROR|/FATAL|recovering|corrupt|failed to (?:read|load|save)|upgrading',
                          log.read_text(encoding='utf8'), re.I), f'Inspect stock log {log}')


def difference(a, b):
    fields = Counter()
    for (cells, left), (other, right) in zip(a, b, strict=True):
        fields.update(k for k in left.keys() | right.keys() if left.get(k) != right.get(k))
        for label, x, y in zip(('blocks', 'biomes'), cells, other, strict=True):
            fields[label] += int(np.count_nonzero(x != y))
    return +fields


def trials(source, java, jar):
    require(hashlib.sha256(jar.read_bytes()).hexdigest() == SHA256, 'Expected the pinned 26.4 JAR')
    command = [java, '-XX:ActiveProcessorCount=3', '-Xmx3G', '-jar', jar.resolve(), 'nogui']
    root = Path(tempfile.mkdtemp(prefix='stock-', dir=BASE))
    print('Private trials', root, flush=True)
    first, ids = {}, {}
    for mode in ('probe', 'control', 'witness'):
        folder = root / mode
        world = folder / 'world'
        (world / GENERATION.parent).mkdir(parents=True)
        for path in (Path('level.dat'), GENERATION):
            (world / path).write_bytes((source / path).read_bytes())
        if mode != 'control':
            (world / REGION.parent).mkdir(parents=True)
            (world / REGION).write_bytes(witness(source) if mode == 'witness' else (source / REGION).read_bytes())
        (folder / 'eula.txt').write_text('eula=true\n')
        (folder / 'server.properties').write_text(
            'server-ip=127.0.0.1\nserver-port=0\nwhite-list=true\npause-when-empty-seconds=-1\n'
            'level-type=minecraft:normal\ngenerate-structures=true\nlevel-seed=-9999\n')
        for index in ([1] if mode == 'witness' else [1, 2]):
            launch(folder, command, index)
            require(compare.canonical(nbtlib.load(world / GENERATION)) ==
                    compare.canonical(nbtlib.load(source / GENERATION)), 'Generation settings changed')
            compare.region.cache_clear()
            records = [compare.chunk(world, pos, 5136, ids) for pos in POSITIONS]
            for i, (_, fields) in enumerate(records):
                require(fields['isLightOn'][1] == 1, 'Lighting incomplete')
                if mode == 'witness':
                    require(fields['InhabitedTime'][1] == 987654321 + i, 'Discarded a supplied checkpoint')
            if index == 1:
                first[mode] = records
            else:
                diff = difference(first[mode], records)
                print(mode, 'restart differences', diff, flush=True)
                require(set(diff) <= {'LastUpdate'}, f'Unexpected restart differences in {mode}')
    for mode in ('control', 'witness'):
        print(mode, 'first load differences from probe', difference(first['probe'], first[mode]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('world', type=Path)
    parser.add_argument('--data', type=Path, default=ROOT.parent / 'runs/data-dev/26.4')
    parser.add_argument('--jar', type=Path, default=ROOT / 'vanilla26.4server.jar')
    parser.add_argument('--java', default=str(Path(os.environ['JAVA_HOME']) / 'bin/java')
                        if 'JAVA_HOME' in os.environ else 'java')
    parser.add_argument('--accept-eula', action='store_true',
                        help='Accept https://www.minecraft.net/eula and run the stock server trials')
    args = parser.parse_args()
    world = args.world.absolute()
    audit(world, args.data)
    if args.accept_eula:
        trials(world, args.java, args.jar)


if __name__ == '__main__':
    main()
