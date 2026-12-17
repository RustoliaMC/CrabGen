"""CrabGen black-box Minecraft Java 26.3 and 26.4 generation trials."""
import argparse
import hashlib
import json
import os
from pathlib import Path
from typing import NamedTuple
import queue
import re
import subprocess
import threading
import time

# ROOT and SHA256 remain importable here for the original 26.4 tools.
from prepare_data import JAVA_26_3, ROOT, SHA256, VERSION, profile


class Dimension(NamedTuple):
    key: str
    sections: range

    @property
    def volume(self):
        return 4096 * len(self.sections)

    @property
    def directory(self):
        return Path('dimensions/minecraft') / self.key


DIMENSIONS = {
    'overworld': Dimension('overworld', range(-4, 20)),
    'nether': Dimension('the_nether', range(16)),
    'end': Dimension('the_end', range(16)),
}


def bounds(center, side):
    left = center - side // 2
    if side <= 0 or left < -29999984 or left + side > 29999984:
        raise ValueError("Invalid world bounds")
    return left // 16, (left + side - 1) // 16


def batches(area):
    (west, east), (north, south) = area
    for z in range(north, south + 1, 16):
        for x in range(west, east + 1, 16):
            yield x, z, min(east, x + 15), min(south, z + 15)


class Console:
    def __init__(self, folder, args):
        self.lines = queue.Queue()
        self.path = folder / 'console.log'
        self.proc = subprocess.Popen(args, cwd=folder, stdin=subprocess.PIPE,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                     text=True, encoding='utf8', errors='replace')
        self.reader = threading.Thread(target=self.drain, daemon=True)
        self.reader.start()

    def drain(self):
        try:
            with self.path.open('w', encoding='utf8', buffering=1) as log:
                for line in self.proc.stdout:
                    log.write(line)
                    self.lines.put(line.rstrip())
        finally:
            self.lines.put(None)

    def send(self, command):
        self.proc.stdin.write(command + '\n')
        self.proc.stdin.flush()

    def wait(self, pattern, timeout=60):
        deadline = time.monotonic() + timeout
        while True:
            remaining = deadline - time.monotonic()
            try:
                line = self.lines.get(timeout=max(0, remaining))
            except queue.Empty:
                raise TimeoutError(f"Expected {pattern} in {self.path}") from None
            if line is None or re.search(
                r"Unknown or incomplete command|Incorrect argument for command|"
                r"Unable to save the game|Failed to start the minecraft server|"
                r"Encountered an unexpected exception|<--\[HERE\]", line
            ):
                raise RuntimeError(f"{line} (see {self.path})")
            if match := re.search(pattern, line):
                return match

    def clock(self):
        self.send('time query gametime')
        return int(self.wait(r'The game time is (\d+)', 15)[1])

    def load(self, idx, x, z, x2, z2, dimension='overworld'):
        key = DIMENSIONS[dimension].key
        prefix = '' if dimension == 'overworld' else f'execute in minecraft:{key} run '
        rect = f'{16*x} {16*z} {16*x2+15} {16*z2+15}'
        self.send(prefix + 'forceload add ' + rect)
        self.wait(r'Marked .* to be force loaded')
        pending = set(range(z, z2 + 1))
        deadline = time.monotonic() + 180
        # Chain all checks for a row. A single marker confirms every chunk in it.
        while pending:
            if time.monotonic() > deadline:
                raise TimeoutError(f'Batch {idx}, rows still pending {pending}')
            for row in sorted(pending):
                checks = ' '.join(f'if loaded {16*i+8} 64 {16*row+8}'
                                  for i in range(x, x2+1))
                self.send(prefix + f'execute {checks} run say CG_ROW_{idx}_{row}')
            self.send(f'say CG_END_{idx}')
            while True:
                msg = self.wait(rf'\[Server\] CG_(?:ROW_{idx}_(-?\d+)|END_{idx})$')
                if msg[1] is None:
                    break
                pending.discard(int(msg[1]))
            if pending:
                time.sleep(.25)
        self.send(prefix + 'forceload remove ' + rect)
        self.wait(r'Unmarked .* for force loading')

    def close(self):
        try:
            if self.proc.poll() is None:
                self.send('stop')
                self.proc.wait(timeout=120)
        finally:
            if self.proc.poll() is None:
                self.proc.kill()
                self.proc.wait()
            self.reader.join()
        if self.proc.returncode:
            raise RuntimeError(f'Java exited {self.proc.returncode}, see {self.path}')


DIFFICULTIES = ('peaceful', 'easy', 'normal', 'hard')


def structures_enabled(config):
    # Before the option existed every trial explicitly enabled structures.
    structures = config.get('structures', True)
    if not isinstance(structures, bool):
        raise ValueError('Expected a boolean structures setting')
    return structures


def server_properties(config):
    difficulty = config.get('difficulty', 'easy')
    if difficulty not in DIFFICULTIES:
        raise ValueError('Unknown difficulty')
    return (
        'server-ip=127.0.0.1\nserver-port=0\nwhite-list=true\n'
        f'pause-when-empty-seconds=-1\nlevel-type=minecraft:{config["preset"]}\n'
        f'difficulty={difficulty}\n'
        f'generate-structures={str(structures_enabled(config)).lower()}\n'
        f'level-seed={config["seed"]}\n')


