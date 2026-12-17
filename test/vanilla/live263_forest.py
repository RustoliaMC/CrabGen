"""Replay one stock 26.3 forest slot with two possible source orders and a single-source control.

The probe runs without a server or game ticks. Other features and source
chunks outside this experiment can affect the final save.
"""

import argparse
from collections import Counter
from itertools import groupby
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from typing import NamedTuple
import zipfile

import numpy as np

import compare
from live263 import BASE, tool, unpack
from live263_bubble import square
from live263_check import digest, entry, files, header, require
from live263_window import decode, owner_file, registry
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

OUTPUT = BASE / "forest"
SCENES = {"alone": [-14], "together": [-15, -14], "reversed": [-14, -15]}
DRAWS = {"alone": {-14: 3944}, "together": {-15: 4732, -14: 3952},
         "reversed": {-14: 3944, -15: 5499}}
REGION_READS = {"alone": {-14: 3260}, "together": {-15: 3264, -14: 2368},
                "reversed": {-14: 3260, -15: 3508}}
SOUTH_FIRST = {"first": [140, 4], "second": [0, 0], "north": [33698, 0]}
NORTH_FIRST = {"first": [33703, 0], "second": [140, 6], "north": [140, 5]}
SLOT = "minecraft:trees_birch_and_oak_leaf_litter"
COLUMNS = {"first": (57, 78, -223), "second": (62, 79, -215), "north": (55, 78, -225)}
ORIGINS = [(0, x, z) for z in range(-16, -12) for x in range(2, 5)]
# Both source columns and the eastern receiver of the second southern crown.
TICK_OWNERS = ((3, -15), (3, -14), (4, -14))


def chunk(pos):
    return pos[0] // 16, pos[2] // 16


def index(pos):
    x, y, z = pos
    require(-64 <= y < 320, f"Outside vertical range at {pos}")
    return (y + 64) * 256 + z % 16 * 16 + x % 16


def ground(folder, baseline):
    require((folder / "blocks.tsv").stat().st_size <= 8 * 1024 * 1024, "Unexpected state table")
    require((folder / "biomes.tsv").stat().st_size <= 8192, "Unexpected biome table")
    for name in ("blocks.tsv", "biomes.tsv"):
        require((folder / name).read_bytes() == (baseline / name).read_bytes(), f"{name} mismatch")
    truth = {}
    for key, fields in files(baseline, "zero"):
        if key in ORIGINS:
            truth[key] = fields
            if len(truth) == len(ORIGINS):
                break
    require(len(truth) == 12, "Incomplete 26.3 seed zero controls")
    for scene in SCENES:
        with (folder / f"{scene}.bin").open("rb") as raw, \
                (folder / f"{scene}.live.bin").open("rb") as live, \
                (folder / f"{scene}.zoom.bin").open("rb") as zoom:
            header(raw, len(ORIGINS))
            for key in ORIGINS:
                observed = entry(raw, zoom, live, key)
                fields = ("blocks", "quarts", "zoom", "flags", "heights")
                for field, a, b in zip(fields, truth[key][:-1], observed[:-1], strict=True):
                    require(np.array_equal(a, b), f"{scene} input {field} at {key}")
                require(truth[key][-1] == observed[-1], f"{scene} input marks at {key}")
            require(not any(f.read(1) for f in (raw, live, zoom)), f"Trailing data in {scene}")
    return {(x, z): value for (_, x, z), value in truth.items()}


def columns(read):
    """Return [state ID, consecutive vertical oak logs] at each potential root."""
    roots = {}
    for key, pos in COLUMNS.items():
        x, y, z = pos
        height = 0
        while read((x, y + height, z)) == 140:
            height += 1
        roots[key] = [read(pos), height]
    return roots


