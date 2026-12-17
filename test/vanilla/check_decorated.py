"""Audit Rust decoration trials offline and optionally reload isolated copies twice."""
import argparse
from collections import Counter
import hashlib
import io
import zlib
import json
import os
from pathlib import Path
import re
import tempfile

import nbtlib
import numpy as np

import compare
from vanilla import DIMENSIONS, ROOT, SHA256, Console, batches, bounds
from check_proto import GENERATION, require


BASE = ROOT.parent / "runs/decorated-dev"
DIM = Path("dimensions/minecraft/overworld")


def profile(world):
    generation = nbtlib.load(world / GENERATION)
    settings = generation["data"]
    seed = int(settings["seed"])
    require(generation["DataVersion"] == 5136, "Wrong trial profile")
    return seed, bool(settings["generate_structures"]), compare.overworld_preset(settings)


def audit(world):
    require(BASE.resolve() == BASE and world == world.resolve()
            and world.parent.parent.samefile(BASE) and world.name == "world"
            and re.fullmatch(r"run-\d+-\d+", world.parent.name),
            "Expected a fresh decorated_world fixture in test/runs/decorated-dev")
    level = nbtlib.load(world / "level.dat")["Data"]
    require(level["LevelName"] == "CrabGen decoration probe" and level["DataVersion"] == 5136,
            "Wrong level metadata")
    seed, structures, preset = profile(world)
    require(preset == "normal", "Expected default trial generator")
    require(seed in (0, 12345), "Wrong trial seed")
    first = -16 if seed == 0 else 1008
    audit_support(world, first)
    print(f"Seed {seed}, structures {structures}, chunks {first} through {first+31}", flush=True)
    return first


def stage_at(distance):
    if distance > 11:
        return None
    return "minecraft:" + ("full", "initialize_light", "terrain", "noise_biomes",
                           "structure_starts")[min(distance, 4)]


def audit_support(world, first):
    """A target-only control has no support. Otherwise require all eleven rings."""
    counts = Counter()
    for z in range(first - 11, first + 43):
        for x in range(first - 11, first + 43):
            radius = max(first - x, first - z, x - first - 31, z - first - 31)
            if radius < 1:
                continue
            chunk = compare.read(world / DIM / "region", x, z)
            if chunk is None:
                continue
            stage = stage_at(radius)
            require(chunk.get("status") == stage and chunk.get("DataVersion") == 5136
                    and (chunk.get("xPos"), chunk.get("zPos")) == (x, z),
                    f"Invalid partial status at {x},{z}")
            require("isLightOn" not in chunk and "entities" in chunk
                    and len(chunk["Heightmaps"]) == (6 if radius <= 2 else 0)
                    and len(chunk["sections"]) == 24
                    and all(("noise_biomes" in s) == (radius in (2, 3)) for s in chunk["sections"])
                    and all("keepPacked" not in b for b in chunk["block_entities"])
                    and compare.read(world / DIM / "entities", x, z) is None,
                    f"Wrong partial contents at {x},{z}")
            counts[stage] += 1
    require(not counts or counts == {"minecraft:terrain": 140, "minecraft:initialize_light": 132,
                                    "minecraft:noise_biomes": 148, "minecraft:structure_starts": 1472},
            f"Incomplete support rings {counts}")
    print("Partial records", counts, flush=True)


def located(entries):
    """Index already canonicalized block entity compounds without erasing list order checks."""
    result = {}
    for entry in entries:
        fields = dict(entry)
        at = tuple(int(fields[key][1]) for key in "xyz")
        require(at not in result, f"Duplicate block entity at {at}")
        result[at] = entry
    return result


def compare_entities(totals, a, b):
    left, right = located(a), located(b)
    totals["generated"] += len(left)
    totals["reference"] += len(right)
    for key in left.keys() & right.keys():
        totals["common"] += 1
        if left[key] != right[key]:
            totals["unequal"] += 1


def compare_residents(totals, a, b):
    """Diagnose unambiguous matches without weakening the full list comparison."""
    def grouped(entries, side):
        result = {}
        for entry in entries:
            fields = dict(entry)
            kind = str(fields["id"][1])
            result.setdefault((kind, fields["Pos"]), []).append(fields)
            totals[f"{kind} {side}"] += 1
        return result

    left, right = grouped(a, "generated"), grouped(b, "reference")
    for at in left.keys() | right.keys():
        kind, _ = at
        before, after = left.get(at, []), right.get(at, [])
        if not before or not after:
            totals[f"{kind} generated only"] += len(before)
            totals[f"{kind} reference only"] += len(after)
        elif len(before) != 1 or len(after) != 1:
            totals[f"{kind} ambiguous positions"] += 1
        else:
            totals[f"{kind} pairs"] += 1
            for name in before[0].keys() | after[0].keys():
                if before[0].get(name) != after[0].get(name):
                    totals[f"{kind} differing {name}"] += 1


