"""Extract a verified feature order for Java 26.3 frozen, single-ticket controls.

The server has already stopped. Capture reads the JFR with a JDK-only helper;
--verify rechecks retained records and the original saves without starting Java.
"""

import argparse
from collections import Counter
from dataclasses import dataclass
import hashlib
from itertools import combinations
import json
import os
from pathlib import Path
import subprocess
import tempfile

import nbtlib
import numpy as np

import compare
import live263_forest as forest
from check_live263 import cells, registry
from live263 import BASE, tool
from live263_activation import Trial, marks, queues
from live263_square import chunk_row
from live263_check import digest, files, require
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

STUDY = BASE / "forest-order"
TRIALS = ("01-frozen", "02-frozen")
TARGET = (3, -12)
SPAWN = (-2, 0)
# Radius reached around one FULL chunk. A forced ticket promotes its 5x5 to FULL.
STAGES = {"structure_starts": 11, "structure_references": 3, "biomes": 3,
          "terrain": 2, "features": 1, "initialize_light": 1, "light": 0, "spawn": 0, "full": 0}
WITNESSES = ((3, -15), (3, -14), (4, -14), (2, -11), (2, -12))


@dataclass(frozen=True)
class Control:
    target: tuple[int, int]
    spawn: tuple[int, int, int]
    seed: int
    structures: bool
    witnesses: tuple[tuple[int, int], ...]
    folder: str | None = None

    @property
    def spawn_chunk(self):
        return self.spawn[0] // 16, self.spawn[2] // 16

    @property
    def study(self):
        return BASE / self.folder if self.folder else STUDY


FOREST = Control(TARGET, (-32, 69, 0), 0, False, WITNESSES)
PAIRS = {"disk": ((1022, 1030), (1023, 1029)), "stone": ((1022, 1028), (1023, 1027)),
         "lapis": ((1021, 1030), (1022, 1029))}
CHAMBER = Control((1022, 1029), (96, 145, -32), 12345, True,
                  tuple(p for pair in PAIRS.values() for p in pair), "chamber-order")
SPRUCE = Control((1011, 1032), (96, 145, -32), 12345, False,
                 ((1011, 1031), (1011, 1032)), "spruce-order")


def square(center, radius):
    x, z = center
    return {(x + dx, z + dz) for dx in range(-radius, radius + 1)
            for dz in range(-radius, radius + 1)}


def distance(a, b=TARGET):
    return max(abs(a[0] - b[0]), abs(a[1] - b[1]))


@dataclass(frozen=True)
class Visit:
    pos: tuple[int, int]
    start: int
    duration: int
    thread: int

    @property
    def end(self):
        return self.start + self.duration


def parse(text, control=FOREST):
    """Events may be emitted out of order. Each status must cover both fresh dependency sets."""
    stages = {key: {} for key in STAGES}
    for row in text.splitlines():
        key, x, z, start, duration, thread = row.split("\t")
        stage = key.removeprefix("minecraft:")
        require(key.startswith("minecraft:") and stage in stages, f"Unexpected status {key}")
        pos = int(x), int(z)
        visit = Visit(pos, int(start), int(duration), int(thread))
        require(0 < visit.start < visit.end < 2**63 and visit.thread > 0, f"Invalid timing at {pos}")
        require(pos not in stages[stage], f"Repeated {stage} at {pos}")
        stages[stage][pos] = visit
    for stage, radius in STAGES.items():
        expected = square(control.spawn_chunk, radius) | square(control.target, radius + 2)
        require(stages[stage].keys() == expected, f"Missing or additional {stage} event")
    # Check that each previous layer's direct inputs had completed. This does
    # not require asynchronous stages for unrelated chunks to be serialized.
    for before, after in zip(STAGES, list(STAGES)[1:]):
        radius = STAGES[before] - STAGES[after]
        for event in stages[after].values():
            require(all(stages[before][p].end <= event.start for p in square(event.pos, radius)),
                    f"{after} started before {before} inputs completed at {event.pos}")
    return stages


def select(visits, control=FOREST):
    """Only sources with a one-chunk write halo disjoint from all external writers."""
    centers = square(control.target, 3)
    require(centers <= visits.keys(), "Incomplete feature window")
    require(all(distance(p, control.target) > 5 for p in visits.keys() - centers),
            "Another source can write to the 9x9 replay window")
    ordered = sorted((visits[p] for p in centers), key=lambda v: v.start)
    require(len({v.start for v in ordered}) == len(centers), "Ambiguous feature timestamps")
    for a, b in combinations(ordered, 2):
        if distance(a.pos, b.pos) <= 2:
            require(a.end <= b.start, f"Overlapping feature windows at {a.pos} and {b.pos}")
    return ordered


