"""Constrained 26.3 water flow into one dry, same-chunk horizontal pocket.

This exercises the actual stock Level write and callbacks after a bounded
geometry check. It never runs FluidState.tick, ServerLevel or a game tick.
"""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

import numpy as np

import compare
from live263 import BASE, tool, unpack
from live263_activation import FACES, halo, marks, queues, unpack_offset
from live263_bubble import square
from live263_check import require
from live263_mushroom_edge import method
from live263_window import DEFAULT_TRIALS, decode, owner_file, registry
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

OUTPUT = BASE / "water-study"
CHUNK = (1027, 1031)
SOURCE = (16444, -24, 16502)
DIRECTIONS = ("west", "east", "north", "south")
WEST, EAST, NORTH, SOUTH, DOWN, UP = FACES
SPREAD = (DOWN, NORTH, EAST, SOUTH, WEST)
AIR, STONE, WATER, SHALLOW, DEEPSLATE = 0, 1, 89, 90, 33774
FLOW = "minecraft:flowing_water"
STILL = "minecraft:water"
TARGET = (16443, -24, 16502)
EAST_BASE = (16448, 8, 16499)
EAST_CHUNK = (1028, 1031)
LICHEN = (16432, 1, 16511)
MAGMA, BUBBLE = 16826, 18651
OPPOSITE = ("east", "west", "south", "north", "up", "down")


def add(p, delta):
    return tuple(a + b for a, b in zip(p, delta, strict=True))


def site(name, delta=WEST):
    natural = name == "natural"
    source = SOURCE if natural else (-8, -24, -8)
    target = add(source, delta)
    wall = DEEPSLATE if natural else STONE
    cells = {add(origin, face): wall for origin in (source, target) for face in FACES}
    cells[source] = WATER
    cells[target] = AIR
    cells[add(source, tuple(-a for a in delta))] = WATER
    cells[add(source, UP)] = cells[add(target, UP)] = AIR
    changed = {
        "source_drop": (add(source, DOWN), AIR),
        "two_exits": (add(source, NORTH), AIR),
        "pocket_drop": (add(target, DOWN), AIR),
        "open_side": (add(target, SOUTH), AIR),
        "two_sources": (add(target, WEST), WATER),
        "above": (add(target, UP), WATER),
        "occupied": (target, SHALLOW),
    }
    if name in changed:
        pos, state = changed[name]
        cells[pos] = state
    return dict(name=name, source=list(source), target=list(target),
                cells=[[*p, v] for p, v in sorted(cells.items())], prior=name == "prior")


def sites():
    yield site("natural")
    for name, delta in zip(DIRECTIONS, FACES[:4], strict=True):
        yield site(name, delta)
    for name in ("prior", "source_drop", "two_exits", "pocket_drop", "open_side",
                 "two_sources", "above", "occupied"):
        yield site(name)


def containing(p):
    return p[0] // 16, p[2] // 16


def index(p):
    x, y, z = p
    require(-64 <= y < 320, f"Outside world at {p}")
    return (y + 64) * 256 + z % 16 * 16 + x % 16


def lookup(chunks, pos):
    return int(chunks[containing(pos)]["blocks"][index(pos)])


def adjacent_column():
    return [add(EAST_BASE, (0, offset, 0)) for offset in range(5)]


def footprint(rows):
    # Include both the destination's second ring relative to SOURCE and
    # the separate five-cell neighbor column's complete shape halo.
    entries = [(i, value) for i, row in enumerate(rows, -4) for value in row]
    positions = halo(CHUNK, entries)
    for pos in [TARGET, *adjacent_column()]:
        positions.add(pos)
        positions.update(add(pos, face) for face in FACES)
    return positions


def load_owner(directory, tables):
    center = owner_file(directory, CHUNK)
    rows = marks(center)
    positions = footprint(rows)
    owners = {c: decode(owner_file(directory, c), c, tables) for c in set(map(containing, positions))}
    require((0, 896, *EAST_BASE) in owners[EAST_CHUNK]["posts"], "Missing east mark")
    require(not any(queues(center).values()), "Expected empty pending owner queues")
    return dict(chunk=list(CHUNK), marks=rows, **queues(center),
                cells=[[*p, lookup(owners, p)] for p in sorted(positions)],
                east_trigger=list(EAST_BASE), east_mark=[0, 896])


