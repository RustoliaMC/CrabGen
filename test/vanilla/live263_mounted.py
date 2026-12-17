"""Capture or verify one synthetic, post-activation Java 26.3 scheduled tick trial.

The input is a prepared save. This checks the live simulation after a quiet
change of support. It cannot prove how a generator produced the pending lists,
how many callbacks ran, or what order equal-deadline callbacks executed in.
"""
import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import shutil
import time
import zlib

import nbtlib as n
import numpy as np

import compare
from live263 import BASE as RUNS, tool
from live263_activation import queues, marks, trial
from live263_check import require
from vanilla import Console, DIMENSIONS, JAVA_26_3, ROOT, server_properties

PILOT = RUNS / "mounted-pilot/01-frozen"
PLAN = dict(seed=12345, difficulty="easy", preset="normal", structures=False)
JAR = ROOT / "vanilla26.3server.jar"
OUTPUT = RUNS / "mounted-control"
VERSION = dict(version=JAVA_26_3.version, data_version=JAVA_26_3.data_version,
               jar_sha256=JAVA_26_3.server)
FLOW = "minecraft:water[level=1]"
REGION = Path("world") / DIMENSIONS["overworld"].directory / "region"
OWNER = (2, 2)
BASE, TOP, NORTH, OUTLET = (40, 64, 40), (40, 65, 40), (40, 65, 39), (40, 65, 38)
WEST, EAST, MAGMA = (39, 64, 40), (41, 64, 40), (40, 63, 40)
STILL, BUBBLE = "minecraft:water[level=0]", "minecraft:bubble_column[drag=true]"
STONE, AIR = "minecraft:stone", "minecraft:air"
INITIAL = {BASE: STONE, TOP: BUBBLE, NORTH: STILL, OUTLET: AIR, WEST: "minecraft:gravel",
           EAST: "minecraft:sand", MAGMA: "minecraft:magma_block"}
# The synthetic owner already completed activation. A later quiet stone edit
# invalidated the base and its pending water tick, without changing either list.
PENDING = dict(block_ticks=[["minecraft:gravel", *WEST, 2, 0], ["minecraft:sand", *EAST, 2, 0],
                            ["minecraft:bubble_column", *TOP, 5, 0]],
               fluid_ticks=[["minecraft:water", *pos, 5, 0] for pos in (TOP, NORTH, BASE)])
STEPS = (0, 1, 2, 4, 5, 6, 10, 16)


def packed(values, bits):
    stride = 64 // bits
    return n.LongArray([sum(v << (bits * j) for j, v in enumerate(values[i:i + stride]))
                        for i in range(0, len(values), stride)])


def blocks(y, center):
    material = STONE if y < 4 else AIR
    if y != 4 and (not center or y != 3):
        return n.Compound(palette=n.List([n.String(material)]))
    states = [STONE if y == 3 or i < 512 else AIR for i in range(4096)]
    for (x, h, z), state in INITIAL.items():
        if center and h // 16 == y:
            states[(h & 15) * 256 + (z & 15) * 16 + (x & 15)] = state
    names = list(dict.fromkeys(states))
    # Every initial state is its registry default. In 26.3 the source
    # water level is 0 and the default bubble has drag=true. Stock writes
    # homogeneous default palettes as a list of strings.
    entries = [n.String(name.partition("[")[0]) for name in names]
    return n.Compound(palette=n.List(entries), data=packed([names.index(s) for s in states], 4))


def terrain(x, z, clock):
    center = (x, z) == OWNER
    sections = n.List([n.Compound(Y=n.Byte(y), block_states=blocks(y, center),
                                 biomes=n.Compound(palette=n.List([n.String("minecraft:plains")])))
                       for y in range(-4, 20)])
    maps = n.Compound()
    for key in ("OCEAN_FLOOR", "WORLD_SURFACE", "MOTION_BLOCKING", "MOTION_BLOCKING_NO_LEAVES"):
        heights = [130] * 256
        if center:
            for a, _, b in ((TOP, NORTH, OUTLET) if key == "OCEAN_FLOOR" else (OUTLET,)):
                heights[(b & 15) * 16 + (a & 15)] = 129
        maps[key] = packed(heights, 9)
    ticks = {}
    for key, rows in PENDING.items():
        ticks[key] = n.List([n.Compound(i=n.String(name), **{k: n.Int(v) for k, v in zip("xyztp", rest)})
                             for name, *rest in rows if center])
    return n.File(dict(DataVersion=n.Int(JAVA_26_3.data_version), xPos=n.Int(x), yPos=n.Int(-4),
                       zPos=n.Int(z), Status=n.String("minecraft:full"), LastUpdate=n.Long(clock),
                       InhabitedTime=n.Long(0), Heightmaps=maps, sections=sections,
                       block_entities=n.List([]), PostProcessing=n.List([n.List([]) for _ in sections]),
                       structures=n.Compound(starts=n.Compound(), References=n.Compound()), **ticks))