def order_bytes(visits):
    return "".join(f"{v.pos[0]} {v.pos[1]}\n" for v in visits).encode("ascii")


def sequence_stats(visits, control=FOREST):
    start = visits[0].start
    return {
        "centers": len(visits),
        "threads": sorted({v.thread for v in visits}),
        "start_ns": start,
        "span_ns": max(v.end for v in visits) - start,
        "min_adjacent_gap_ns": min(b.start - a.end for a, b in zip(visits, visits[1:])),
        "witnesses": {str(v.pos): dict(rank=i, offset_ns=v.start - start, duration_ns=v.duration)
                      for i, v in enumerate(visits) if v.pos in control.witnesses},
    }


def sequence_diff(a, b):
    left = [v.pos for v in a]
    right = {v.pos: i for i, v in enumerate(b)}
    flipped = [(x, y) for x, y in combinations(left, 2) if right[x] > right[y]]
    return {"changed_ranks": sum(right[p] != i for i, p in enumerate(left)),
            "reversed_pairs": len(flipped),
            "reversed_pairs_with_shared_chunks": sum(distance(x, y) <= 2 for x, y in flipped)}


def limited_read(path, limit):
    require(0 < path.stat().st_size <= limit, f"Unexpected file size at {path}")
    return path.read_bytes()


def metadata(folder, plan, control=FOREST):
    x, z = control.target
    require(compare.release_for_plan(plan) == JAVA_26_3 and plan["seed"] == control.seed
            and plan["structures"] is control.structures and plan["difficulty"] == "easy"
            and plan["preset"] == "normal" and plan["dimension"] == "overworld"
            and plan["center"] == [16 * x + 8, 16 * z + 8] and plan["side"] == 16
            and plan["area"] == [[x, x], [z, z]] and plan["trials"] == list(TRIALS)
            and [v for v in plan["command"] if v.startswith("-XX:ActiveProcessorCount=")]
            == ["-XX:ActiveProcessorCount=1"], "Expected the pinned single-ticket plan")
    run = json.loads(limited_read(folder / "run.json", 65536))
    batch, = run["batches"]
    require(run["frozen"] is True and run["elapsed_ticks"] == 0 and batch["chunks"] == [x, z, x, z]
            and run["before"] == run["after"] == batch["gametime"], f"Unexpected run in {folder}")
    world = folder / "world"
    compare.check_settings(world, plan, JAVA_26_3)
    level = nbtlib.load(world / "level.dat")["Data"]
    require(level["Time"] == run["after"] and level["spawn"]["dimension"] == "minecraft:overworld"
            and tuple(level["spawn"]["pos"]) == control.spawn, "Unexpected clock or spawn")
    return int(level["Time"]), int(level["LastPlayed"]), run["total_seconds"]


def extract(recording, control=FOREST):
    # Never inherit the controller's -XX:StartFlightRecording setting.
    env = {k: v for k, v in os.environ.items()
           if k not in {"JDK_JAVA_OPTIONS", "_JAVA_OPTIONS", "JAVA_TOOL_OPTIONS", "CLASSPATH"}}
    control.study.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=control.study) as temp:
        out = subprocess.check_output(
            [tool("java"), "-Xmx180m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
             "-Djava.io.tmpdir=.", ROOT / "FeatureEvents.java", recording],
            cwd=temp, env=env, timeout=60, text=True, encoding="utf-8")
    return out.encode("ascii")


def region_folder(folder):
    return folder / "world/dimensions/minecraft/overworld/region"


def check_structures(data, pos, control):
    if not control.structures:
        require(not data["starts"] and not data["References"], f"Unexpected structure at {pos}")
        return
    key = "minecraft:trial_chambers"
    x, z = control.target
    if pos == control.target:
        start = data["starts"][key]
        require(start["id"] == key and (start["ChunkX"], start["ChunkZ"]) == pos
                and len(start["Children"]) > 0, "Missing trial chamber start")
    if pos in control.witnesses:
        require((x | z << 32) in set(map(int, data["References"][key])), f"Missing chamber reference at {pos}")