def replay(path, controls, sources):
    overlay = {}
    trace = {}
    rows = []
    draws = {}
    region = {}
    source = None
    last = 0

    def read(pos):
        return overlay[pos] if pos in overlay else int(controls[chunk(pos)][0][index(pos)])

    require(0 < path.stat().st_size <= 2 * 1024 * 1024, f"Unexpected trace size {path}")
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.split()
        require(len(parts) >= 2, "Missing trace fields")
        if parts[0] == "source":
            require(len(parts) == 7, "Invalid source row")
            require(source is None and parts[1] == "3" and parts[3:6] == ["9", "28", SLOT], line)
            seeds = {"-15": "-6998474136181851680", "-14": "-6645421494210030480"}
            require(seeds.get(parts[2]) == parts[6], line)
            source = int(parts[2])
            last = 0
            rows = []
        elif parts[0] == "end":
            require(len(parts) == 4 and source is not None and int(parts[2]) >= last
                    and parts[1] == "true" and int(parts[3]) >= 0, line)
            require(source not in trace, "Unexpected duplicate source")
            trace[source] = rows
            draws[source] = int(parts[2])
            region[source] = int(parts[3])
            source = None
        else:
            count = int(parts[0])
            require(len(parts) >= 6 and source is not None and last <= count, f"Unexpected draw/row {line}")
            last = count
            pos = tuple(map(int, parts[2:5]))
            cx, cz = chunk(pos)
            require(chunk(pos) in controls and abs(cz - source) <= 1 and abs(cx - 3) <= 1
                    and -64 <= pos[1] < 320, f"Out of bounds {pos}")
            event = parts[1]
            if event == "write":
                old, new, flags = map(int, parts[5:])
                require(0 <= new < 35723 and flags == 19, line)
                require(read(pos) == old, f"Old state mismatch {line} != {read(pos)}")
                overlay[pos] = new
            elif event in ("OCEAN_FLOOR", "WORLD_SURFACE", "MOTION_BLOCKING_NO_LEAVES"):
                x, y, z = pos
                require([read((x, y - 1, z)), read(pos)] == list(map(int, parts[5:])), line)
            elif event == "tick":
                require(parts[5:] == ["minecraft:oak_leaves", "1"] or
                        parts[5:] == ["minecraft:birch_leaves", "1"], line)
            else:
                require(event == "biome" and parts[5:] == ["minecraft:forest"]
                        and controls[chunk(pos)][2][index(pos)] == 22, f"Unexpected biome {line}")
            rows.append(line)
    require(list(trace) == sources and source is None, f"Unexpected order {path}")
    summary = {"draws": draws, "region_random_requests": region, "columns": columns(read),
               "requests": {z: dict(Counter(e.split()[1] for e in es)) for z, es in trace.items()}}
    return trace, summary


def check_paths(traces):
    """A one-block gap exceeds depth zero before the height and biome modifiers."""
    isolated = traces["alone"][-14]
    north, south = traces["together"][-15], traces["together"][-14]
    require(isolated == traces["reversed"][-14], "Isolated and south-first traces differ")
    require(isolated[:4] == [
        "3 OCEAN_FLOOR 57 78 -223 9 0", "3 WORLD_SURFACE 57 78 -223 9 0",
        "3 OCEAN_FLOOR 57 78 -223 9 0", "3 biome 57 78 -223 minecraft:forest"
    ], "Unexpected isolated 1st modifier pipeline")
    require("9 write 57 78 -223 0 140 19" in isolated, "Missing isolated first log")
    require("3156 write 55 78 -225 0 140 19" in north, "Missing earlier north log")
    require("3865 write 57 78 -223 0 33703 19" in north, "Missing earlier north litter")
    require(south[:6] == [
        "3 OCEAN_FLOOR 57 78 -223 9 33703", "3 WORLD_SURFACE 57 79 -223 33703 0",
        "5 OCEAN_FLOOR 62 79 -215 9 0", "5 WORLD_SURFACE 62 79 -215 9 0",
        "5 OCEAN_FLOOR 62 79 -215 9 0", "5 biome 62 79 -215 minecraft:forest"
    ], "Unexpected north-first modifier pipeline")
    require("11 write 62 79 -215 0 140 19" in south, "Missing second log")
    require("378 write 55 78 -225 0 33698 19" in isolated and
            "3150 OCEAN_FLOOR 55 80 -225 282 0" in traces["reversed"][-15] and
            "3150 WORLD_SURFACE 55 80 -225 282 0" in traces["reversed"][-15],
            "Unexpected reverse canopy")


def saves(owner, trials, data, controls):
    require(len({p.resolve() for p in trials}) == len(trials), "Duplicate stock save")
    tables = registry(data)
    results = {}
    queues = {}
    for label, directory in [("owner", owner), *[(f"stock_{i+1}", p) for i, p in enumerate(trials)]]:
        if directory is None:
            continue
        if label != "owner":
            source = square(directory, (3, -14))
            require(source.seed == 0, "Expected a frozen seed zero save")
        current = {}
        queues[label] = {}
        for c, fields in controls.items():
            if label == "owner":
                root = owner_file(directory, c)
            else:
                root = compare.read(source.region, *c)
            capture = decode(root, c, tables)
            require(np.array_equal(capture["biomes"], fields[1]), f"Different quarts at {c}")
            current[c] = capture["blocks"]
            if c in TICK_OWNERS:
                queues[label][c] = capture["block_ticks"]
        results[label] = current
    return results, queues, tables[2]