def planned_area(plan, seed, preset="normal"):
    require(plan.get("preset", "normal") == preset, "Wrong vanilla preset")
    require(plan["version"] == "26.4" and plan["sha256"] == SHA256
            and plan["data_version"] == 5136 and plan["seed"] == seed, "Wrong vanilla plan")
    x, z = plan["center"]
    area = [list(bounds(c, plan["side"])) for c in (x, z)]
    require(plan["area"] == area and all(0 <= b - a < 32 for a, b in area),
            "Unexpected or oversized planned bounds")
    return area


def circle_targets(plan):
    """Positive-area intersections with a disk in doubled block coordinates."""
    side = plan["side"]
    (west, east), (north, south) = plan["area"]
    cx, cz = (2 * value + side % 2 for value in plan["center"])

    def distance(center, chunk):
        return max(32 * chunk - center, center - 32 * (chunk + 1), 0)

    return {(x, z) for z in range(north, south + 1) for x in range(west, east + 1)
            if distance(cx, x) ** 2 + distance(cz, z) ** 2 < side ** 2}


def difference(world, reference, first, report, area=None, dimension="overworld", targets=None):
    layout = DIMENSIONS[dimension]
    if area is None:
        area = [[first, first + 31], [first, first + 31]]
    (west, east), (north, south) = area
    count = len(targets) if targets is not None else (east - west + 1) * (south - north + 1)
    require(profile(world) == profile(reference), "Generation settings differ")
    fields, transitions, coordinates = Counter(), Counter(), {}
    totals = Counter()
    entities, residents = Counter(), Counter()
    examples = []
    for z in range(north, south + 1):
        for x in range(west, east + 1):
            if targets is not None and (x, z) not in targets:
                excluded = compare.read(world / layout.directory / "region", x, z)
                radius = min(max(abs(x - i), abs(z - j)) for i, j in targets)
                require((excluded["status"] if excluded else None) == stage_at(radius),
                        f"Wrong corner dependency at {x},{z}")
                continue
            ids = {}
            left, a = compare.chunk(world, (x, z), 5136, ids, dimension)
            right, b = compare.chunk(reference, (x, z), 5136, ids, dimension)
            compare_entities(entities, a["block_entities"], b["block_entities"])
            compare_residents(residents, a["entities_raw"], b["entities_raw"])
            changed = [k for k in a.keys() | b.keys() if a.get(k) != b.get(k)]
            for name, values, target in zip(("blocks", "biomes"), left, right, strict=True):
                diff = np.flatnonzero(values != target)
                if diff.size:
                    changed.append(name)
                    totals[name] += int(diff.size)
                    names = list(ids)
                    for i in diff:
                        before, after = names[values[i]], names[target[i]]
                        transitions[f"{name} {before} -> {after}"] += 1
                        if len(examples) < 24:
                            y, h = divmod(int(i), 256)
                            examples.append([16 * x + h % 16, y + 16 * layout.sections.start, 16 * z + h // 16, before, after])
            if changed:
                fields.update(changed)
                coordinates[f"{x},{z}"] = sorted(changed)
    result = dict(first=first, area=area, dimension=dimension, chunks=count,
                  cells=count * layout.volume, blocks=totals["blocks"],
                  biomes=totals["biomes"], different_chunks=fields, transitions=transitions,
                  examples=examples, coordinates=coordinates, block_entities=entities, residents=residents)
    if targets is not None:
        result["selection"] = "circle"
        result["selected_chunks"] = sorted(targets)
    with report.open("x", encoding="utf8") as out:
        json.dump(result, out, indent=2, sort_keys=True)
    print("Comparison", report, totals, fields, "block entities", entities, flush=True)
    return result


def counter(x, z, area):
    (west, east), (north, _) = area
    return 987654321 + (x - west) + (z - north) * (east - west + 1)


def witness(file, area, targets=None):
    """Tag each terrain record in the copy to detect silent regeneration."""
    (west, east), (north, south) = area
    rx, rz = map(int, file.stem.split(".")[1:])
    raw = bytearray(8192)
    for z in range(rz * 32, (rz+1) * 32):
        for x in range(rx * 32, (rx+1) * 32):
            chunk = compare.read(file.parent, x, z)
            if chunk is None:
                continue
            if (west <= x <= east and north <= z <= south
                    and (targets is None or (x, z) in targets)):
                chunk["InhabitedTime"] = nbtlib.Long(counter(x, z, area))
            buf = io.BytesIO()
            chunk.write(buf)
            body = b"\x02" + zlib.compress(buf.getvalue())
            record = len(body).to_bytes(4, "big") + body
            sectors = (len(record) + 4095) // 4096
            require(sectors <= 255, "External data in witness")
            slot = 4 * (x % 32 + 32 * (z % 32))
            raw[slot:slot+4] = (len(raw)//4096 * 256 + sectors).to_bytes(4, "big")
            raw.extend(record.ljust(sectors * 4096, b"\0"))
    return raw


def check_log(log):
    for line in log.read_text(encoding="utf8").splitlines():
        # OSHI occasionally logs this Windows performance-counter failure
        # before any save is opened. Keep it visible in the trial transcript.
        if re.fullmatch(r"\[\d\d:\d\d:\d\d\] \[ServerMain/ERROR\]: "
                        r"Failed to enumerate Processes\. Error code: 0", line):
            print("Host diagnostics:", line, flush=True)
            continue
        require(not re.search(r"/ERROR|/FATAL|recovering|corrupt|failed to (?:read|load|save)|upgrading",
                              line, re.I), f"Inspect stock log {log}: {line}")


def launch(folder, command, seed, area, iteration, dimension):
    (_, east), (north, _) = area
    server = Console(folder, command)
    try:
        server.wait(r"Done \(", 180)
        server.send("tick freeze")
        server.wait("The game is frozen", 15)
        server.send("seed")
        require(int(server.wait(r"Seed: \[?(-?\d+)", 20)[1]) == seed, "Seed fallback")
        before = server.clock()
        for i, batch in enumerate(batches(area)):
            server.load(i, *batch, dimension=dimension)
        # Explicitly request a neighbor as well. The first load can already
        # have generated it while satisfying the border dependencies.
        server.load(4, east + 1, north, east + 1, north, dimension=dimension)
        server.send("save-all flush")
        server.wait("Saved the game", 120)
        require(before == server.clock(), "Unexpected gameplay ticks")
    finally:
        server.close()
    log = folder / f"start-{iteration}.log"
    server.path.rename(log)
    check_log(log)


def trial(source, folder, area, args, dimension, targets=None):
    selected = DIMENSIONS[dimension].directory / "region"
    (west, east), (north, south) = area
    spawn = compare.canonical(nbtlib.load(source / "level.dat")["Data"]["spawn"])
    require(hashlib.sha256(args.jar.read_bytes()).hexdigest() == SHA256, "Wrong 26.4 JAR")
    world = folder / "world"
    command = [args.java, "-XX:ActiveProcessorCount=3", "-Xmx3G", "-jar", args.jar.resolve(), "nogui"]
    files = [source/"level.dat", source/GENERATION]
    settings = [Path("data/minecraft/game_rules.dat")]
    settings.extend(layout.directory / "data/minecraft/world_border.dat" for layout in DIMENSIONS.values())
    settings = [path for path in settings if (source / path).exists()]
    files.extend(source / path for path in settings)
    for layout in DIMENSIONS.values():
        for store in ("region", "poi", "entities"):
            files.extend((source / layout.directory / store).glob("r.*.mca"))
    for file in files:
        require(file.resolve() == file and file.is_file(), f"Expected ordinary file {file}")
        target = world / file.relative_to(source)
        target.parent.mkdir(parents=True, exist_ok=True)
        body = (witness(file, area, targets) if args.witness and file.parent == source / selected
                else file.read_bytes())
        with target.open("xb") as out:
            out.write(body)
    level = nbtlib.load(source / "level.dat")["Data"]
    modes = {0: "survival", 1: "creative", 2: "adventure", 3: "spectator"}
    mode = modes[int(level["GameType"])]
    difficulty = level["difficulty_settings"]["difficulty"]
    require(difficulty in ("peaceful", "easy", "normal", "hard"), "Unexpected difficulty")
    hardcore = str(bool(level["difficulty_settings"]["hardcore"])).lower()
    (folder/"eula.txt").write_text("eula=true\n")
    (folder/"server.properties").write_text(
        "server-ip=127.0.0.1\nserver-port=0\nwhite-list=true\npause-when-empty-seconds=-1\n"
        f"gamemode={mode}\ndifficulty={difficulty}\nhardcore={hardcore}\n"
        "level-type=minecraft:normal\nlevel-seed=-9999\n")
    for iteration in (1, 2):
        print("Stock trial", folder, iteration, flush=True)
        launch(folder, command, profile(source)[0], area, iteration, dimension)
        compare.region.cache_clear()
        require(compare.canonical(nbtlib.load(world / GENERATION)) ==
                compare.canonical(nbtlib.load(source / GENERATION)), "Generation settings changed")
        current = nbtlib.load(world / "level.dat")["Data"]
        require(compare.canonical(current["spawn"]) == spawn, "Global spawn changed")
        for key in ("GameType", "difficulty_settings", "allowCommands"):
            require(compare.canonical(current[key]) == compare.canonical(level[key]), f"{key} changed")
        for path in settings:
            require(compare.canonical(nbtlib.load(world / path)) ==
                    compare.canonical(nbtlib.load(source / path)), f"{path} changed")
        compare.chunk(world, (east + 1, north), 5136, {}, dimension)
        for z in range(north, south + 1):
            for x in range(west, east + 1):
                terrain = compare.read(world / selected, x, z)
                require(terrain.get("isLightOn") == 1, f"Unlit {x},{z}")
                if args.witness and (targets is None or (x, z) in targets):
                    require(terrain["InhabitedTime"] == counter(x, z, area), f"Discarded {x},{z}")
        difference(source, world, None, folder / f"after-{iteration}.json", area, dimension, targets)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("world", type=Path)
    parser.add_argument("reference", type=Path, help="Stopped trial of the same profile")
    plans = parser.add_mutually_exclusive_group()
    plans.add_argument("--offline-plan", type=Path,
                       help="Use a vanilla plan.json for an offline comparison without launching Java")
    plans.add_argument("--reload-plan", type=Path,
                       help="Compare and reload an isolated copy of a CLI trial using plan.json")
    parser.add_argument("--exact", action="store_true", help="Fail if any compared fields differ")
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.4server.jar")
    parser.add_argument("--java", default=str(Path(os.environ["JAVA_HOME"]) / "bin/java")
                        if "JAVA_HOME" in os.environ else "java")
    parser.add_argument("--accept-eula", action="store_true",
                        help="Accept https://www.minecraft.net/eula and run stock on a private copy")
    parser.add_argument("--witness", action="store_true",
                        help="Set distinct inhabited times in the copy and verify their survival")
    parser.add_argument("--circle", action="store_true",
                        help="Check the circular subset of the planned square and its partial corners")
    args = parser.parse_args()
    if args.circle and not (args.offline_plan or args.reload_plan):
        parser.error("--circle requires a plan")
    targets = None
    if args.witness and not args.accept_eula:
        parser.error("--witness requires --accept-eula")
    world = args.world.absolute()
    dimension = "overworld"
    if args.offline_plan or args.reload_plan:
        if args.offline_plan and (args.accept_eula or args.witness):
            parser.error("--offline-plan cannot run stock or change a witness copy")
        if args.reload_plan:
            if not args.accept_eula:
                parser.error("--reload-plan requires --accept-eula")
            require(BASE.resolve() == BASE and world == world.resolve() and world.parent == BASE
                    and re.fullmatch(r"cli-[a-zA-Z0-9_-]+", world.name),
                    "Expected test/runs/decorated-dev/cli-<name>")
            level = nbtlib.load(world / "level.dat")["Data"]
            require(level["DataVersion"] == 5136 and level["Time"] == 0
                    and level["LastPlayed"] == 0 and level["initialized"] == 1,
                    "Expected a fresh unplayed 26.4 trial")
        plan = json.loads((args.offline_plan or args.reload_plan).read_text(encoding="utf8"))
        dimension = plan.get("dimension", "overworld")
        require(dimension in DIMENSIONS, "Unknown dimension")
        seed, _, preset = profile(world)
        area = planned_area(plan, seed, preset)
        if args.circle:
            targets = circle_targets(plan)
            require(targets, "Empty circle")
        first = None
        BASE.mkdir(parents=True, exist_ok=True)
    else:
        first, area = audit(world), None
    folder = Path(tempfile.mkdtemp(prefix="comparison-", dir=BASE))
    result = difference(world, args.reference, first, folder / "offline.json", area, dimension, targets)
    if args.exact:
        require(not result["different_chunks"], "Unexpected repeatability differences")
    if args.accept_eula:
        trial(world, folder, area or [[first, first + 31]] * 2, args, dimension, targets)


if __name__ == "__main__":
    main()