def coverage(folder, stages, time, control=FOREST):
    """Validate the highest recorded status, coordinates and clock against each saved chunk."""
    region = region_folder(folder)
    strongest = {p: stage for stage, layer in stages.items() for p in layer}
    files = {region / f"r.{x // 32}.{z // 32}.mca" for x, z in strongest}
    require(set(region.glob("*.mca")) == files, "Unexpected Overworld region set")
    count = 0
    for path in files:
        require(8192 <= path.stat().st_size <= 16 * 1024**2, f"Unexpected size at {path}")
        locations = compare.region(path)[:4096]
        count += sum(any(locations[k:k + 4]) for k in range(0, 4096, 4))
    require(count == len(strongest), "Unexpected saved chunk count")
    for pos, stage in strongest.items():
        c = compare.read(region, *pos)
        require(c is not None and c["DataVersion"] == JAVA_26_3.data_version
                and (c["xPos"], c["zPos"]) == pos and c["yPos"] == -4
                and c["Status"] == "minecraft:" + stage and c["InhabitedTime"] == 0
                and 0 <= c["LastUpdate"] <= time, f"Unexpected saved metadata at {pos}")
        check_structures(c["structures"], pos, control)
        if distance(pos, control.target) <= 4:
            require(c["LastUpdate"] == time, f"Unexpected target update time at {pos}")
    return dict(Counter(strongest.values()))


def read_column(region, pos, tables):
    # The outer two rings retain proto statuses. Validate those in coverage()
    # rather than substituting minecraft:full to reuse a FULL-only decoder.
    root = compare.read(region, *pos)
    sections = {int(s["Y"]): s for s in root["sections"]}
    require(len(sections) == len(root["sections"]) and
            set(range(-4, 20)) <= sections.keys() <= set(range(-5, 21)),
            f"Missing or duplicate section at {pos}")
    return dict(blocks=cells(sections, "block_states", 4, 4096, tables[0]),
                biomes=cells(sections, "biomes", 1, 64, tables[1]),
                marks=marks(root), **queues(root))


def tick_diff(left, right):
    """Each queue is already checked for duplicate keys. Include delays and priority."""
    a = {tuple(row[:4]): row[4:] for row in left}
    b = {tuple(row[:4]): row[4:] for row in right}
    common = a.keys() & b.keys()
    return {"different_queues": int(left != right), "first_only": len(a.keys() - common),
            "second_only": len(b.keys() - common), "timing_changes": sum(a[k] != b[k] for k in common),
            "common_reordered": int([k for k in a if k in common] != [k for k in b if k in common])}


def differences(a, b):
    result = {"blocks": int(np.count_nonzero(a["blocks"] != b["blocks"])),
              "quart_biomes": int(np.count_nonzero(a["biomes"] != b["biomes"])),
              "different_mark_lists": int(a["marks"] != b["marks"])}
    for name in ("block_ticks", "fluid_ticks"):
        result.update({f"{name}_{key}": value for key, value in tick_diff(a[name], b[name]).items()})
    return result


def compare_saves(folders, data, control=FOREST):
    tables = registry(data)
    totals = {name: Counter() for name in ("target", "full", "sources", "window")}
    examples = {}
    probes = {name: {} for name in TRIALS}
    for p in sorted(square(control.target, 4)):
        a, b = [read_column(region_folder(folders[name]), p, tables) for name in TRIALS]
        delta = differences(a, b)
        for label, radius in zip(totals, (0, 2, 3, 4), strict=True):
            if distance(p, control.target) <= radius:
                totals[label].update(delta)
        if p in control.witnesses:
            examples[str(p)] = delta
            for name, column in zip(TRIALS, (a, b), strict=True):
                probes[name][p] = column["blocks"]
    if control != FOREST:
        return dict(totals=totals, witnesses=examples)
    roots = {}
    for name, lookup in probes.items():
        def block(pos):
            return int(lookup[forest.chunk(pos)][forest.index(pos)])
        roots[name] = dict(oak_columns=forest.columns(block), birch=[block((34, y, -176)) for y in range(89, 94)],
                           northern_leaf=block((34, 92, -177)))
    return dict(totals=totals, witnesses=examples, roots=roots)


