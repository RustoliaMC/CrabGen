"""Verify confined Java 26.3 activation with wet glow lichen and inert surface marks."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import zipfile

import nbtlib

import compare
from live263 import BASE, tool, unpack
from live263_activation import FACES, halo, input_record, project, registry
from live263_check import require
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

CHUNK = (-1, -1)
DOWN, UP = FACES[4:]
SPREAD = (DOWN, FACES[2], FACES[1], FACES[3], FACES[0])
WATER = "minecraft:water"


def shift(pos, delta):
    return tuple(a + b for a, b in zip(pos, delta, strict=True))


def wet(face):
    sides = ("west", "east", "north", "south", "down", "up")
    props = {side: "false" for side in sides}
    props[sides[FACES.index(face)]] = "true"
    props["waterlogged"] = "true"
    return compare.state({"id": "minecraft:glow_lichen", "properties": props})


def water_tick(pos, delay=5):
    return dict(i=WATER, x=pos[0], y=pos[1], z=pos[2], t=delay, p=0)


class Scene:
    def __init__(self):
        self.states = {}
        self.visits = []
        self.pending = []

    def set(self, pos, name):
        require(self.states.setdefault(pos, name) == name, "Conflicting synthetic cells")

    def mark(self, pos):
        require(pos in self.states, "Missing marked cell")
        self.visits.append(pos)

    def grids(self, ids):
        """Build separate initial and expected views. Java must leave every state unchanged."""
        rows = [[] for _ in range(24)]
        entries = []
        final_ticks = list(self.pending)
        seen = {(t["x"], t["y"], t["z"]) for t in final_ticks}
        for pos in self.visits:
            x, y, z = pos
            require((x // 16, z // 16) == CHUNK and -64 <= y < 320, "Out-of-range mark")
            code = (x & 15) | ((y & 15) << 4) | ((z & 15) << 8)
            section = y // 16
            require(not entries or section >= entries[-1][0], "Out-of-order sections")
            entries.append((section, code))
            rows[section + 4].append(nbtlib.Short(code))
            if self.states[pos].startswith("minecraft:glow_lichen[") and pos not in seen:
                final_ticks.append(water_tick(pos))
                seen.add(pos)
        positions = halo(CHUNK, entries)
        require(self.states.keys() <= positions, "Extra synthetic cells")
        cells = {p: ids[self.states.get(p, "minecraft:stone")] for p in positions}
        root = dict(xPos=CHUNK[0], zPos=CHUNK[1], PostProcessing=rows,
                    block_ticks=[], fluid_ticks=self.pending)
        before = SimpleNamespace(chunk=CHUNK, source=SimpleNamespace(time=1, seed=12345),
                                 cell=cells.__getitem__, root=root)
        after = SimpleNamespace(chunk=CHUNK, cell=cells.__getitem__,
                                root=dict(root, PostProcessing=[[] for _ in rows], fluid_ticks=final_ticks))
        return before, after


def scenes():
    pairs = Scene()
    for i in range(12):
        face = FACES[i % 6]
        pos = (-8, (i - 2) * 16 + 7, -8)
        adjacent = shift(pos, face)
        attached = wet(DOWN if face[1] == 0 else FACES[0])
        pairs.set(pos, WATER if i < 6 else attached)
        pairs.set(adjacent, attached)
        for at in (pos, adjacent, pos):
            pairs.mark(at)
        if i == 0:
            pairs.pending.append(water_tick(adjacent, 10))

    ground = Scene()
    for i, support in enumerate(("minecraft:ice", "minecraft:grass_block[snowy=false]",
                                 "minecraft:sandstone")):
        pos = (-8, 16 * i + 7, -8)
        ground.set(pos, WATER)
        ground.mark(pos)
        for face in (DOWN, UP, FACES[1]):
            neighbor = shift(pos, face)
            ground.set(neighbor, support)
            ground.mark(neighbor)
        lichen = shift(pos, (-3, 0, 0))
        ground.set(lichen, wet(DOWN))
        ground.set(shift(lichen, DOWN), support)
        ground.mark(lichen)

    snow = Scene()
    for layers in range(1, 9):
        grass = (-8, 16 * layers + 7, -8)
        cap = shift(grass, UP)
        snow.set(grass, "minecraft:grass_block[snowy=true]")
        snow.set(cap, f"minecraft:snow[layers={layers}]")
        snow.mark(grass)
        snow.mark(cap)
    return {"wet": pairs, "ground": ground, "snow": snow}


def expected_events(scene):
    """Expected visit, read, write-attempt and schedule interleaving."""
    for index, pos in enumerate(scene.visits, 1):
        name = scene.states[pos]
        lichen = name.startswith("minecraft:glow_lichen[")
        yield index, "mark", pos
        if lichen or name == WATER:
            for face in SPREAD:
                yield index, "read", shift(pos, face)
        if name == WATER:
            yield index, "read", shift(pos, DOWN)
            yield index, "read", pos
            yield index, "attempt", pos
            yield index, "read", shift(pos, UP)
        else:
            for face in FACES:
                yield index, "read", shift(pos, face)
                if lichen:
                    yield index, "schedule", pos
                if name.startswith("minecraft:snow["):
                    yield index, "read", shift(pos, DOWN)


def validate(scene, trace):
    expected = iter(expected_events(scene))
    records = trace.read_text(encoding="utf-8").splitlines()
    require(records and records.pop() == "resolved", "Incomplete wet activation")
    packing = False
    for line in records:
        visit, kind, x, y, z, *_ = line.split("\t")
        if kind in ("block_ticks", "fluid_ticks"):
            packing = True
            continue
        require(not packing, "Events after packing queues")
        actual = int(visit), kind, (int(x), int(y), int(z))
        want = next(expected, None)
        require(actual == want, f"Expected {want}, got {actual}")
    require(next(expected, None) is None, "Truncated activation events")


def run_probe(work, names, jar):
    cp = unpack(jar.read_bytes(), work)
    subprocess.run([tool("javac"), "-J-Xmx160m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
                    "-J-Djava.io.tmpdir=.", "-proc:none", "-cp", cp, "-d", ".",
                    ROOT / "LiveStatus.java", ROOT / "LiveActivation.java", ROOT / "LiveWet.java"],
                   cwd=work, check=True)
    subprocess.run([tool("java"), "-Xmx360m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                    "-Djava.io.tmpdir=.", "-cp", cp, "LiveWet", *names], cwd=work, check=True)


def generate(args):
    folder = args.out.resolve()
    require(BASE.resolve() in folder.parents and not folder.exists(),
            "Use a new output directory under test/runs/live263")
    ids = registry(args.data)
    cases = scenes()
    folder.parent.mkdir(parents=True, exist_ok=True)
    results = {}
    with tempfile.TemporaryDirectory(dir=folder.parent) as tmp:
        work = Path(tmp)
        inputs = {name: scene.grids(ids) for name, scene in cases.items()}
        for name, (before, _) in inputs.items():
            (work / f"{name}.json").write_text(json.dumps(input_record(before)), encoding="utf-8")
        run_probe(work, cases, args.jar)
        for name, (before, after) in inputs.items():
            trace = work / f"{name}.tsv"
            result = project(trace, before, after)
            require(result["resolved"], f"Mutation in {name}")
            validate(cases[name], trace)
            results[name] = dict(result, case=name, synthetic=True)
    folder.mkdir()
    for name, result in results.items():
        with (folder / f"{name}.json").open("x", encoding="utf-8") as stream:
            json.dump(result, stream, separators=(",", ":"))
        print(name, sum(map(len, result["marks"])), "marks,", len(result["reads"]), "reads,",
              len(result["writes"]), "write attempts,", len(result["attempts"]), "tick requests,",
              len(result["final_fluid_ticks"]), "water ticks")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=BASE / "wet")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    try:
        generate(parser.parse_args())
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 wet activation failed: {error}\n")


if __name__ == "__main__":
    main()