class TickRequest(NamedTuple):
    key: tuple[str, int, int, int]
    source_z: int
    draw: int
    delay: int


def tick_requests(trace):
    """Route validated requests by destination, keeping the first for each block ID and position."""
    seen = set()
    requests = {c: [] for c in TICK_OWNERS}
    for source_z, rows in trace.items():
        for row in rows:
            fields = row.split()
            if fields[1] != "tick":
                continue
            pos = tuple(map(int, fields[2:5]))
            dest = chunk(pos)
            key = (fields[5], *pos)
            if dest in requests and key not in seen:
                seen.add(key)
                requests[dest].append(TickRequest(key, source_z, int(fields[0]), int(fields[6])))
    return requests


def describe_run(requests, packed, span):
    """Report half-open indices and timing on each side of a key match separately."""
    length, request_start, saved_start = span
    part = requests[request_start:request_start + length]
    saved = packed[saved_start:saved_start + length]
    sources = []
    for z, group in groupby(part, key=lambda req: req.source_z):
        rows = list(group)
        sources.append({"chunk": [3, z], "first_draw": rows[0].draw, "last_draw": rows[-1].draw,
                        "keys": len(rows)})
    delays = Counter(req.delay for req in part)
    timings = Counter(row[4:] for row in saved)
    return {"requests": [request_start, request_start + length], "saved": [saved_start, saved_start + length],
            "sources": sources, "requested_delay_counts": sorted(delays.items()),
            "saved_delay_priority_counts": [[t, p, count] for (t, p), count in sorted(timings.items())]}


def tick_runs(requests, packed):
    """Find consecutive keys in the complete saved queue, including a run joining both sources.

    Keep unrelated saved events as gaps. Shared keys cannot attribute an event
    to a particular source outside these isolated histories.
    """
    positions = {event[:4]: i for i, event in enumerate(packed)}
    require(len(positions) == len(packed), "Duplicate packed block tick key")
    best = joined = (0, 0, 0)
    previous = None
    for i, req in enumerate(requests):
        at = positions.get(req.key)
        if at is None:
            previous = None
            continue
        if previous is None or at != previous + 1:
            start = i
        previous = at
        length = i + 1 - start
        if length > best[0]:
            best = (length, start, at + 1 - length)
        # Each source occurs exactly once in the verified transcript.
        if requests[start].source_z != req.source_z and length > joined[0]:
            joined = (length, start, at + 1 - length)
    witness = joined if joined[0] else best
    return {"distinct_requests": len(requests), "saved_count": len(packed),
            "longest": best[0], "longest_across_sources": joined[0],
            "witness": describe_run(requests, packed, witness) if witness[0] else None}


def measure(rows, begin, end, views, names):
    # Only writes from this attempt. Count one state per coordinate after distance updates.
    final = {}
    for line in rows:
        parts = line.split()
        if parts[1] == "write" and begin <= int(parts[0]) <= end:
            final[tuple(map(int, parts[2:5]))] = int(parts[6])
    totals = Counter()
    matched = {k: Counter() for k in views}
    for pos, state in final.items():
        name = names[state].split("[")[0]
        if name == "minecraft:oak_leaves":
            group = "oak_leaves" + str(chunk(pos))
        elif name in ("minecraft:oak_log", "minecraft:leaf_litter"):
            group = name.split(":")[1]
        else:
            continue
        totals[group] += 1
        for key, view in views.items():
            actual = int(view[chunk(pos)][index(pos)])
            matched[key][group] += int(names[actual].split("[")[0] == name if group.startswith("oak_leaves")
                                       else state == actual)
    return {"stock_attempt": totals, "matches": matched}