def compare_owner(source, folder, data, control):
    """Compare a single captured owner against both separately verified ticket saves."""
    plan = json.loads(limited_read(source / "plan.json", 65536))
    sources = []
    for name in TRIALS:
        path = source / name
        time, _, _ = metadata(path, plan, control)
        sources.append(Trial(region_folder(path), control.target, control.seed, time, "easy"))
    tables = registry(data)
    labels = {"blocks": tables[2], "biomes": {i: name for name, i in tables[1].items()}}
    return chunk_row(folder, control.target, sources, tables, labels, structures=control.structures)


def forest_runs(source, folder, terrain):
    """Independently compare the northern receiver with all isolated source histories."""
    require(json.loads(limited_read(folder / "summary.json", 65536)) == forest.manifest(folder),
            "Changed isolated forest transcript or metadata")
    controls = forest.ground(folder, terrain)
    traces = {}
    for name, order in forest.SCENES.items():
        trace, stats = forest.replay(folder / f"{name}.txt", controls, order)
        require(stats["draws"] == forest.DRAWS[name] and stats["region_random_requests"] == forest.REGION_READS[name],
                f"Unexpected forest random usage for {name}")
        traces[name] = trace
    forest.check_paths(traces)
    north = (3, -15)
    requests = {scene: forest.tick_requests(trace)[north] for scene, trace in traces.items()}
    result = {}
    for name in TRIALS:
        root = compare.read(region_folder(source / name), *north)
        packed = list(map(tuple, queues(root)["block_ticks"]))
        result[name] = {scene: forest.tick_runs(rows, packed) for scene, rows in requests.items()}
    return result


def validate_paths(source, output, verify, control=FOREST):
    source, output = source.resolve(), output.resolve()
    require(BASE.resolve() in output.parents and control.study.resolve() in output.parents
            and source not in (output, *output.parents), f"Choose a separate output under {control.study}")
    if not verify:
        require(not output.exists(), f"Output already exists at {output}")
    return source, output


def inspect(source, output, data, verify=False, control=FOREST):
    source, output = validate_paths(source, output, verify, control)
    plan = json.loads(limited_read(source / "plan.json", 65536))
    folders = {name: source / name for name in TRIALS}
    report = {"version": 1, "plan_sha256": digest(source / "plan.json"), "trials": {}}
    exports, orders = {}, []
    previous_save = 0
    compare.region.cache_clear()
    for name, folder in folders.items():
        time, saved_ms, runtime = metadata(folder, plan, control)
        recording = folder / "events.jfr"
        require(0 < recording.stat().st_size <= 16 * 1024**2, f"Unexpected JFR size at {folder}")
        trace = Path(name) / "observed.tsv"
        raw = limited_read(output / trace, 2 * 1024**2) if verify else extract(recording, control)
        if (folder / "observed.tsv").exists():
            precomputed = limited_read(folder / "observed.tsv", 2 * 1024**2).decode("utf-8-sig")
            require(raw.decode("ascii").splitlines() == precomputed.splitlines(), "Different retained TSV")
        stages = parse(raw.decode("ascii"), control)
        all_events = [v for stage in stages.values() for v in stage.values()]
        # LastPlayed is in milliseconds. The controller rounds the enclosing
        # process lifetime to the nearest millisecond.
        first_ns = min(v.start for v in all_events)
        require(previous_save <= first_ns and saved_ms - first_ns // 1_000_000 <= runtime * 1000 + 2
                and max(v.end for v in all_events) < (saved_ms + 1) * 1_000_000,
                f"Event timestamps outside the sequential captures in {folder}")
        previous_save = saved_ms * 1_000_000
        visits = select(stages["features"], control)
        orders.append(visits)
        exports[trace] = raw
        exports[Path(name) / "order.txt"] = order_bytes(visits)
        report["trials"][name] = {
            "jfr_sha256": digest(recording), "run_sha256": digest(folder / "run.json"),
            "game_time": time, "event_count": len(all_events),
            "saved_statuses": coverage(folder, stages, time, control), "features": sequence_stats(visits, control),
            "region_sha256": {r.name: digest(r) for r in region_folder(folder).glob("*.mca")},
        }
    report["ordering"] = sequence_diff(*orders)
    report["saves"] = compare_saves(folders, data, control)
    report["export_sha256"] = {key.as_posix(): hashlib.sha256(value).hexdigest()
                               for key, value in exports.items()}
    exports[Path("summary.json")] = (json.dumps(report, sort_keys=True, indent=2) + "\n").encode("ascii")
    if verify:
        for key, value in exports.items():
            require(limited_read(output / key, 2 * 1024**2) == value, f"Changed evidence in {key}")
    else:
        output.mkdir(parents=True)
        for trial in TRIALS:
            (output / trial).mkdir()
        for key, value in exports.items():
            with (output / key).open("xb") as stream:
                stream.write(value)
    return dict(ordered_sources=[len(v) for v in orders], **report["ordering"],
                target=report["saves"]["totals"]["target"])