def local_control(column):
    require(column["chunk"] == list(CHUNK) and len(column["marks"]) == 24, "Invalid column")
    require(not column["block_ticks"] and not column["fluid_ticks"], "Unexpected prior work")
    rows = column["marks"]
    entries = [[i, value] for i, row in enumerate(rows, -4) for value in row]
    require(len(entries) == 21 and all(type(v) is int and 0 <= v < 4096 for _, v in entries),
            "Expected 21 packed marks")
    locations = [unpack_offset(CHUNK, *row) for row in entries]
    require(locations[1] == SOURCE and locations.count(SOURCE) == 1 and locations.count(LICHEN) == 2,
            "Unexpected source or lichen order")
    cells = {tuple(row[:3]): row[3] for row in column["cells"]}
    require(len(cells) == len(column["cells"]) == 115 and set(cells) == footprint(rows), "Wrong cell coverage")
    require(all(cells[x, y, z] == block for x, y, z, block in site("natural")["cells"]),
            "Unexpected natural source pocket")
    require(column["east_trigger"] == list(EAST_BASE) and column["east_mark"] == [0, 896],
            "Unexpected east trigger")
    expected = [MAGMA, *([WATER] * 5), STONE]
    require([cells[add(EAST_BASE, (0, y, 0))] for y in range(-1, 6)] == expected and
            [cells[add(p, WEST)] for p in adjacent_column()] == [STONE, WATER, WATER, WATER, STONE],
            "Different east column")
    # Run all other marks separately. No later control reads the changed cell.
    remaining = [row for i, row in enumerate(entries) if i != 1]
    surrounding = halo(CHUNK, remaining)
    require(TARGET not in surrounding, "Other mark depends on changed cell")
    return dict(x=CHUNK[0], z=CHUNK[1], time=731, marks=remaining,
                cells=[[*p, cells[p]] for p in sorted(surrounding)], blocks=[], fluids=[])


def frozen_views(paths, column, tables, owner=None):
    require(len(paths) == len({p.resolve() for p in paths}) == 4, "Expected four distinct frozen squares")
    changes = {TARGET: SHALLOW, **{p: BUBBLE for p in adjacent_column()}}
    cells = {tuple(row[:3]): row[3] for row in column["cells"]}
    before = decode(owner_file(owner, CHUNK), CHUNK, tables) if owner else None
    for path in paths:
        trial = square(path, CHUNK)
        require(trial.seed == 12345, "Expected a seed 12345 normal square")
        chunks = {c: decode(compare.read(trial.region, *c), c, tables) for c in set(map(containing, cells))}
        final = chunks[CHUNK]
        if before:
            expected = before["blocks"].copy()
            expected[index(TARGET)] = SHALLOW
            require(np.array_equal(final["blocks"], expected) and np.array_equal(final["biomes"], before["biomes"]),
                    f"Additional center block or biome difference in {path}")
        for p, initial in cells.items():
            require(lookup(chunks, p) == changes.get(p, initial), f"Unexpected saved state at {p} in {path}")
        require(not final["posts"] and not final["block_ticks"], f"Pending marks or block ticks in {path}")
        require([list(t) for t in final["fluid_ticks"]] == column["final_fluid_ticks"],
                f"Different final fluid ticks in {path}")


