"""Replay confined downward bubble columns against activated 26.3 square saves."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

import compare
from live263 import BASE, tool, unpack
from live263_activation import (
    DEFAULT_CASES, FACES, STORES, Grid, Trial, input_record, marks, orient, queues,
    registry, trial, unpack_offset,
)
from live263_check import require
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

DIRECTIONS = ("east", "west", "south", "north", "up", "down")


def square(folder, chunk, *, structures=False):
    plan = json.loads((folder.parent / "plan.json").read_text(encoding="utf-8"))
    run = json.loads((folder / "run.json").read_text(encoding="utf-8"))
    require(isinstance(structures, bool) and compare.release_for_plan(plan) == JAVA_26_3 and
            plan["structures"] is structures and
            plan["preset"] == "normal" and plan["dimension"] == "overworld" and plan["side"] == 512,
            f"Expected a pinned normal 26.3 square {'with' if structures else 'without'} structures at {folder}")
    require(folder.name in plan["trials"] and run["frozen"] is True and
            run["before"] == run["after"] and run["elapsed_ticks"] == 0,
            f"Expected a stopped frozen save at {folder}")
    x, z = chunk
    (left, right), (top, bottom) = plan["area"]
    require(left <= x <= right and top <= z <= bottom and
            any(a <= x <= c and b <= z <= d
                for a, b, c, d in (batch["chunks"] for batch in run["batches"])),
            f"Chunk {chunk} was not requested in {folder}")
    world = folder / "world"
    compare.check_settings(world, plan, JAVA_26_3)
    center = tuple(v // 16 for v in plan["center"])
    return Trial(world / "dimensions/minecraft/overworld/region", center, plan["seed"],
                 run["after"], plan["difficulty"])


def prepare(before):
    """Collect vertical source runs and shape neighbors from the pending side only."""
    data = input_record(before)
    cells = {tuple(c[:3]): c[3] for c in data["cells"]}
    water = before.ids["minecraft:water"]
    magma = before.ids["minecraft:magma_block"]
    for section, code in data["marks"]:
        x, y, z = unpack_offset(before.chunk, section, code)
        if cells[x, y, z] != water or cells[x, y - 1, z] != magma:
            continue
        while before.cell((x, y, z)) == water:
            for dx, dy, dz in FACES:
                pos = x + dx, y + dy, z + dz
                if pos not in cells:
                    require(len(cells) < 32768, "Sparse column budget exceeded")
                    cells[pos] = before.cell(pos)
            y += 1
    data["cells"] = [[*p, cells[p]] for p in sorted(cells)]
    return data


class Replay:
    def __init__(self, before, data):
        self.start = {tuple(c[:3]): c[3] for c in data["cells"]}
        self.states = dict(self.start)
        self.queue = queues(before.root)
        self.keys = {k: {tuple(t[:4]) for t in v} for k, v in self.queue.items()}
        self.packed = {k: [] for k in STORES}
        self.ids = before.ids
        self.callbacks = []
        self.changes = []
        self.attempts = []
        self.writes = []
        self.reads = []
        self.visit = -1
        self.expected = None

    def change(self, pos, fields):
        old, new, flags = map(int, fields)
        require(self.expected == (pos, new) and self.states[pos] == old and flags == 2,
                "Unexpected state mutation")
        require(old == self.ids["minecraft:water"] and new == self.ids["minecraft:bubble_column[drag=true]"],
                "Expected a source-water to dragging-bubble change")
        require(len(self.callbacks) == 6 * len(self.changes), "Incomplete callbacks")
        self.states[pos] = new
        self.changes.append([self.visit, *pos, old, new, flags])
        self.expected = None

    def callback(self, pos, fields):
        i = len(self.callbacks) % 6
        require(len(self.callbacks) // 6 + 1 == len(self.changes), "Callback without change")
        state, direction, flags, limit = fields
        last = self.changes[-1]
        expected = tuple(a + b for a, b in zip(last[1:4], FACES[i]))
        require(last[0] == self.visit and pos == expected and direction == DIRECTIONS[i],
                "Wrong shape callback order")
        require(self.states[pos] == int(state) and (int(flags), int(limit)) == (2, 511),
                "Invalid callback state, flags or depth")
        self.callbacks.append([self.visit, *pos, int(state), direction, int(flags), int(limit)])

    def schedule(self, pos, fields):
        name, delay, order, added, priority = fields
        fluid = name == "minecraft:water"
        require((name, int(delay), int(priority)) in
                {("minecraft:water", 5, 0), ("minecraft:gravel", 2, 0),
                 ("minecraft:sand", 2, 0), ("minecraft:bubble_column", 5, 0)}, "Unexpected tick")
        queue = "fluid_ticks" if fluid else "block_ticks"
        key = (name, *pos)
        first = key not in self.keys[queue]
        require(int(order) == len(self.attempts) and int(added) == first, "Invalid first-wins queue")
        tick = [name, *pos, int(delay), int(priority)]
        if first:
            self.keys[queue].add(key)
            self.queue[queue].append(tick)
        self.attempts.append([self.visit, fluid, first, tick])

    def replay(self, trace, data):
        lines = trace.read_text(encoding="utf-8").splitlines()
        require(lines and lines.pop() == "resolved", "Incomplete mutable probe")
        entries = data["marks"]
        for line in lines:
            n, kind, x, y, z, *fields = line.split("\t")
            pos = tuple(map(int, (x, y, z)))
            if kind == "mark":
                self.visit += 1
                require(self.visit < len(entries), "Extra mark")
                section, code = entries[self.visit]
                origin = unpack_offset((data["x"], data["z"]), section, code)
                require(pos == origin and list(map(int, fields[1:])) == [section, code],
                        "Out-of-order mark")
            require(int(n) == self.visit + 1 and (self.visit >= 0 or kind in STORES),
                    "Invalid visit index")
            require(self.expected is None or kind == "write", "Missing expected write")
            if kind in ("mark", "read"):
                require(int(fields[0]) == self.states[pos], f"Inconsistent live read at {pos}")
                if kind == "read":
                    self.reads.append([self.visit, *pos])
            elif kind == "attempt":
                target, flags = map(int, fields)
                require(flags == 2, "Incorrect write flags")
                self.writes.append([self.visit, *pos, target, flags])
                if target != self.states[pos]:
                    self.expected = (pos, target)
            elif kind == "write":
                self.change(pos, fields)
            elif kind == "callback":
                self.callback(pos, fields)
            elif kind == "schedule":
                self.schedule(pos, fields)
            else:
                require(kind in STORES, f"Unknown event {kind}")
                name, delay, priority = fields
                self.packed[kind].append([name, *pos, int(delay), int(priority)])
        require(self.visit + 1 == len(entries) and self.expected is None, "Incomplete replay")
        require(len(self.callbacks) == len(self.changes) * 6, "Incomplete callbacks")
        require(self.queue == self.packed, "Packed JVM queues disagree with observed requests")

    def check(self, after):
        for pos, state in self.states.items():
            require(after.cell(pos) == state, f"State mismatch in {after.source.region} at {pos}")
        require(not any(marks(after.root)), f"Unprocessed marks at {after.chunk}")
        require(queues(after.root) == self.packed, f"Saved queue mismatch at {after.chunk}")

    def result(self, before):
        return dict(version=2, data_version=5023, seed=before.source.seed, chunk=list(before.chunk),
                    time=before.source.time, resolved=True,
                    cells=[[*p, self.start[p], self.states[p]] for p in sorted(self.states)],
                    marks=marks(before.root), **queues(before.root),
                    **{"final_" + k: v for k, v in self.packed.items()},
                    reads=self.reads, writes=self.writes, attempts=self.attempts,
                    changes=self.changes, callbacks=self.callbacks)


def run_probe(work, cases, jar):
    cp = unpack(jar.read_bytes(), work)
    subprocess.run([tool("javac"), "-J-Xmx180m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
                    "-J-Djava.io.tmpdir=.", "-proc:none", "-cp", cp, "-d", ".",
                    ROOT / "LiveStatus.java", ROOT / "LiveActivation.java", ROOT / "LiveBubble.java"],
                   cwd=work, check=True)
    subprocess.run([tool("java"), "-Xmx430m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                    "-Djava.io.tmpdir=.", "-cp", cp, "LiveBubble", *cases], cwd=work, check=True)


def window_cases(pilot, east, offset, west):
    require([t.center for t in (pilot, east, offset, west)] ==
            [(1024, 1024), (1025, 1024), (1026, 1024), (1023, 1024)],
            "Expected the pilot, east, offset and west single-chunk trials")
    cases = {}
    for x, pending in zip(range(1023, 1026), (east, offset, west)):
        for z in range(1023, 1026):
            chunk = x, z
            before, after = orient(pending, pilot, chunk)
            cases[chunk] = before, [after]
    return cases


def select_cases(args):
    if args.window:
        pilot = trial(args.pilot.resolve())
        offset = trial(args.offset.resolve())
        require(not args.square, "Window activation uses the pilot as its final observation")
        return window_cases(pilot, trial(args.east.resolve()), offset, trial(args.west.resolve()))
    folders = [p.resolve() for p in args.square] if args.square else [BASE / "full-one/01-frozen"]
    require(1 <= len(folders) <= 8 and len(folders) == len(set(folders)), "Duplicate or too many squares")
    if args.stone:
        east = trial(args.east.resolve())
        require(east.center == (1025, 1024), "Expected the eastern pilot for the stone controls")
        return {chunk: (east, [square(path, chunk) for path in folders])
                for chunk in ((1027, 1022), (1027, 1023))}
    pilot = trial(args.pilot.resolve())
    if args.sand:
        chunk = (1023, 1026)
        require(pilot.center == (1024, 1024), "Expected the pending sand control in the center pilot")
        return {chunk: (pilot, [square(path, chunk) for path in folders])}
    offset = trial(args.offset.resolve())
    return {chunk: (orient(pilot, offset, chunk)[0], [square(path, chunk) for path in folders])
            for chunk in DEFAULT_CASES}


def generate(args):
    mode = next((m for m in ("window", "sand", "stone") if getattr(args, m)), None)
    default = f"bubble-{mode}" if mode else "bubble"
    folder = (args.out or BASE / default).resolve()
    require(BASE.resolve() in folder.parents and not folder.exists(),
            "Use a new output directory under test/runs/live263")
    cases = select_cases(args)
    ids = registry(args.data)
    folder.parent.mkdir(parents=True, exist_ok=True)
    results = {}
    with tempfile.TemporaryDirectory(dir=folder.parent) as tmp:
        work = Path(tmp)
        inputs = {}
        for chunk, (pending, finals) in cases.items():
            name = f"{chunk[0]}.{chunk[1]}"
            before = Grid(pending, chunk, ids)
            data = prepare(before)
            inputs[name] = before, data, finals
            (work / (name + ".json")).write_text(json.dumps(data), encoding="utf-8")
        run_probe(work, inputs, args.jar)
        for name, (before, data, finals) in inputs.items():
            replay = Replay(before, data)
            replay.replay(work / (name + ".tsv"), data)
            for final in finals:
                start = before.source
                require((start.seed, start.time, start.difficulty) ==
                        (final.seed, final.time, final.difficulty), f"Settings differ at {final.region}")
                replay.check(Grid(final, before.chunk, ids))
            results[name] = replay.result(before)
    if args.stone:
        for name, rock in (("1027.1022", "tuff"), ("1027.1023", "deepslate_iron_ore")):
            case = results[name]
            require(any(case["marks"]) and not case["changes"] and not case["attempts"] and
                    any(c[3] == ids[f"minecraft:{rock}"] for c in case["cells"]),
                    f"Expected marked water near {rock} without mutations or scheduling")
    elif args.sand:
        require(any(tick[0] == "minecraft:sand" for tick in results["1023.1026"]["final_block_ticks"]),
                "No sand ticks exercised")
    else:
        require(any(case["changes"] for case in results.values()), "No real bubble transitions exercised")
    folder.mkdir()
    for name, case in results.items():
        with (folder / (name + ".json")).open("x", encoding="utf-8") as stream:
            json.dump(case, stream, separators=(",", ":"))
        print(name, len(case["cells"]), "cells", len(case["changes"]), "changes",
              len(case["callbacks"]), "callbacks", len(case["attempts"]), "tick requests")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pilot", type=Path, default=BASE / "mounted-pilot/01-frozen")
    parser.add_argument("--offset", type=Path, default=BASE / "activation-dev/offset/01-frozen")
    parser.add_argument("--square", type=Path, action="append",
                        help="activated frozen 512-block trial, repeat for additional checks")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--window", action="store_true",
                      help="use side trials as input and check nine final pilot chunks")
    mode.add_argument("--sand", action="store_true",
                      help="check sand at 1023,1026 from the pending pilot into a square")
    mode.add_argument("--stone", action="store_true",
                      help="check pending water near tuff and deepslate iron ore from the east pilot")
    parser.add_argument("--east", type=Path, default=BASE / "activation-dev/east/01-frozen")
    parser.add_argument("--west", type=Path, default=BASE / "activation-dev/west/01-frozen")
    parser.add_argument("--out", type=Path, help="new directory under test/runs/live263")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    try:
        generate(parser.parse_args())
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 bubble replay failed: {error}\n")


if __name__ == "__main__":
    main()