def rock_rows(before, south_first, north_first, ids):
    """All changes below Y 64, with X advancing fastest inside each Z row."""
    size = 128 * 256
    require(all(len(v) >= size for v in (before, south_first, north_first)), "Incomplete rock columns")
    changed = np.flatnonzero(south_first[:size] != north_first[:size]).tolist()
    pairs = Counter((int(south_first[i]), int(north_first[i])) for i in changed)
    require(changed and all(before[i] == ids["minecraft:stone"] for i in changed),
            "Expected differing positions on original stone")
    expected = {(ids[f"minecraft:{kind}"], ids["minecraft:granite"]) for kind in ("andesite", "diorite")}
    require(pairs.keys() <= expected, "Additional underground differences outside the rock control")
    x, z = (16 * axis for axis in TARGET)
    return "".join(f"{x + (i & 15)}\t{i // 256 - 64}\t{z + ((i >> 4) & 15)}\t"
                   f"{before[i]}\t{south_first[i]}\t{north_first[i]}\n" for i in changed).encode("ascii")


def rocks(source, evidence, data, terrain, output):
    """Require one observation of each order, regardless of trial name."""
    require(output.resolve().parent == STUDY.resolve() and not output.is_symlink(),
            "Keep the rock table directly in the forest-order directory")
    tables = registry(data)
    columns = {}
    for trial in TRIALS:
        order = (evidence / trial / "order.txt").read_text(encoding="ascii").splitlines()
        south_first = order.index("3 -11") < order.index("3 -12")
        require(south_first not in columns, "The two sources need to reverse order between trials")
        columns[south_first] = read_column(region_folder(source / trial), TARGET, tables)["blocks"]
    before = next((values[0] for key, values in files(terrain, "zero") if key == (0, *TARGET)), None)
    require(before is not None, "Missing seed-zero terrain control")
    rows = rock_rows(before, columns[True], columns[False], tables[0])
    if output.exists():
        require(limited_read(output, len(rows)) == rows, "The existing rock table differs")
    else:
        with output.open("xb") as stream:
            stream.write(rows)
    return dict(transitions=len(rows.splitlines()), sha256=hashlib.sha256(rows).hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    studies = parser.add_mutually_exclusive_group()
    studies.add_argument("--chamber", action="store_true", help="use the seed 12345 trial chamber control")
    studies.add_argument("--spruce", action="store_true", help="use the seed 12345 snowy spruce control")
    parser.add_argument("--source", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--verify", action="store_true", help="recheck the retained observations without Java")
    parser.add_argument("--owner", type=Path, help="compare a flat owner capture at the requested chunk")
    parser.add_argument("--forest", type=Path, help="also compare an existing isolated forest control during verification")
    parser.add_argument("--rocks", type=Path, help="write or verify a table of underground changes with --verify")
    parser.add_argument("--terrain", type=Path, default=BASE / "terrain", help="terrain baseline for --forest or --rocks")
    args = parser.parse_args()
    control = CHAMBER if args.chamber else SPRUCE if args.spruce else FOREST
    args.source = args.source or control.study / "one"
    args.out = args.out or control.study / "evidence"
    if control != FOREST and (args.forest or args.rocks):
        parser.error("--forest and --rocks apply only to the seed-zero control")
    if (args.forest or args.rocks or args.owner) and not args.verify:
        parser.error("--forest, --rocks and --owner require --verify")
    try:
        result = inspect(args.source, args.out, args.data, args.verify, control)
        if args.owner:
            result["owner"] = compare_owner(args.source, args.owner, args.data, control)
        if args.forest:
            result["northern_tick_runs"] = forest_runs(args.source.resolve(), args.forest, args.terrain)
        if args.rocks:
            result["rocks"] = rocks(args.source, args.out, args.data, args.terrain, args.rocks)
        print(json.dumps(result, sort_keys=True))
    except (ValueError, KeyError, IndexError, TypeError, OSError, subprocess.SubprocessError) as error:
        parser.exit(1, f"26.3 feature order check failed: {error}\n")


if __name__ == "__main__":
    main()
