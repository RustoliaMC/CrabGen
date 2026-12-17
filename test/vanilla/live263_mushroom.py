"""Probe stock 26.3 mushroom survival, feature placement and forced shape callbacks."""

import argparse
import base64
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

import compare
from live263 import BASE, tool, unpack
from live263_activation import FACES, Grid, marks, registry, trial
from live263_bubble import square
from live263_check import dictionaries, files, require
from live263_packet import heights
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

OWNER = (1025, 1024)
TARGET = (16404, 65, 16393)
SOURCE = (16400, 63, 16392)
AIR_SITES = (TARGET, (16410, 65, 16389), (16406, 67, 16397), (16383, 63, 16389))
NATURAL = ((16228, 73, 16245), (16162, 70, 16350))


def section(grid, x, y, z):
    layer, = [s for s in grid.record(x, z)["sections"] if s["Y"] == y]
    return layer


def layer(grid, x, y, z):
    record = section(grid, x, y, z)
    sky = record["SkyLight"].tobytes()
    block = record["BlockLight"].tobytes() if "BlockLight" in record else bytes(2048)
    require(len(sky) == len(block) == 2048, "Invalid saved light arrays")
    return dict(x=x, y=y, z=z, sky=base64.b64encode(sky).decode("ascii"),
                block=base64.b64encode(block).decode("ascii"))


def brightness(site):
    x, y, z = (site[k] for k in "xyz")
    offset = (x & 15) | ((z & 15) << 4) | ((y & 15) << 8)
    values = []
    for name in ("sky", "block"):
        packed = base64.b64decode(site["light"][name], validate=True)
        require(len(packed) == 2048, "Invalid light layer")
        values.append((packed[offset >> 1] >> (4 * (offset & 1))) & 15)
    return max(values)


def find_mushrooms(source, ids):
    """Optional census. Read one chunk at a time and decode only matching sections."""
    accepted = {ids["minecraft:brown_mushroom"], ids["minecraft:red_mushroom"]}
    for cz in range(1008, 1040):
        for cx in range(1008, 1040):
            grid = Grid(source, (cx, cz), ids)
            for s in grid.root["sections"]:
                if "block_states" not in s:
                    continue
                states = s["block_states"]
                if not any(ids[compare.state(item)] in accepted for item in states["palette"]):
                    continue
                for index, state in enumerate(compare.unpack(states, 4, ids).tolist()):
                    if state in accepted:
                        yield (cx * 16 + (index & 15), int(s["Y"]) * 16 + (index >> 8),
                               cz * 16 + ((index >> 4) & 15))