def validate_case(scene, trace):
    """Check raw one-cell events. No predicted marks or writes for excluded geometry."""
    require(trace["name"] == scene["name"], "Unexpected case name")
    require(0 < len(trace["events"]) <= 96, "Unexpected event count")
    cells = {tuple(row[:3]): row[3] for row in scene["cells"]}
    source, target = tuple(scene["source"]), tuple(scene["target"])
    require(len(cells) == 12 and all(containing(pos) == containing(target) for pos in cells),
            "Expected one dry pocket and both halos in a single chunk")
    accepted = scene["name"] in ("natural", "prior", *DIRECTIONS)
    require(trace["accepted"] is accepted, "Wrong eligibility")
    reads = set()
    prior = scene["prior"]
    ordered = []
    outlets = []
    for event in trace["events"]:
        kind, x, y, z, *values = event
        pos = x, y, z
        require(pos in cells, f"Read outside supplied cells at {pos}")
        if kind == "read":
            require(values == [cells[pos]], f"Wrong read at {pos}")
            reads.add(pos)
        elif kind == "outlet":
            outlets.append(pos)
            require(values == [cells[pos] in (AIR, SHALLOW)] and pos in reads, f"Unexpected outlet {pos}")
        elif kind == "write":
            require(accepted and pos == target and cells[target] == AIR and reads == cells.keys(),
                    "Missing prior read or unexpected write")
            cells[target] = SHALLOW
        if kind != "outlet" and (kind != "read" or ordered):
            ordered.append(event)
    require(trace["result"] == cells[target] and trace["events"] and
            trace["events"][-1] == ["read", *target, cells[target]], "Wrong final state")
    if not accepted:
        require(not ordered and not trace["packed"] and outlets and source in reads,
                "Missing checks or side effects in excluded case")
        return
    require(outlets == [add(source, face) for face in SPREAD], "Missing or reordered outlet checks")
    require(ordered == expected_events(source, target, cells, prior),
            f"Unexpected Level callback order for {scene['name']}")
    expected = [[FLOW, *target, 11, -1] if prior else [FLOW, *target, 5, 0], [STILL, *source, 5, 0]]
    require(trace["packed"] == expected, "Packed fluid queue mismatch")


