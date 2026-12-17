"""Check confined 26.3 post-processing against overlapping frozen controller saves."""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

import nbtlib
import numpy as np

import compare
from live263 import BASE, tool, unpack
from live263_check import require
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT, verify

STORES = ("block_ticks", "fluid_ticks")
DEFAULT_CASES = [(x, z) for x in (1024, 1026) for z in range(1023, 1026)]
DEFAULT_BUBBLE = (1026, 1023)
FACES = ((-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, -1, 0), (0, 1, 0))


def registry(data):
    info = verify(data, JAVA_26_3.version)
    require(info["reports"], "Expected a pinned 26.3 cache with reports")
    reports = json.loads((data / "reports/blocks.json").read_text(encoding="utf-8"))
    ids = {}
    for name, block in reports.items():
        default = next(s for s in block["states"] if s.get("default"))
        base = default.get("properties", {})
        for state in block["states"]:
            # The save may omit properties equal to the default.
            full = state.get("properties", {})
            changed = {k: v for k, v in full.items() if base.get(k) != v}
            for props in (changed, full):
                key = compare.state({"id": name, "properties": props})
                require(ids.setdefault(key, state["id"]) == state["id"], f"Ambiguous state {key}")
    return ids


@dataclass(frozen=True)
class Trial:
    region: Path
    center: tuple
    seed: int
    time: int
    difficulty: str

    def distance(self, chunk):
        return max(abs(x - y) for x, y in zip(self.center, chunk))


def trial(folder):
    plan = json.loads((folder.parent / "plan.json").read_text(encoding="utf-8"))
    run = json.loads((folder / "run.json").read_text(encoding="utf-8"))
    require(compare.release_for_plan(plan) == JAVA_26_3, "Expected pinned Java 26.3")
    require(folder.name in plan["trials"] and run["frozen"] is True and
            run["before"] == run["after"] and run["elapsed_ticks"] == 0,
            f"Expected a completed frozen trial at {folder}")
    require(plan["structures"] is False and plan["preset"] == "normal" and
            plan["dimension"] == "overworld" and plan["side"] == 16,
            "Expected one normal Overworld chunk with structures disabled")
    (x, x1), (z, z1) = plan["area"]
    require(x == x1 and z == z1 and [b["chunks"] for b in run["batches"]] == [[x, z, x, z]],
            "A single requested chunk is required to infer the activation ring")
    world = folder / "world"
    compare.check_settings(world, plan, JAVA_26_3)
    return Trial(world / "dimensions/minecraft/overworld/region", (x, z),
                 plan["seed"], run["after"], plan["difficulty"])


def orient(a, b, chunk):
    require((a.seed, a.time, a.difficulty) == (b.seed, b.time, b.difficulty),
            "Trial seed, time or difficulty mismatch")
    before, after = sorted((a, b), key=lambda t: t.distance(chunk), reverse=True)
    require(before.distance(chunk) == 2 and after.distance(chunk) <= 1,
            f"Expected one distance-two and one ticking sample for {chunk}")
    return before, after