def inspect(folder, terrain, data, owner=None, trials=()):
    controls = ground(folder, terrain)
    summary = {"input_terrain_chunks": len(controls)}
    traces = {}
    for name, sources in SCENES.items():
        traces[name], summary[name] = replay(folder / f"{name}.txt", controls, sources)
        require(summary[name]["draws"] == DRAWS[name], f"Unexpected feature RNG usage for {name}")
        require(summary[name]["region_random_requests"] == REGION_READS[name],
                f"Unexpected region random access for {name}")
        expected = NORTH_FIRST if name == "together" else SOUTH_FIRST
        require(summary[name]["columns"] == expected, f"Unexpected final result for {name}")
    check_paths(traces)
    views, queues, names = saves(owner, trials, data, controls)
    requests = {scene: tick_requests(trace) for scene, trace in traces.items()}
    summary["tick_runs"] = {
        label: {scene: {str(c): tick_runs(rows[c], view[c]) for c in TICK_OWNERS}
                for scene, rows in requests.items()}
        for label, view in queues.items()
    }
    summary["saved_columns"] = {label: columns(lambda p: int(view[chunk(p)][index(p)]))
                                for label, view in views.items()}
    summary["attempts"] = {
        "alone_first": measure(traces["alone"][-14], 3, 794, views, names),
        "together_north": measure(traces["together"][-15], 3150, 3939, views, names),
        "together_second": measure(traces["together"][-14], 5, 796, views, names),
    }
    for name, group in summary["attempts"].items():
        expected = {
            "alone_first": {"oak_log": 4, "oak_leaves(3, -14)": 48,
                            "oak_leaves(3, -15)": 8, "leaf_litter": 30},
            "together_north": {"oak_log": 5, "oak_leaves(3, -15)": 34,
                               "oak_leaves(3, -14)": 19, "leaf_litter": 28},
            "together_second": {"oak_log": 6, "oak_leaves(3, -14)": 47,
                                "oak_leaves(4, -14)": 9, "leaf_litter": 30},
        }[name]
        require(group["stock_attempt"] == expected, f"Unexpected {name} material count")
    return summary


def manifest(folder):
    return {"version": JAVA_26_3.version, "data_version": JAVA_26_3.data_version,
            "server_sha256": JAVA_26_3.server, "inner_sha256": JAVA_26_3.inner,
            "seed": 0, "step": 9, "index": 28, "feature": SLOT, "game_ticks": 0,
            "traces_sha256": {name: digest(folder / f"{name}.txt") for name in SCENES}}


def new_directory(path):
    folder = path.resolve()
    require(BASE.resolve() in folder.parents and OUTPUT.resolve() in folder.parents
            and not folder.exists(), f"Use a fresh directory under {OUTPUT}")
    return folder


def capture(path, jar):
    folder = new_directory(path)
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder.parent) as temp:
        work = Path(temp)
        cp = unpack(jar.read_bytes(), work)
        subprocess.run([tool("javac"), "-J-XX:ActiveProcessorCount=1", "-J-Xmx384m",
                        "-proc:none", "-cp", cp, "-d", ".", ROOT / "LiveStatus.java",
                        ROOT / "LiveTerrain.java", ROOT / "LiveForest.java"],
                       cwd=work, check=True, stdout=sys.stderr)
        folder.mkdir()
        subprocess.run([tool("java"), "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                        "-Xmx1200m", "-Djava.util.concurrent.ForkJoinPool.common.parallelism=1",
                        "-cp", cp, "LiveForest", folder], cwd=work, check=True, stdout=sys.stderr)
    return folder


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUTPUT / "stock")
    parser.add_argument("--terrain", type=Path, default=BASE / "terrain",
                        help="prior live263 seed-zero terrain capture")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--owner", type=Path, help="optional directory of 26.3 owner NBT files")
    parser.add_argument("--stock", type=Path, nargs="+", default=[], help="optional frozen seed-zero squares")
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--verify", action="store_true", help="verify an existing capture without a JVM")
    args = parser.parse_args()
    try:
        folder = args.out.resolve() if args.verify else capture(args.out, args.jar)
        result = inspect(folder, args.terrain, args.data, args.owner, args.stock)
        marker = folder / "summary.json"
        if args.verify:
            require(json.loads(marker.read_text(encoding="utf-8")) == manifest(folder),
                    "Changed transcript or probe metadata")
        else:
            with marker.open("x", encoding="utf-8") as stream:
                json.dump(manifest(folder), stream, sort_keys=True, indent=2)
        print(json.dumps(result, indent=2))
    except (ValueError, KeyError, IndexError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 forest comparison failed: {error}\n")


if __name__ == "__main__":
    main()