def expected_events(source, target, cells, prior):
    """After stock slope checks, require both neighbor notification paths."""
    rows = [["flow", *target, 1000, 1, 7], ["write", *target, SHALLOW, 3, 512],
            ["schedule", *target, FLOW, 5, "onPlace", int(not prior)],
            ["read", *target, SHALLOW], ["notify", *target]]
    for face in (WEST, EAST, DOWN, UP, NORTH, SOUTH):
        pos = add(target, face)
        rows.append(["read", *pos, cells[pos]])
        if pos == source:
            below = add(pos, DOWN)
            rows.extend([["schedule", *pos, STILL, 5, "neighborChanged", 1],
                         ["read", *below, cells[below]]])
    for face, name in zip(FACES, OPPOSITE, strict=True):
        pos = add(target, face)
        rows.extend([["shape", *pos, name, 2, 511], ["read", *pos, cells[pos]]])
        if pos == source:
            rows.append(["schedule", *pos, STILL, 5, "updateShape", 0])
    rows.extend([["read", *target, SHALLOW], ["light", *target, True]])
    for label in ("WORLD_SURFACE", "OCEAN_FLOOR", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"):
        rows.append(["height", *target, label, False, label != "OCEAN_FLOOR"])
    below = add(source, DOWN)
    rows.extend([["read", *source, WATER], ["read", *below, cells[below]], ["read", *source, WATER],
                 ["attempt", *source, WATER, 2, 512], ["read", *add(source, UP), AIR],
                 ["read", *target, SHALLOW]])
    return rows


def local_queue(column, lines):
    """Audit the separate LiveActivation trace of every unaffected mark."""
    model = local_control(column)
    cells = {tuple(v[:3]): v[3] for v in model["cells"]}
    visits = model["marks"]
    queue = []
    count = attempts = unchanged = 0
    require(lines and lines[-1] == "resolved", "Unresolved local control")
    for row in lines[:-1]:
        n, event, x, y, z, *fields = row.split("\t")
        pos = int(x), int(y), int(z)
        require(pos in cells, f"Unexpected dependency at {pos}")
        if event == "mark":
            section, code = map(int, fields[1:])
            require(count < len(visits) and [section, code] == visits[count] and
                    pos == unpack_offset(CHUNK, section, code), "Unexpected mark")
            count += 1
        require(int(n) == count, "Invalid local visit")
        if event in ("read", "mark"):
            require(int(fields[0]) == cells[pos], f"Different initial cell at {pos}")
        elif event == "attempt":
            origin = unpack_offset(CHUNK, *visits[count - 1])
            require(pos in (origin, add(origin, UP)) and cells[pos] == WATER and
                    list(map(int, fields)) == [WATER, 2], "Expected unchanged-water attempt")
            unchanged += 1
        elif event == "schedule":
            require(count == 17 + attempts // 6 and pos == LICHEN and fields[0] == STILL and
                    list(map(int, fields[1:])) == [5, attempts, int(attempts == 0), 0],
                    "Unexpected local tick request")
            attempts += 1
        elif event == "fluid_ticks":
            queue.append([fields[0], *pos, *map(int, fields[1:])])
        else:
            raise ValueError(f"Additional local effect {row}")
    require(count == 20 and unchanged == 25 and attempts == 12 and queue == [[STILL, *LICHEN, 5, 0]],
            "Unexpected local visits or packed ticks")
    return queue


def check_dispatch(code):
    """Check pinned call edges only. A real fluid tick itself needs ServerLevel."""
    def chain(signature, names):
        body = method(code, signature)
        at = -1
        for name in names:
            at = next((pc for pc, op in body if pc > at and name + ":" in op), -1)
            require(at >= 0, f"Missing {name} in {signature}")
        return body

    chain(" void postProcessGeneration(", ["FluidState.tick", "BlockState.tick"])
    tick = chain(" void tick(net.minecraft.server.level.ServerLevel, net.minecraft.core.BlockPos, "
                 "net.minecraft.world.level.block.state.BlockState, net.minecraft.world.level.material.FluidState)",
                 ["FluidState.isSource", "getNewLiquid", "spread"])
    skip = [int(op.split()[1]) for _, op in tick if op.startswith("ifne ")]
    require(len(skip) == 1 and next(p for p, op in tick if "getNewLiquid:" in op) < skip[0]
            <= next(p for p, op in tick if "spread:" in op), "Source must skip recomputation")
    chain(" void spread(net.minecraft.server.level.ServerLevel", ["canMaybePassThrough", "FluidState.isSource",
                                                                  "spreadToSides"])
    chain(" void spreadToSides(", ["getDropOff", "getSpread", "spreadTo"])
    search = chain(" getSpread(net.minecraft.server.level.ServerLevel",
                   ["canMaybePassThrough", "getNewLiquid", "canHoldSpecificFluid", "isHole",
                    "getSlopeDistance", "FluidState.canBeReplacedWith", "Map.put"])
    require(search[0][1] == "sipush 1000", "Unexpected initial slope bound")
    chain(" getNewLiquid(net.minecraft.server.level.ServerLevel",
          ["canPassThroughWall", "FluidState.getAmount", "canConvertToSource", "getDropOff", "getFlowing"])
    chain(" void updateNeighborsAt(net.minecraft.core.BlockPos, net.minecraft.world.level.block.Block);",
          ["ExperimentalRedstoneUtils.initialOrientation", "updateNeighborsAt"])
    chain(" void updateNeighborsAt(net.minecraft.core.BlockPos, net.minecraft.world.level.block.Block,",
          ["CollectingNeighborUpdater.updateNeighborsAtExceptFromFacing"])


def dispatch(work):
    classes = ("world.level.chunk.LevelChunk", "world.level.material.FlowingFluid", "server.level.ServerLevel")
    code = subprocess.check_output(
        [tool("javap"), "-J-Xmx160m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
         "-J-Djava.io.tmpdir=.", "-p", "-c", "-cp", "server.jar", *("net.minecraft." + c for c in classes)],
        cwd=work, text=True, encoding="utf-8")
    check_dispatch(code)


def run(work, column, jar):
    cp = unpack(jar.read_bytes(), work)
    dispatch(work)
    source = Path(__file__).resolve().parent
    flags = ["-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC", "-Djava.io.tmpdir=.",
             "-Djava.util.concurrent.ForkJoinPool.common.parallelism=1"]
    subprocess.run([tool("javac"), "-J-Xmx300m", *("-J" + f for f in flags), "-proc:none",
                    "-cp", cp, "-d", ".", ROOT / "LiveStatus.java", ROOT / "LiveActivation.java",
                    source / "PocketLevel.java", source / "LiveWater.java"], cwd=work, check=True)
    (work / "remaining.json").write_text(json.dumps(local_control(column)), encoding="utf-8")
    subprocess.run([tool("java"), *flags, "-Xmx360m", "-cp", cp, "LiveActivation", "remaining"],
                   cwd=work, check=True)
    lines = (work / "remaining.tsv").read_text(encoding="utf-8").splitlines()
    local_queue(column, lines)
    (work / "sites.json").write_text(json.dumps(list(sites())), encoding="utf-8")
    subprocess.run([tool("java"), *flags, "-Xmx448m", "-cp", cp, "LiveWater"], cwd=work, check=True)
    return lines, json.loads((work / "traces.json").read_text(encoding="utf-8"))


def evidence(column, lines, traces):
    scenes = list(sites())
    require(len(scenes) == len(traces), "Wrong number of cases")
    cases = []
    for scene, trace in zip(scenes, traces, strict=True):
        require(set(trace) == {"name", "accepted", "result", "events", "packed"}, "Invalid trace fields")
        validate_case(scene, trace)
        cases.append({**scene, **trace})
    local = cases[0]["packed"] + local_queue(column, lines)
    # The last three entries are observed effects from the adjacent column.
    # Include its input halo, but do not pretend this probe ran its 113 marks.
    incoming = [[STILL, *add(pos, WEST), 5, 0] for pos in adjacent_column()[1:-1]]
    result = dict(column, local_fluid_ticks=local, incoming_fluid_ticks=incoming,
                  final_fluid_ticks=local + incoming, final_block_ticks=[], remaining_trace=lines)
    return dict(version=1, data_version=JAVA_26_3.data_version, seed=12345, structures=False,
                server_sha256=JAVA_26_3.server, game_ticks=0,
                scope="one horizontal outlet in one chunk, stone or deepslate walls",
                modeled="source dispatch and getNewLiquid guarded by a single feeder, one dry outlet and no drain",
                incoming="three extra packed center ticks observed in four saves alongside the eastern bubble column",
                control="other 20 marks run separately via LiveActivation, no simulation of the eastern owner",
                observed="stock spreadTo, Level and LevelChunk writes, neighbor updater and tick queues",
                cases=cases, column=result)


def new_directory(path):
    out = path.resolve()
    require(BASE.resolve() in out.parents and OUTPUT.resolve() in out.parents and not out.exists(),
            f"Choose a fresh directory under {OUTPUT}")
    return out


def inspect(args):
    folder = args.out.resolve() if args.verify else new_directory(args.out)
    if not args.verify:
        require(args.owner is not None, "Supply a pre-activation owner window for generation")
    tables = registry(args.data)
    output = folder / "water.json"
    if args.verify:
        require(0 < output.stat().st_size <= 512 * 1024, "Unexpected water control size")
        saved = json.loads(output.read_text(encoding="utf-8"))
        fields = ("chunk", "marks", "block_ticks", "fluid_ticks", "cells", "east_trigger", "east_mark")
        column = {key: saved["column"][key] for key in fields}
        if args.owner:
            require(column == load_owner(args.owner, tables), "Changed owner control")
        keys = ("name", "accepted", "result", "events", "packed")
        traces = [{key: case[key] for key in keys} for case in saved["cases"]]
        lines = saved["column"]["remaining_trace"]
    else:
        column = load_owner(args.owner, tables)
        folder.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=folder.parent) as temp:
            lines, traces = run(Path(temp), column, args.jar)
    record = evidence(column, lines, traces)
    frozen_views(args.stock, record["column"], tables, args.owner)
    if args.verify:
        require(saved == record, "Changed pocket controls")
    else:
        folder.mkdir()
        with output.open("x", encoding="utf-8") as stream:
            json.dump(record, stream, separators=(",", ":"))
    return dict(eligible=sum(t["accepted"] for t in traces), cases=len(traces),
                pocket_ticks=record["cases"][0]["packed"], marks=sum(map(len, column["marks"])),
                owner_cells=len(column["cells"]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--owner", type=Path, help="owner NBT window, required for a new capture")
    parser.add_argument("--stock", type=Path, nargs=4, default=DEFAULT_TRIALS)
    parser.add_argument("--out", type=Path, default=OUTPUT / "stock")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--verify", action="store_true", help="check the saved trace without launching Java")
    args = parser.parse_args()
    try:
        print(json.dumps(inspect(args), sort_keys=True))
    except (ValueError, KeyError, IndexError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 water pocket replay failed: {error}\n")


if __name__ == "__main__":
    main()
