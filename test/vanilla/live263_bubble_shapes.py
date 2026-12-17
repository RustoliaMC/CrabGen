"""Verify gravel, sand, ice and repeated marks along one Java 26.3 bubble column."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import zipfile

import nbtlib

from live263 import BASE, tool, unpack
from live263_activation import FACES, Grid, registry, trial, unpack_offset
from live263_bubble import Replay, prepare, square
from live263_check import require
from live263_window import DEFAULT_TRIALS
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

CHUNK = (-1, -1)
BASE_POS = (-8, -8, -8)
DOWN, UP = FACES[4:]
NATURAL = ((1028, 1016), (1031, 1015))
CASES = ("gravel", "sand", "ice", "air", "stone", "single", "pending")
WATER = "minecraft:water"
BUBBLE = "minecraft:bubble_column"


def shift(pos, direction):
    return tuple(a + b for a, b in zip(pos, direction, strict=True))


def synthetic(label, ids):
    require(label in (*CASES, "snow"), "Unknown synthetic shape")
    height = 1 if label == "single" else 3
    cap = {"single": "sand", "pending": "gravel"}.get(label, label)
    column = [shift(BASE_POS, (0, i, 0)) for i in range(height)]
    below, above = shift(column[0], DOWN), shift(column[-1], UP)
    states = {p: ids[WATER] for p in column}
    states[below] = ids["minecraft:magma_block"]
    states[above] = ids["minecraft:" + cap]
    if label == "single":
        sides = ("gravel", "sand", "stone", "ice")
    elif cap in ("gravel", "sand", "ice"):
        sides = (cap,) * 4
    else:
        sides = ("stone",) * 4
    for face, material in zip(FACES, sides):
        states[shift(column[height // 2], face)] = ids["minecraft:" + material]
    visits = [column[0], *reversed(column), column[-1]]
    rows = [[] for _ in range(24)]
    for x, y, z in visits:
        rows[y // 16 + 4].append(nbtlib.Short((x & 15) | ((y & 15) << 4) | ((z & 15) << 8)))
    pending = []
    if label == "pending":
        x, y, z = above
        pending.append(dict(i="minecraft:gravel", x=x, y=y, z=z, t=11, p=0))
    root = dict(xPos=CHUNK[0], zPos=CHUNK[1], PostProcessing=rows, block_ticks=pending, fluid_ticks=[])
    return SimpleNamespace(chunk=CHUNK, ids=ids, source=SimpleNamespace(seed=12345, time=1),
                           root=root, cell=lambda p: states.get(p, ids["minecraft:stone"]))


def expected(grid, data):
    """Derive requests from the immutable cells and visit order before checking the JVM."""
    ids = grid.ids
    wet = {v for k, v in ids.items() if k.startswith("minecraft:glow_lichen[") and "waterlogged=true" in k}
    water, magma = ids[WATER], ids["minecraft:magma_block"]
    falling = {ids["minecraft:" + name]: "minecraft:" + name for name in ("gravel", "sand")}
    changed, attempts = [], []

    def schedule(name, where):
        delay = 5 if name in (WATER, BUBBLE) else 2
        attempts.append((visit, name, *where, delay, 0))

    for visit, (section, code) in enumerate(data["marks"]):
        pos = unpack_offset(grid.chunk, section, code)
        initial = grid.cell(pos)
        if pos in changed:
            for face in FACES:
                schedule(WATER, pos)
                if face == DOWN:
                    schedule(BUBBLE, pos)
        elif initial == water and grid.cell(shift(pos, DOWN)) == magma:
            require(not changed, "Expected exactly one source column")
            while grid.cell(pos) == water:
                require(len(changed) < 384, "Column exceeds world height")
                changed.append(pos)
                for face in FACES:
                    at = shift(pos, face)
                    other = grid.cell(at)
                    if other == water:
                        schedule(WATER, at)
                    elif other in falling:
                        schedule(falling[other], at)
                pos = shift(pos, UP)
        elif initial in falling or initial in wet:
            for _ in FACES:
                schedule(falling.get(initial, WATER), pos)
    require(changed, "No source over magma")
    return changed, attempts


def validate(grid, data, replay):
    changed, requests = expected(grid, data)
    require([tuple(row[1:4]) for row in replay.changes] == changed, "Wrong growth order")
    actual = [(index, *tick) for index, _, _, tick in replay.attempts]
    require(actual == requests, "Unexpected shape request or order")


def check_rejected(trace):
    rows = trace.read_text(encoding="utf-8").splitlines()
    require(rows and rows[-1] == "1\tdestroy\t-8\t-5\t-8\ttrue", "Expected snow destruction")
    require(all(line not in ("resolved", "unresolved") and
                line.split("\t")[1] not in ("fluid_ticks", "block_ticks") for line in rows),
            "Partial queue or result published")


def run_probe(work, inputs, jar):
    cp = unpack(jar.read_bytes(), work)
    for name, data in inputs.items():
        (work / f"{name}.json").write_text(json.dumps(data), encoding="utf-8")
    subprocess.run([tool("javac"), "-J-Xmx160m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
                    "-J-Djava.io.tmpdir=.", "-proc:none", "-cp", cp, "-d", ".",
                    ROOT / "LiveStatus.java", ROOT / "LiveActivation.java", ROOT / "LiveBubbleShapes.java"],
                   cwd=work, check=True)
    subprocess.run([tool("java"), "-Xmx360m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                    "-Djava.io.tmpdir=.", "-cp", cp, "LiveBubbleShapes", *inputs], cwd=work, check=True)


def natural(folder, ids):
    before = trial(folder.resolve())
    require(before.center == (1029, 1014) and before.seed == 12345 and before.difficulty == "easy",
            "Expected a stopped, frozen shadow at chunk (1029,1014)")
    return {f"{x}.{z}": Grid(before, (x, z), ids) for x, z in NATURAL}


def generate(args):
    folder = args.out.resolve()
    require(BASE.resolve() in folder.parents and not folder.exists(),
            "Use a new output directory under test/runs/live263")
    ids = registry(args.data)
    cases = {name: synthetic(name, ids) for name in CASES}
    if args.before:
        cases.update(natural(args.before, ids))
    inputs = {name: prepare(grid) for name, grid in cases.items()}
    inputs["snow"] = prepare(synthetic("snow", ids))
    results = {}
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder.parent) as tmp:
        work = Path(tmp)
        run_probe(work, inputs, args.jar)
        check_rejected(work / "snow.tsv")
        for name, grid in cases.items():
            replay = Replay(grid, inputs[name])
            replay.replay(work / f"{name}.tsv", inputs[name])
            validate(grid, inputs[name], replay)
            if name not in CASES:
                for path in DEFAULT_TRIALS:
                    reference = square(path, grid.chunk)
                    require((reference.seed, reference.time, reference.difficulty) ==
                            (grid.source.seed, grid.source.time, grid.source.difficulty),
                            f"Settings mismatch in {path}")
                    replay.check(Grid(reference, grid.chunk, ids))
            results[name] = dict(replay.result(grid), case=name, synthetic=name in CASES)
    folder.mkdir()
    for name, result in results.items():
        with (folder / f"{name}.json").open("x", encoding="utf-8") as stream:
            json.dump(result, stream, separators=(",", ":"))
        print(name, len(result["changes"]), "changes,", len(result["callbacks"]), "callbacks,",
              len(result["attempts"]), "requests,", len(result["final_block_ticks"]), "block ticks,",
              len(result["final_fluid_ticks"]), "fluid ticks")
    print("Unsupported snow requested destruction. Discarded private changes and queues.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=BASE / "bubble-shapes")
    parser.add_argument("--before", type=Path, help="also replay both natural columns against four squares")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    try:
        generate(parser.parse_args())
    except (OSError, ValueError, KeyError, TypeError, IndexError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 bubble shape replay failed: {error}\n")


if __name__ == "__main__":
    main()