def destination(path):
    root = OUTPUT.resolve()
    target = path.resolve()
    require(root == RUNS.resolve() / OUTPUT.name and target.parent == root
            and not path.is_symlink() and not target.exists(),
            f"Use a new trial directory directly inside {OUTPUT}")
    return target


def prepare(folder, pilot):
    reference = trial(pilot)
    require((reference.seed, reference.difficulty) == (12345, "easy"), "Unexpected pilot settings")
    folder.mkdir(parents=True)
    for file in ("level.dat", "data/minecraft/world_gen_settings.dat", "data/minecraft/game_rules.dat",
                 "data/minecraft/world_clocks.dat"):
        dest = folder / "world" / file
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(pilot / "world" / file, dest)
    compare.check_settings(folder / "world", PLAN, JAVA_26_3)
    # No tickets, players, region files, session locks, datapacks or entities
    # are copied. The ring keeps normal decoration away from the tested owner.
    raw = bytearray(8192)
    for z in range(1, 4):
        for x in range(1, 4):
            stream = io.BytesIO()
            terrain(x, z, reference.time).write(stream)
            body = b"\x02" + zlib.compress(stream.getvalue())
            record = len(body).to_bytes(4, "big") + body
            sectors = (len(record) + 4095) // 4096
            slot = 4 * (x + 32 * z)
            raw[slot:slot + 4] = (len(raw) // 4096 * 256 + sectors).to_bytes(4, "big")
            raw.extend(record.ljust(sectors * 4096, b"\0"))
    (folder / REGION).mkdir(parents=True)
    (folder / REGION / "r.0.0.mca").write_bytes(raw)
    (folder / "server.properties").write_text(server_properties(PLAN), encoding="ascii")


def describe(root):
    require(root and isinstance(root["DataVersion"], n.Int) and isinstance(root["LastUpdate"], n.Long) and
            root["DataVersion"] == JAVA_26_3.data_version and
            (root["xPos"], root["yPos"], root["zPos"]) == (2, -4, 2) and
            root["Status"] == "minecraft:full", "Invalid owner chunk")
    require(not any(marks(root)) and not root["block_entities"], "Unexpected pending marks or block entities")
    for key in PENDING:
        require(all(set(row) == set("ixyztp") and isinstance(row["i"], n.String)
                    and all(isinstance(row[k], n.Int) for k in "xyztp") for row in root[key]),
                f"Unexpected {key} schema")
    ids = {}
    sections = sorted((s for s in root["sections"] if "block_states" in s), key=lambda s: s["Y"])
    require([s["Y"] for s in sections] == list(range(-4, 20)), "Missing section")
    data = np.concatenate([compare.unpack(s["block_states"], 4, ids) for s in sections])
    names = [{"minecraft:water": STILL, "minecraft:bubble_column": BUBBLE}.get(k, k) for k in ids]
    expected = np.full(data.size, names.index(AIR), dtype=np.uint32)
    expected[:130 * 256] = names.index(STONE)
    cells = {}
    for pos in INITIAL:
        x, y, z = pos
        index = (y + 64) * 256 + (z - 32) * 16 + (x - 32)
        expected[index] = data[index]
        cells[" ".join(map(str, pos))] = names[data[index]]
    require(np.array_equal(data, expected), "Unexpected edits elsewhere in the 98,304-cell owner")
    require(set(cells.values()) <= set(INITIAL.values()) | {FLOW},
            "Unexpected block type in command witness")
    return dict(last_update=int(root["LastUpdate"]), cells=cells, **queues(root))


def snapshot(folder):
    # The region reader caches bytes from earlier reads. Flush the cache
    # after each save before checking the current on-disk image.
    compare.region.cache_clear()
    root = compare.read(folder / REGION, *OWNER)
    return root, describe(root)


def coords(mapping):
    return {" ".join(map(str, pos)): value for pos, value in mapping.items()}


def save(folder, name, root, result):
    with (folder / (name + ".nbt")).open("xb") as stream:
        root.write(stream)
    (folder / (name + ".json")).write_text(json.dumps(result, indent=2), encoding="utf8")
    print(name, "block", result["block_ticks"], "fluid", result["fluid_ticks"], flush=True)


def confirm(srv, conditions):
    srv.send("execute " + conditions + " run say CG_MATCH")
    srv.send("say CG_BARRIER")
    ok = srv.wait(r"\[Server\] CG_(MATCH|BARRIER)$")[1] == "MATCH"
    if ok:
        srv.wait(r"\[Server\] CG_BARRIER$")
    return ok


def capture(srv, folder, tick, start):
    require(srv.clock() == start + tick, "Clock changed before capture")
    for retry in (False, True):
        if retry:
            # A clean chunk need not be saved again. Dirty a remote, buried
            # stone and restore it immediately while the simulation is frozen.
            for name in ("andesite", "stone"):
                srv.send(f"setblock 33 0 33 minecraft:{name}")
                require(confirm(srv, f"if block 33 0 33 minecraft:{name}"), "Flush witness failed")
        srv.send("save-all flush")
        srv.wait("Saved the game", 120)
        root, result = snapshot(folder)
        if result["last_update"] == start + tick:
            break
    require(result["last_update"] == start + tick, "Stale save timestamp")
    conditions = " ".join(f"if block {where} {state}" for where, state in result["cells"].items())
    require(confirm(srv, conditions), "Live block check disagrees with saved chunk")
    require(srv.clock() == start + tick, "Clock changed during capture")
    result.update(step=tick, forced_resave=retry)
    save(folder, f"step-{tick:02d}", root, result)
    if tick == 0:
        require(result["cells"] == coords(INITIAL) and queues(root) == PENDING,
                "Frozen initial state or ordered queues changed before the first step")
    return result


def verify_jar(jar):
    with jar.open("rb") as stream:
        digest = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    require(digest.hexdigest() == JAVA_26_3.server, "Wrong server JAR")


def run(folder, jar):
    (folder / "eula.txt").write_text("eula=true\n", encoding="ascii")
    srv = Console(folder, [tool("java"), "-XX:ActiveProcessorCount=1", "-Xmx2G", "-Djava.io.tmpdir=.",
                           "-jar", str(jar), "nogui"])
    results = []
    try:
        srv.wait(r"Done \(", 180)
        srv.send("tick freeze")
        srv.wait("The game is frozen", 15)
        start = srv.clock()
        srv.send("forceload add 40 40")
        srv.wait(r"Marked .* to be force loaded", 180)
        end = time.monotonic() + 180
        while not confirm(srv, "if loaded 40 65 40"):
            require(time.monotonic() < end, "Owner not ready")
            time.sleep(.05)
        previous = 0
        for tick in STEPS:
            if tick > previous:
                srv.send(f"tick step {tick - previous}")
                end = time.monotonic() + 30
                while srv.clock() < start + tick:
                    require(time.monotonic() < end, "Step did not advance gametime")
                    time.sleep(.03)
            results.append(capture(srv, folder, tick, start))
            previous = tick
        srv.send("forceload remove 40 40")
        srv.wait(r"Unmarked .* for force loading")
    finally:
        srv.close()
    root, stopped = snapshot(folder)
    save(folder, "stopped", root, stopped)
    for key in ("cells", *PENDING):
        require(stopped[key] == results[-1][key], f"Shutdown changed {key}")
    summary = dict(**VERSION, **PLAN,
                   owner=OWNER, frozen_start=start, observations=results)
    (folder / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf8")


def expected(step):
    """Observed in this stock fixture only. Preserve serialized queue order."""
    require(step in STEPS, "Unknown capture step")
    cells = INITIAL.copy()
    ticks = {key: [] for key in PENDING}
    if step < 5:
        for key, rows in PENDING.items():
            ticks[key] = [[*row[:4], row[4] - step, row[5]] for row in rows if row[4] > step]
    else:
        cells.update({TOP: STILL, OUTLET: FLOW})
        if step < 10:
            ticks["fluid_ticks"] = [["minecraft:flowing_water", *OUTLET, 10 - step, 0],
                                    ["minecraft:water", *NORTH, 10 - step, 0]]
    return dict(cells=coords(cells), **ticks)


def check(actual, expected_value, label):
    # JSON booleans, floats and numbers are distinct protocol values.
    require(json.dumps(actual, sort_keys=True) == json.dumps(expected_value, sort_keys=True),
            f"Mismatch in {label}")


def read_json(path):
    require(path.stat().st_size < 1024 * 1024, f"Oversized JSON at {path}")
    return json.loads(path.read_text(encoding="utf8"))


def verify_record(folder, name, step, clock, observation=None):
    path = folder / (name + ".nbt")
    require(path.stat().st_size < 1024 * 1024, f"Oversized NBT at {path}")
    with path.open("rb") as stream:
        root = n.File.parse(stream)
        actual = describe(root)
        require(not stream.read(1), f"Extra bytes in {path}")
    saved_at = actual["last_update"]
    if clock is None:
        require(0 <= saved_at, "Invalid prepared record time")
        require(compare.canonical(root) == compare.canonical(terrain(*OWNER, saved_at)),
                "Prepared owner differs from the prescribed input")
    else:
        require(saved_at == clock, f"Stale save at {name}")
    check(actual, dict(last_update=saved_at, **expected(step)), name + ".nbt")
    if observation is not None:
        require(type(observation.get("forced_resave")) is bool, f"Invalid flush witness for {name}")
        actual.update(step=step, forced_resave=observation["forced_resave"])
        check(observation, actual, f"summary observation for {name}")
    check(read_json(folder / (name + ".json")), actual, name + ".json")
    return actual


def verify_log(path, start, rows):
    log = path.read_text(encoding="utf8")
    require(not re.search(r"/ERROR|/FATAL|recovering|corrupt|failed to (?:read|load|save)|upgrading",
                          log, re.I), f"Check {path}")
    for token in ("Starting minecraft server version 26.3", "The game is frozen",
                  "Marked chunk [2, 2]", "Unmarked chunk [2, 2]", "Stopping server"):
        require(token in log, f"Missing log marker {token}")
    steps = [int(v) for v in re.findall(r"Stepping (\d+) tick", log)]
    require(steps == [b - a for a, b in zip(STEPS, STEPS[1:])], "Wrong step commands")
    clocks = [int(v) for v in re.findall(r"The game time is (\d+)", log)]
    require(clocks == sorted(clocks) and clocks and clocks[0] == start and clocks[-1] == start + STEPS[-1]
            and all(clocks.count(start + step) >= 2 for step in STEPS), "Unexpected game clocks")
    retries = sum(r["forced_resave"] for r in rows)
    require(log.count("Changed the block at 33, 0, 33") == 2 * retries and
            log.count("[Server] CG_MATCH") == len(STEPS) + 1 + 2 * retries,
            "Missing live block comparison or buried-stone witness")


def verify(folder):
    summary = read_json(folder / "summary.json")
    start, observations = summary["frozen_start"], summary["observations"]
    require(type(start) is int and start >= 0 and isinstance(observations, list)
            and len(observations) == len(STEPS) and all(isinstance(row, dict) for row in observations),
            "Expected one observation at every sampled step")
    check(summary, dict(**VERSION, **PLAN, owner=list(OWNER), frozen_start=start,
                        observations=observations), "release, server hash or world settings")
    compare.check_settings(folder / "world", PLAN, JAVA_26_3)
    require(n.load(folder / "world/level.dat")["Data"]["Time"] == start + STEPS[-1],
            "Stopped world clock mismatch")
    initial = verify_record(folder, "prepared", 0, None)
    require(initial["last_update"] <= start, "Input claims a future save")
    for step, row in zip(STEPS, observations, strict=True):
        verify_record(folder, f"step-{step:02d}", step, start + step, row)
    final = verify_record(folder, "stopped", STEPS[-1], start + STEPS[-1])
    check(snapshot(folder)[1], final, "stopped region file")
    verify_log(folder / "console.log", start, observations)
    print(f"Verified {len(STEPS)} stock 26.3 snapshots, input and stopped owner in {folder}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--verify-only", type=Path, metavar="TRIAL",
                      help="Read a completed trial without launching Java or writing any files")
    mode.add_argument("--out", type=Path, help="New trial folder directly under test/runs/live263/mounted-control")
    parser.add_argument("--pilot", type=Path, default=PILOT, help="Stopped frozen trial for seed 12345 metadata")
    parser.add_argument("--jar", type=Path, default=JAR, help="Pinned unmodified Java 26.3 server JAR")
    run_mode = parser.add_mutually_exclusive_group()
    run_mode.add_argument("--prepare-only", action="store_true", help="Write and validate inputs without Java")
    run_mode.add_argument("--accept-eula", action="store_true", help="Accept the EULA for this disposable trial")
    args = parser.parse_args()
    if args.verify_only is not None:
        if args.prepare_only or args.accept_eula:
            parser.error("Use --verify-only by itself or with --jar")
        verify_jar(args.jar)
        verify(args.verify_only)
        return
    if not args.prepare_only and not args.accept_eula:
        parser.error("--out requires --prepare-only or --accept-eula")
    folder = destination(args.out)
    if args.accept_eula:
        verify_jar(args.jar)
    prepare(folder, args.pilot)
    root, initial = snapshot(folder)
    check(initial, dict(last_update=initial["last_update"], **expected(0)), "prepared input")
    save(folder, "prepared", root, initial)
    if args.accept_eula:
        run(folder, args.jar.resolve())
        verify(folder)


if __name__ == "__main__":
    main()