class Grid:
    """Read only the central chunk and the individual neighbor sections requested."""

    def __init__(self, source, chunk, ids):
        self.source, self.chunk, self.ids = source, chunk, ids
        self.chunks, self.sections = {}, {}
        self.root = self.record(*chunk)
        require(self.root["Status"] == "minecraft:full" and self.root["LastUpdate"] == source.time,
                f"Expected a full chunk at the measured time in {source.region} {chunk}")

    def record(self, x, z):
        if (x, z) not in self.chunks:
            record = compare.read(self.source.region, x, z)
            require(record and record["DataVersion"] == JAVA_26_3.data_version and
                    (record["xPos"], record["yPos"], record["zPos"]) == (x, -4, z),
                    f"Missing or incompatible record in {self.source.region} at {x},{z}")
            self.chunks[x, z] = record
        return self.chunks[x, z]

    def cell(self, pos):
        x, y, z = pos
        require(-64 <= y < 320, f"Outside Overworld height at {pos}")
        key = x // 16, y // 16, z // 16
        if key not in self.sections:
            record = self.record(x // 16, z // 16)
            section, = [s for s in record["sections"] if s["Y"] == y // 16]
            palette = section["block_states"]
            require(all(compare.state(s) in self.ids for s in palette["palette"]),
                    f"Unknown 26.3 state at {key}")
            self.sections[key] = compare.unpack(palette, 4, self.ids)
        return int(self.sections[key][(y % 16) * 256 + (z % 16) * 16 + x % 16])


def unpack_offset(chunk, section, code):
    return chunk[0] * 16 + (code & 15), section * 16 + ((code >> 4) & 15), chunk[1] * 16 + (code >> 8)


def marks(root):
    rows = root["PostProcessing"]
    require(len(rows) == 24 and sum(map(len, rows)) <= 4096, "Unexpected post-processing size")
    require(all(isinstance(p, nbtlib.Short) and 0 <= p < 4096 for row in rows for p in row),
            "Invalid packed section offset")
    return [list(map(int, row)) for row in rows]


def queues(root):
    result = {}
    for store in STORES:
        ticks = [[str(t["i"]), *(int(t[k]) for k in "xyztp")] for t in root[store]]
        require(len(ticks) <= 4096 and len({tuple(t[:4]) for t in ticks}) == len(ticks),
                f"Unexpected or duplicate {store}")
        for _, x, y, z, _, priority in ticks:
            require((x // 16, z // 16) == (root["xPos"], root["zPos"]) and
                    -64 <= y < 320 and -3 <= priority <= 3, f"Invalid tick at {x},{y},{z}")
        result[store] = ticks
    return result


def halo(chunk, entries):
    positions = set()
    for section, code in entries:
        a, b, c = pos = unpack_offset(chunk, section, code)
        positions.add(pos)
        positions.update((a + dx, b + dy, c + dz) for dx, dy, dz in FACES)
    return positions


def input_record(grid):
    x, z = grid.chunk
    entries = [[s, p] for s, row in enumerate(marks(grid.root), -4) for p in row]
    initial = queues(grid.root)

    def pending(store):
        return [dict(zip(("id", "x", "y", "z", "delay", "priority"), tick)) for tick in initial[store]]

    return dict(x=x, z=z, time=grid.source.time, marks=entries, blocks=pending("block_ticks"),
                fluids=pending("fluid_ticks"),
                cells=[[*p, grid.cell(p)] for p in sorted(halo(grid.chunk, entries))])


def project(trace, before, after):
    """Validate the queue event sequence and compare every observed cell to both saves."""
    chunk = before.chunk
    rows = marks(before.root)
    visits = [(s, code) for s, row in enumerate(rows, -4) for code in row]
    initial = queues(before.root)
    final = queues(after.root)
    predicted = {k: list(v) for k, v in initial.items()}
    keys = {k: {tuple(t[:4]) for t in ticks} for k, ticks in initial.items()}
    packed = {k: [] for k in initial}
    states, attempts, reads, writes = {}, [], [], []
    active = 0
    resolved = True
    records = trace.read_text(encoding="utf-8").splitlines()
    require(records, "Empty probe output")
    outcome = records.pop()
    for line in records:
        n, kind, x, y, z, *values = line.split("\t")
        pos = tuple(map(int, (x, y, z)))
        if kind == "mark":
            active += 1
        require(int(n) == active and active <= len(visits) and resolved, "Invalid trace order")
        index = active - 1
        if kind in ("mark", "read"):
            require(active, "Read before first mark")
            state = before.cell(pos)
            require(int(values[0]) == state, f"Wrong JVM state at {pos}")
            states[pos] = [state, after.cell(pos)]
            if kind == "mark":
                section, code = visits[index]
                require([section, code] == list(map(int, values[1:])) and
                        pos == unpack_offset(chunk, section, code), "Wrong JVM mark")
            else:
                reads.append([index, *pos])
        elif kind == "attempt":
            target, flags = map(int, values)
            require(pos in states and flags == 2, "Invalid bubble-column write")
            resolved = states[pos][0] == target
            require(resolved or states[pos][1] == target, "Unverified replacement")
            writes.append([index, *pos, target, flags])
        elif kind == "schedule":
            name, delay, order, added, priority = values
            require(active and pos == unpack_offset(chunk, *visits[index]), "Schedule outside active mark")
            require((name, int(delay), int(priority)) in
                    {("minecraft:gravel", 2, 0), ("minecraft:water", 5, 0)},
                    "Unhandled scheduled tick")
            fluid = name == "minecraft:water"
            queue = "fluid_ticks" if fluid else "block_ticks"
            key = (name, *pos)
            accepted = key not in keys[queue]
            require(int(order) == len(attempts) and int(added) == accepted, "Invalid dedup event")
            tick = [name, *pos, int(delay), int(priority)]
            if accepted:
                keys[queue].add(key)
                predicted[queue].append(tick)
            attempts.append([index, fluid, accepted, tick])
        else:
            require(kind in packed, f"Unexpected event {kind}")
            name, delay, priority = values
            packed[kind].append([name, *pos, int(delay), int(priority)])
    if resolved:
        require(outcome == "resolved" and active == len(visits), "Incomplete activation")
        require(packed == predicted == final, f"Queue mismatch in {chunk}")
        require(all(a == b for a, b in states.values()), f"Reads differ across trials at {chunk}")
    else:
        require(outcome == "unresolved" and not any(packed.values()), "Unexpected partial publication")
        # Preserve all inputs even where the Java probe deliberately stopped at a real write.
        for pos in halo(chunk, visits) - states.keys():
            states[pos] = [before.cell(pos), after.cell(pos)]
    require(not any(marks(after.root)), "Pending marks in activated save")
    return dict(version=1, data_version=5023, seed=before.source.seed, chunk=list(chunk),
                time=before.source.time, resolved=resolved,
                cells=[[*p, *states[p]] for p in sorted(states)], marks=rows, **initial,
                **{"final_" + k: v for k, v in final.items()},
                reads=reads, writes=writes, attempts=attempts)


def run_probe(work, cases, jar):
    cp = unpack(jar.read_bytes(), work)
    subprocess.run([tool("javac"), "-J-Xmx180m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
                    "-J-Djava.io.tmpdir=.", "-proc:none", "-cp", cp, "-d", ".",
                    ROOT / "LiveStatus.java", ROOT / "LiveActivation.java"], cwd=work, check=True)
    subprocess.run([tool("java"), "-Xmx430m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                    "-Djava.io.tmpdir=.", "-cp", cp, "LiveActivation", *cases], cwd=work, check=True)


def generate(args):
    folder = args.out.resolve()
    require(BASE.resolve() in folder.parents and not folder.exists(),
            "Use a new output directory under test/runs/live263")
    a, b = trial(args.pilot.resolve()), trial(args.offset.resolve())
    chunks = [tuple(pos) for pos in args.chunk] if args.chunk else DEFAULT_CASES
    bubbles = {tuple(pos) for pos in args.bubble} if args.bubble else set()
    if not args.chunk:
        bubbles.add(DEFAULT_BUBBLE)
    require(1 <= len(chunks) <= 16 and len(chunks) == len(set(chunks)) and bubbles <= set(chunks),
            "Expected up to 16 distinct chunks, including each specified bubble control")
    ids = registry(args.data)
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder.parent) as tmp:
        work = Path(tmp)
        pairs = {}
        for chunk in chunks:
            name = f"{chunk[0]}.{chunk[1]}"
            pairs[name] = tuple(Grid(t, chunk, ids) for t in orient(a, b, chunk))
            raw = input_record(pairs[name][0])
            (work / (name + ".json")).write_text(json.dumps(raw), encoding="utf-8")
        run_probe(work, pairs, args.jar)
        results = {}
        for name, pair in pairs.items():
            result = project(work / (name + ".tsv"), *pair)
            require(result["resolved"] == (pair[0].chunk not in bubbles),
                    f"Unexpected mutation outcome in {name}")
            results[name] = result
    folder.mkdir()
    for name, result in results.items():
        with (folder / (name + ".json")).open("x", encoding="utf-8") as stream:
            json.dump(result, stream, separators=(",", ":"))
        print(name, "resolved" if result["resolved"] else "unresolved",
              sum(map(len, result["marks"])), "marks", len(result["attempts"]), "attempts")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pilot", type=Path, default=BASE / "mounted-pilot/01-frozen")
    parser.add_argument("--offset", type=Path, default=BASE / "activation-dev/offset/01-frozen")
    parser.add_argument("--out", type=Path, default=BASE / "activation")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--chunk", type=int, nargs=2, action="append", metavar=("X", "Z"),
                        help="select a chunk instead of the six pilot cases, repeatable")
    parser.add_argument("--bubble", type=int, nargs=2, action="append", metavar=("X", "Z"),
                        help="selected chunk expected to stop at a bubble-column mutation")
    try:
        generate(parser.parse_args())
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 activation probe failed: {error}\n")


if __name__ == "__main__":
    main()