def trial(folder, config, frozen):
    folder.mkdir()
    (folder / 'eula.txt').write_text('eula=true\n')
    (folder / 'server.properties').write_text(server_properties(config))
    start = time.monotonic()
    print('Launching', folder.name, flush=True)
    srv = Console(folder, config['command'])
    stats = dict(frozen=frozen, batches=[])
    try:
        srv.wait(r'Done \(', 180)
        if frozen:
            srv.send('tick freeze')
            srv.wait('The game is frozen', 15)
        stats['before'] = srv.clock()
        run = time.monotonic()
        for i, batch in enumerate(batches(config['area'])):
            t = time.monotonic()
            srv.load(i, *batch, dimension=config['dimension'])
            row = dict(chunks=batch, seconds=round(time.monotonic()-t, 3),
                       gametime=srv.clock())
            print(folder.name, row, flush=True)
            stats['batches'].append(row)
        stats['batch_seconds'] = round(time.monotonic() - run, 3)
        srv.send('save-all flush')
        srv.wait('Saved the game', 120)
        stats['after'] = srv.clock()
    finally:
        srv.close()
    stats['total_seconds'] = round(time.monotonic()-start, 3)
    stats['elapsed_ticks'] = stats['after'] - stats['before']
    (folder / 'run.json').write_text(json.dumps(stats, indent=2))
    if (stats['elapsed_ticks'] == 0) != frozen:
        raise RuntimeError(f'Unexpected gametime in {folder}')
    print(folder.name, 'ticks', stats['elapsed_ticks'], flush=True)


def signed_seed(text):
    seed = int(text)
    if not -(2**63) <= seed < 2**63:
        raise argparse.ArgumentTypeError('Use a signed 64-bit numeric seed')
    return seed


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--version', choices=(JAVA_26_3.version, VERSION), default=VERSION,
                   help='Expected vanilla Java release (default 26.4)')
    p.add_argument('--jar', type=Path,
                   help='Pinned server JAR (default test/vanilla/vanilla<VERSION>server.jar)')
    p.add_argument('--java', default=str(Path(os.environ['JAVA_HOME'])/'bin/java')
                   if 'JAVA_HOME' in os.environ else 'java')
    p.add_argument('--seed', type=signed_seed, default=12345)
    p.add_argument('--side', type=int, default=512)
    p.add_argument('--preset', choices=['normal', 'large_biomes', 'amplified', 'flat'], default='normal',
                   help='Vanilla level-type preset. flat selects the default Superflat profile.')
    p.add_argument('--dimension', choices=DIMENSIONS, default='overworld',
                   help='Request chunks in this dimension. Center and side use its own blocks.')
    p.add_argument('--difficulty', choices=DIFFICULTIES, default='easy',
                   help='Fresh world difficulty set before startup (default: easy).')
    p.add_argument('--structures', action=argparse.BooleanOptionalAction, default=True,
                   help='Generate structures in fresh worlds (default enabled).')
    p.add_argument('--processors', type=int, help='Override the JVM active processor count')
    p.add_argument('--center', nargs=2, type=int, default=[16384, 16384])
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--compare', action='store_true', help='Audit saves and write comparison.json')
    p.add_argument('--accept-eula', action='store_true', required=True,
                   help='Confirm acceptance of https://www.minecraft.net/eula for these trials')
    p.add_argument('--modes', nargs='+', choices=['frozen', 'normal'],
                   default=['normal', 'frozen', 'frozen', 'normal'])
    a = p.parse_args()
    if a.compare:
        from compare import compare
    release = profile(a.version)
    jar = a.jar or ROOT / f'vanilla{release.version}server.jar'
    try:
        with jar.open('rb') as stream:
            digest = hashlib.sha256()
            for block in iter(lambda: stream.read(1024 * 1024), b''):
                digest.update(block)
    except OSError as error:
        p.error(f'Cannot read Java {release.version} server JAR: {error}')
    if digest.hexdigest() != release.server:
        p.error(f'Expected the unmodified Mojang server JAR for {release.version}')
    flags = []
    if a.processors is not None:
        if a.processors < 1:
            p.error('Use a positive processor count')
        flags.append(f'-XX:ActiveProcessorCount={a.processors}')
    config = dict(version=release.version, data_version=release.data_version, sha256=release.server,
                  seed=a.seed, preset=a.preset, difficulty=a.difficulty, structures=a.structures,
                  dimension=a.dimension, center=a.center, side=a.side,
                  area=[bounds(i, a.side) for i in a.center],
                  java=subprocess.check_output([a.java,'-version'], stderr=subprocess.STDOUT,
                                               text=True).strip(),
                  command=[a.java, *flags, '-Xmx3G', '-jar', str(jar.resolve()), 'nogui'],
                  trials=[f'{i:02d}-{mode}' for i,mode in enumerate(a.modes, 1)])
    a.out.mkdir(parents=True, exist_ok=False)
    (a.out/'plan.json').write_text(json.dumps(config, indent=2))
    for name in config['trials']:
        trial(a.out/name, config, name.endswith('-frozen'))
    if a.compare:
        compare(a.out)


if __name__ == '__main__':
    main()