def site(grid, pos):
    x, y, z = pos
    ids = grid.ids
    state = grid.cell(pos)
    if pos in AIR_SITES:
        require(state == ids["minecraft:air"], f"Expected air at {pos}")
    else:
        require(state in (ids["minecraft:brown_mushroom"], ids["minecraft:red_mushroom"]),
                f"Expected mushroom at {pos}")
    return dict(x=x, y=y, z=z, recorded=state,
                mushroom=ids["minecraft:brown_mushroom"] if pos in AIR_SITES else state,
                neighbors=[grid.cell((x + dx, y + dy, z + dz)) for dx, dy, dz in FACES],
                light=layer(grid, x // 16, y // 16, z // 16))


def verify_pending(path, square_grid, actual):
    source = trial(path)
    require(source.distance(OWNER) == 2 and source.seed == square_grid.source.seed and
            source.difficulty == square_grid.source.difficulty and source.time == square_grid.source.time,
            "Incompatible pending observation")
    before = Grid(source, OWNER, square_grid.ids)
    require(site(before, TARGET) == actual, "Target or local light differs before activation")
    x, y, z = TARGET
    code = (x & 15) | ((y & 15) << 4) | ((z & 15) << 8)
    require(code not in marks(before.root)[y // 16 + 4], "Pending mushroom mark already present")


def prepare(args, ids):
    source = square(args.square.resolve(), OWNER)
    require(source.seed == 12345 and source.center == (1024, 1024), "Expected the seed 12345 pilot")
    grid = Grid(source, OWNER, ids)
    x0, y0, z0 = SOURCE
    motion = heights(grid.root["Heightmaps"]["MOTION_BLOCKING"])
    require(motion[(z0 & 15) * 16 + (x0 & 15)] == y0, "Unexpected saved motion height")
    require(not any(marks(grid.root)), "Expected an activated owner in the square")
    # 96 attempts within ±7 horizontally, ±3 vertically, plus one support read.
    cells = [[x, y, z, grid.cell((x, y, z))]
             for x in range(x0 - 7, x0 + 8) for z in range(z0 - 7, z0 + 8)
             for y in range(y0 - 4, y0 + 4)]
    names, quarts, layers = {}, [], []
    for x in (1024, 1025):
        for y in (3, 4):
            z = 1024
            layers.append(layer(grid, x, y, z))
            palette = section(grid, x, y, z)["biomes"]
            for i, biome in enumerate(compare.unpack(palette, 1, names, count=64).tolist()):
                quarts.append([4 * x + (i & 3), 4 * y + (i >> 4), 4 * z + ((i >> 2) & 3), biome])
    require(any(c[3] != ids["minecraft:air"] and c[0] // 16 == 1024 and c[1] // 16 == 3
                for c in cells), "Expected a nonempty western section")
    sites = [site(grid, pos) for pos in AIR_SITES]
    require(sites[0]["neighbors"][4] == ids["minecraft:packed_ice"] and brightness(sites[0]) == 15,
            "Expected exposed packed ice")
    if args.pending:
        verify_pending(args.pending.resolve(), grid, sites[0])
    for pos in find_mushrooms(source, ids) if args.scan else NATURAL:
        require(len(sites) < 128, "Unexpected mushroom count")
        sites.append(site(Grid(source, (pos[0] // 16, pos[2] // 16), ids), pos))
    require(len(sites) > len(AIR_SITES), "Missing natural mushrooms")
    return dict(seed=source.seed, height=y0, cells=cells, quarts=quarts, names=list(names),
                layers=layers, sites=sites)


def run_probe(work, data, jar):
    cp = unpack(jar.read_bytes(), work)
    (work / "input.json").write_text(json.dumps(data), encoding="utf-8")
    subprocess.run([tool("javac"), "-J-Xmx180m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
                    "-J-Djava.io.tmpdir=.", "-proc:none", "-cp", cp, "-d", ".",
                    ROOT / "LiveStatus.java", ROOT / "LiveMushroom.java"], cwd=work, check=True)
    subprocess.run([tool("java"), "-Xmx430m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                    "-Djava.io.tmpdir=.", "-cp", cp, "LiveMushroom"], cwd=work, check=True)
    return json.loads((work / "probe.json").read_text(encoding="utf-8"))


def verify_terrain(folder, cache, data):
    """Independently check the entire replay volume against the pre-feature stage."""
    _, biomes = dictionaries(folder, cache)
    found = set()
    for (seed, cx, cz), (states, quarts, lookup, _, maps, _) in files(folder, "square"):
        if not (cx in (1024, 1025) and cz == 1024):
            continue
        require(seed == data["seed"], "Unexpected terrain seed")
        for x, y, z, value in data["cells"]:
            if x // 16 == cx and z // 16 == cz:
                index = (y + 64) * 256 + (z & 15) * 16 + (x & 15)
                require(states[index] == value, f"Terrain differs at {(x, y, z)}")
        for x, y, z, value in data["quarts"]:
            if x // 4 == cx and z // 4 == cz:
                index = (y + 16) * 16 + (z & 3) * 4 + (x & 3)
                require(biomes[quarts[index]][0] == data["names"][value], "Terrain quart mismatch")
        if (cx, cz) == OWNER:
            x, y, z = SOURCE
            column = (z & 15) * 16 + (x & 15)
            require(maps[4, column] == y and
                    biomes[lookup[(y + 64) * 256 + column]][0] == "minecraft:deep_frozen_ocean",
                    "Terrain origin differs")
        found.add(cx)
        if len(found) == 2:
            return
    raise ValueError("Missing terrain observations")


def event(call, pos, value):
    return dict(call=call, x=pos[0], y=pos[1], z=pos[2], value=value)


def validate_site(row, site_data, support, raw, ids):
    """Compare the exact callbacks and their order for the observed substrates."""
    pos = tuple(site_data[k] for k in "xyz")
    mushroom = site_data["mushroom"]
    neighbors = list(site_data["neighbors"])
    neighbors[4] = support
    x, y, z = pos
    check = [event("state", (x, y - 1, z), support)]
    always = support == ids["minecraft:podzol"]
    if not always:
        check.append(event("raw", pos, raw))
    survives = always or (raw < 13 and support != ids["minecraft:ice"])
    placement = check + ([event("set", pos, mushroom), event("mark", pos, 2)] if survives else [])
    updates = []
    for i, (dx, dy, dz) in enumerate(FACES):
        updates.append(event("state", (x + dx, y + dy, z + dz), neighbors[i]))
        # A failure on the first side leaves air to process the remaining sides.
        if survives or i == 0:
            updates.extend(check)
    require(row["brightness"] == raw and row["support"] == support and row["placed"] is survives
            and row["shape"] == (mushroom if survives else ids["minecraft:air"])
            and row["placement"] == placement and row["updates"] == updates,
            f"Inconsistent {row['mode']} placement or shape at {pos}")


def validate_attempt(attempt, mode, light, data, ids):
    require((attempt["mode"], attempt["step"], attempt["index"], attempt["seed"], attempt["biome"])
            == (mode, 9, 76, -5742252937782009463, "minecraft:deep_frozen_ocean"),
            "Changed stock placement slot")
    require((attempt["initial"], attempt["pending"], attempt["visible"]) == (15, 15, light),
            "Unexpected light visibility")
    states = {tuple(c[:3]): c[3] for c in data["cells"]}
    events = iter(attempt["events"])

    def expect(call, pos, value):
        require(next(events, None) == event(call, pos, value), f"Expected {call} at {pos}")

    expect("height", SOURCE, 63)
    expect("biome", SOURCE, 0)
    seen, checks = [], 0
    for i in range(1, 97):
        candidate = next(events, None)
        require(candidate is not None, "Truncated feature attempts")
        x, y, z = pos = tuple(candidate[k] for k in "xyz")
        require(candidate == event("state", pos, states[pos]), f"Invalid candidate {i}")
        if states[pos] != ids["minecraft:air"]:
            continue
        below = x, y - 1, z
        expect("state", below, states[below])
        expect("raw", pos, light)
        checks += 1
        if pos == TARGET:
            seen.append(i)
            if mode == "west":
                states[pos] = ids["minecraft:brown_mushroom"]
                expect("set", pos, states[pos])
                expect("mark", pos, 2)
    require(next(events, None) is None and seen == [92] and checks == 56 and
            attempt["placed"] is (mode == "west"), "Inconsistent feature replay")


def validate(result, data, ids):
    sites = data["sites"]
    require(len(result["cases"]) == 2 * len(sites) + 128, "Missing controls")
    cases = iter(result["cases"])
    for i, item in enumerate(sites):
        for mode, value in (("empty", 15), ("saved", brightness(item))):
            row = next(cases)
            require((row["site"], row["mode"]) == (i, mode), "Missing site")
            validate_site(row, item, item["neighbors"][4], value, ids)
    for material in ("packed_ice", "podzol", "ice", "stone"):
        for mode in ("sky", "block"):
            for value in range(16):
                row = next(cases)
                require((row["site"], row["mode"]) == (0, mode), "Missing threshold")
                validate_site(row, sites[0], ids["minecraft:" + material], value, ids)
    require(len(result["attempts"]) == 3, "Missing light configuration")
    for mode, value, attempt in zip(("empty", "west", "saved"), (15, 0, 15), result["attempts"]):
        validate_attempt(attempt, mode, value, data, ids)


def generate(args):
    folder = args.out.resolve()
    require(BASE.resolve() in folder.parents and not folder.exists(),
            "Use a new output directory under test/runs/live263")
    ids = registry(args.data)
    data = prepare(args, ids)
    if args.terrain:
        verify_terrain(args.terrain, args.data, data)
    folder.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=folder.parent) as tmp:
        result = run_probe(Path(tmp), data, args.jar)
    validate(result, data, ids)
    folder.mkdir()
    record = dict(version=1, data_version=5023, terrain_checked=bool(args.terrain),
                  pending_checked=bool(args.pending), input=data, **result)
    with (folder / "mushroom.json").open("x", encoding="utf-8") as stream:
        json.dump(record, stream, separators=(",", ":"))
    print(len(data["sites"]), "sites,", len(result["cases"]), "placement and shape checks")
    for sample in result["attempts"]:
        print(sample["mode"], "raw", sample["visible"], "placed", sample["placed"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--square", type=Path, default=BASE / "full-one/01-frozen")
    parser.add_argument("--scan", action="store_true", help="include all mushrooms from the square")
    parser.add_argument("--pending", type=Path, help="check against a distance-two frozen trial")
    parser.add_argument("--terrain", type=Path, help="check against a live263.py square fixture")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--out", type=Path, default=BASE / "mushroom")
    try:
        generate(parser.parse_args())
    except (ValueError, KeyError, TypeError, IndexError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 mushroom probe failed: {error}\n")


if __name__ == "__main__":
    main()
