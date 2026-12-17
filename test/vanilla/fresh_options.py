"""Read Rust-built fresh settings with the pinned stock 26.4 dedicated server."""
import argparse
import hashlib
import os
from pathlib import Path
import subprocess

import nbtlib

from compare import canonical
from vanilla import Console, ROOT, SHA256


def documents(world):
    """Only the metadata files the generator supplied."""
    paths = ['level.dat', 'data/minecraft/world_gen_settings.dat', 'data/minecraft/game_rules.dat']
    paths.extend(f'dimensions/minecraft/{dim}/data/minecraft/world_border.dat'
                 for dim in ('overworld', 'the_nether', 'the_end'))
    return {path: nbtlib.load(world / path) for path in paths}


def trial(folder, command, hardcore):
    world = folder / 'world'
    before = documents(world)
    mode, difficulty = ('survival', 'hard') if hardcore else ('creative', 'normal')
    # Match the requested gameplay settings. Dedicated server configuration
    # can override world metadata. A different seed exposes load fallbacks.
    with (folder / 'server.properties').open('x', encoding='utf8') as config:
        config.write('server-ip=127.0.0.1\nserver-port=0\nwhite-list=true\n'
                     'pause-when-empty-seconds=-1\nlevel-seed=-9999\n'
                     f'gamemode={mode}\ndifficulty={difficulty}\nhardcore={str(hardcore).lower()}\n')
    with (folder / 'eula.txt').open('x', encoding='utf8') as eula:
        eula.write('eula=true\n')
    server = Console(folder, command)
    try:
        server.wait(r'Done \(', 180)
        server.send('tick freeze')
        server.wait('The game is frozen', 15)
        server.send('seed')
        server.wait(r'Seed: \[12345\]', 15)
        server.send('difficulty')
        server.wait(f'The difficulty is {difficulty.title()}$', 15)
        for key, expected in [('keep_inventory', 'true'), ('spawn_mobs', 'false'),
                              ('random_tick_speed', '0'), ('max_snow_accumulation_height', '8')]:
            server.send(f'gamerule minecraft:{key}')
            server.wait(f'Game rule {key} is currently set to {expected}$', 15)
        for dim in ('overworld', 'the_nether', 'the_end'):
            server.send(f'execute in minecraft:{dim} run worldborder get')
            server.wait(r'The world border is currently 256 block\(s\) wide$', 15)
        server.send('save-all flush')
        server.wait('Saved the game', 120)
    finally:
        server.close()
    after = documents(world)
    for path, original in before.items():
        current = after[path]
        if path == 'level.dat':
            for key in ('ServerBrands', 'LastPlayed', 'Time'):
                del original['Data'][key]
                del current['Data'][key]
        if canonical(current) != canonical(original):
            raise ValueError(f'{path} changed in {folder}')
    print(f'{folder.name}: matched level settings, seed, game rules and three borders', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--jar', type=Path, default=ROOT / 'vanilla26.4server.jar')
    parser.add_argument('--java', default=str(Path(os.environ['JAVA_HOME']) / 'bin/java')
                        if 'JAVA_HOME' in os.environ else 'java')
    parser.add_argument('--out', type=Path, required=True, help='New directory below test/runs')
    parser.add_argument('--accept-eula', action='store_true', required=True,
                        help='Confirm acceptance of https://www.minecraft.net/eula for these trials')
    args = parser.parse_args()
    output = args.out.resolve()
    if not output.is_relative_to((ROOT.parent / 'runs').resolve()) or output.exists():
        parser.error('Use a new trial directory below test/runs')
    jar = args.jar.resolve()
    if hashlib.sha256(jar.read_bytes()).hexdigest() != SHA256:
        parser.error('Expected the unmodified Mojang server JAR for 26.4')
    output.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(['cargo', 'test', '--locked', '-p', 'crabgen-app', '--lib', '-j', '2',
                    'save::fresh::tests::options::prepare_fresh_option_trials', '--',
                    '--exact', '--ignored'], cwd=ROOT.parent.parent, check=True,
                   env={**os.environ, 'CRABGEN_FRESH_TRIALS': str(output)})
    command = [args.java, '-XX:ActiveProcessorCount=2', '-Xmx1800m', '-jar', str(jar), 'nogui']
    trial(output / 'creative', command, False)
    trial(output / 'hardcore', command, True)


if __name__ == '__main__':
    main()
