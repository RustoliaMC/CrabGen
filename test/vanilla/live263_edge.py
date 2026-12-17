"""Replay the Java 26.3 bubble transition from (1036,1015) to its east neighbor."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import zipfile

from live263 import BASE, tool, unpack
from live263_activation import Grid, marks, queues, registry, trial
from live263_bubble import Replay, prepare, square
from live263_check import require
from live263_window import DEFAULT_TRIALS
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

STUDY = BASE / "edge-study"
SOURCE = (1036, 1015)
RECEIVER = (1037, 1015)


def owner(pos):
    x, _, z = pos
    return x // 16, z // 16


class EdgeReplay(Replay):
    """Keep accepted external requests in the destination queue and shared dedup set."""

    def __init__(self, before, data):
        super().__init__(before, data)
        self.chunk = before.chunk
        self.crossings = []
        self.outgoing = []

    def schedule(self, pos, fields):
        foreign = owner(pos) != self.chunk
        if foreign:
            require(self.chunk == SOURCE and owner(pos) == RECEIVER and fields[0] == "minecraft:water",
                    f"Unexpected cross-chunk tick at {pos}")
            require(self.callbacks and self.callbacks[-1][:4] == [self.visit, *pos]
                    and self.callbacks[-1][5] == "west",
                    f"Crossing without a shape callback at {pos}")
        super().schedule(pos, fields)
        if foreign:
            self.crossings.append(len(self.attempts) - 1)
            if self.attempts[-1][2]:
                self.outgoing.append(self.queue["fluid_ticks"].pop())

    def change(self, pos, fields):
        require(self.chunk == SOURCE and owner(pos) == SOURCE, f"Unexpected mutation at {pos}")
        super().change(pos, fields)


def handoff(source, before, initial):
    """Predict the receiver's initial snapshot from observed source callbacks."""
    require(not any(queues(before.root).values()), "Unexpected pending receiver queue")
    states = []
    for x, y, z, original in initial["cells"]:
        pos = x, y, z
        require(source.start.get(pos, original) == original, f"Inconsistent original state at {pos}")
        states.append([x, y, z, source.states.get(pos, original)])
    pending = [dict(zip("ixyztp", tick, strict=True)) for tick in source.outgoing]
    view = SimpleNamespace(chunk=before.chunk, source=before.source, ids=before.ids,
                           root=dict(before.root, fluid_ticks=pending))
    return view, dict(initial, cells=states)


def verify_crossings(source, receiver):
    expected = [["minecraft:water", 16592, y, 16249, 5, 0] for y in (-1, 0, 1)]
    require(source.outgoing == expected and source.crossings == [1, 5, 11],
            "Unexpected east water tick order")
    require(receiver.packed["fluid_ticks"][:len(expected)] == expected,
            "Receiver did not retain the incoming ticks first")
    require(all(receiver.states[pos] == value for pos, value in source.states.items()
                if pos in receiver.states), "Inconsistent final overlap")


def run_probe(work, inputs, jar):
    for name, data in inputs.items():
        (work / f"{name}.json").write_text(json.dumps(data), encoding="utf-8")
    cp = unpack(jar.read_bytes(), work)
    subprocess.run([tool("javac"), "-J-Xmx160m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
                    "-J-Djava.io.tmpdir=.", "-proc:none", "-cp", cp, "-d", ".",
                    ROOT / "LiveStatus.java", ROOT / "LiveActivation.java", ROOT / "LiveEdge.java"],
                   cwd=work, check=True)
    subprocess.run([tool("java"), "-Xmx360m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                    "-Djava.io.tmpdir=.", "-cp", cp, "LiveEdge"], cwd=work, check=True)


def finals(folders, pending):
    paths = [p.resolve() for p in folders]
    require(1 <= len(paths) <= 8 and len(paths) == len(set(paths)), "Use distinct frozen trials")
    references = []
    for path in paths:
        for chunk in (SOURCE, RECEIVER):
            current = square(path, chunk)
            require((current.seed, current.time, current.difficulty) ==
                    (pending.seed, pending.time, pending.difficulty), f"Settings differ in {path}")
        references.append(current)
    return references


def replay(args):
    pending = trial(args.before.resolve())
    require(pending.center == (1036, 1013) and pending.seed == 12345 and pending.difficulty == "easy",
            "Expected a frozen 26.3 input centered on chunk (1036,1013)")
    references = finals(args.square or DEFAULT_TRIALS, pending)
    ids = registry(args.data)
    west = Grid(pending, SOURCE, ids)
    east = Grid(pending, RECEIVER, ids)
    require(not any(queues(west.root).values()) and not any(queues(east.root).values()),
            "Expected empty starting queues on both sides")
    inputs = dict(source=prepare(west), receiver=prepare(east))
    with tempfile.TemporaryDirectory(dir=STUDY) as tmp:
        work = Path(tmp)
        run_probe(work, inputs, args.jar)
        source = EdgeReplay(west, inputs["source"])
        source.replay(work / "source.tsv", inputs["source"])
        staged, data = handoff(source, east, inputs["receiver"])
        receiver = EdgeReplay(staged, data)
        receiver.replay(work / "receiver.tsv", data)
        verify_crossings(source, receiver)
    for reference in references:
        source.check(Grid(reference, SOURCE, ids))
        receiver.check(Grid(reference, RECEIVER, ids))
    original = dict(chunk=RECEIVER, marks=marks(east.root), cells=inputs["receiver"]["cells"],
                    **queues(east.root))
    return dict(version=3, data_version=JAVA_26_3.data_version, seed=pending.seed, time=pending.time,
                order=[SOURCE, RECEIVER], crossings=source.crossings, receiver_before=original,
                source=source.result(west), receiver=receiver.result(staged), verified_trials=len(references))


def generate(args):
    folder = args.out.resolve()
    require(BASE.resolve() in folder.parents and STUDY.resolve() in folder.parents and not folder.exists(),
            "Use a new output directory under test/runs/live263/edge-study")
    STUDY.mkdir(parents=True, exist_ok=True)
    result = replay(args)
    folder.mkdir(parents=True)
    with (folder / "edge.json").open("x", encoding="utf-8") as stream:
        json.dump(result, stream, separators=(",", ":"))
    print("Verified trials", result["verified_trials"], "crossing attempts", result["crossings"])
    for key in ("source", "receiver"):
        case = result[key]
        print(key, len(case["cells"]), "cells,", sum(map(len, case["marks"])), "marks,",
              len(case["reads"]), "reads,", len(case["writes"]), "attempted writes,",
              len(case["changes"]), "changes,", len(case["callbacks"]), "callbacks,",
              len(case["attempts"]), "requests,", len(case["final_block_ticks"]), "block ticks,",
              len(case["final_fluid_ticks"]), "fluid ticks")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, default=STUDY / "before/01-frozen")
    parser.add_argument("--out", type=Path, default=STUDY / "replay")
    parser.add_argument("--square", type=Path, action="append", help="stopped frozen 512-block trial")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    try:
        generate(parser.parse_args())
    except (OSError, ValueError, KeyError, TypeError, IndexError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 edge replay failed: {error}\n")


if __name__ == "__main__":
    main()
