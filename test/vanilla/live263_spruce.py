"""Audit the retained 26.3 spruce mushroom discrepancy without running a JVM.

This checks two pre-activation host replays against their stopped single-ticket
saves. Four larger frozen saves supply independent endpoints at the same sites.
JFR bounds chunk stages. It does not record feature callbacks or light publication.
"""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
import struct

import numpy as np

import compare
import live263_order as order
import live263_order_host as host
from live263_activation import Grid, Trial, marks
from live263_check import digest, require
from live263_forest import chunk
from live263_mushroom import brightness, layer
from live263_packet import heights
from live263_square import references
from live263_window import block_position
from prepare_data import CACHE_ROOT, JAVA_26_3

CONTROL = order.SPRUCE
SOURCES = {(1010, 1033): 21, (1013, 1031): 14}
MASK = (1 << 64) - 1
PATCH = "minecraft:brown_mushroom_taiga"


def slot(data):
    """Order the stock feature graph by first encounter, then reverse postorder."""
    def read(name):
        return json.loads((data / "data/minecraft" / (name + ".json")).read_text(encoding="utf-8"))

    rank, edges = {}, defaultdict(set)
    for biome in read("tags/worldgen/biome/is_overworld")["values"]:
        previous = None
        for step, features in enumerate(read("worldgen/biome/" + biome.split(":")[1])["features"]):
            for name in features:
                node = step, rank.setdefault(name, len(rank))
                edges[node]
                if previous is not None:
                    edges[previous].add(node)
                previous = node
    seen, post = set(), []

    def visit(node):
        if node not in seen:
            seen.add(node)
            for child in sorted(edges[node]):
                visit(child)
            post.append(node)

    for node in sorted(edges):
        visit(node)
    names = list(rank)
    vegetation = [names[key] for step, key in reversed(post) if step == 9]
    require((10, rank["minecraft:freeze_top_layer"]) in edges, "Missing later freeze feature")
    modifiers = read("worldgen/placed_feature/brown_mushroom_taiga")["placement"]
    require(modifiers[0]["chance"] == 4 and modifiers[2]["heightmap"] == "MOTION_BLOCKING"
            and modifiers[4]["count"] == 96 and modifiers[6]["predicate"]["tag"] == "minecraft:air"
            and all(modifiers[5][axis] == dict(type="minecraft:trapezoid", min=-n, max=n, plateau=0)
                    for axis, n in zip("xyz", (7, 3, 7))), "Unexpected taiga placement modifiers")
    return vegetation.index(PATCH)


def stream(seed):
    """High bits of Xoroshiro128++ as consumed by WorldgenRandom."""
    def mix(n):
        n = (n ^ (n >> 30)) * 0xbf58476d1ce4e5b9 & MASK
        n = (n ^ (n >> 27)) * 0x94d049bb133111eb & MASK
        return n ^ (n >> 31)

    def rotate(n, shift):
        return ((n << shift) | (n >> (64 - shift))) & MASK

    value = (seed & MASK) ^ 0x6a09e667f3bcc909
    a, b = mix(value), mix((value + 0x9e3779b97f4a7c15) & MASK)
    while True:
        yield (rotate((a + b) & MASK, 17) + a) & MASK
        b ^= a
        a, b = rotate(a, 49) ^ b ^ ((b << 21) & MASK), rotate(b, 28)


def proposals(source, feature, motion):
    """Generate candidate positions only. No biome, air or survival decisions."""
    initial = stream(CONTROL.seed)

    def multiplier():
        high, low = next(initial) >> 32, next(initial) >> 32
        return ((high << 32) + low - ((low >> 31) << 32)) | 1

    x, z = (16 * v for v in source)
    seed = (x * multiplier() + z * multiplier()) ^ CONTROL.seed
    random = stream(seed + 90_000 + feature)
    require(next(random) >> 40 < 1 << 22, f"Rarity failed at {source}")
    x += next(random) >> 60
    z += next(random) >> 60
    y = int(motion[(x & 15) + 16 * (z & 15)])
    origin = x, y, z

    def offset(bits):
        return (next(random) >> (64 - bits)) - (next(random) >> (64 - bits))

    return origin, [(x + offset(3), y + offset(2), z + offset(3)) for _ in range(96)]


def timing(stages, source):
    visit = stages["features"][source]
    result = {}
    for name in ("initialize_light", "light", "full"):
        nearby = [v for pos, v in stages[name].items() if order.distance(pos, source) <= 1]
        result[name] = dict(finished_before=sum(v.end <= visit.start for v in nearby),
                            overlapping=sum(v.start < visit.end and v.end > visit.start for v in nearby))
    return result


def witness(changes, ids):
    """Require the exact two kinds of paired snow edits and the remaining air."""
    brown = ids["minecraft:brown_mushroom"]
    snow = ids["minecraft:snow[layers=1]"]
    plain = ids["minecraft:grass_block[snowy=false]"]
    snowy = ids["minecraft:grass_block[snowy=true]"]
    sites = {p: b for p, (a, b) in changes.items() if a == brown}
    require(Counter(sites.values()) == {snow: 19, ids["minecraft:air"]: 16},
            "Expected the retained 35 mushroom differences")
    paired = {(x, y - 1, z): (plain, snowy) for (x, y, z), state in sites.items() if state == snow}
    require({p: pair for p, pair in changes.items() if p not in sites} == paired,
            "Missing snow support changes or unrelated block differences")
    return sorted(sites)


def endpoint(source, positions, ids):
    grids = {pos: Grid(source, pos, ids) for pos in sorted(set(map(chunk, positions)))}
    tag = {ids["minecraft:" + key]: key for key in ("air", "snow", "brown_mushroom")}
    result = {}
    for pos in positions:
        x, y, z = pos
        grid = grids[chunk(pos)]
        packed = (x & 15) | ((y & 15) << 4) | ((z & 15) << 8)
        state = grid.cell(pos)
        require(state in tag, f"Unexpected recorded state at {pos}")
        raw = brightness(dict(x=x, y=y, z=z, light=layer(grid, x >> 4, y >> 4, z >> 4)))
        result[pos] = dict(state=tag[state], saved_raw=raw,
                           marked=packed in marks(grid.root)[(y >> 4) + 4])
    return result


def matching(folder, trial, evidence, tables, mapping, feature):
    host.check_order(folder / "order.txt", folder.name, evidence, CONTROL)
    stages = order.parse(order.limited_read(evidence / folder.name / "observed.tsv", 2**21)
                         .decode("ascii"), CONTROL)
    ranks = {v.pos: i for i, v in enumerate(order.select(stages["features"], CONTROL))}
    ids, _, names = tables
    changes, origins, sites_by_source, canopy = {}, {}, {}, {}
    for pos, blocks, quarts in host.columns(folder / "columns.bin", len(names), mapping, CONTROL):
        saved = order.read_column(trial.region, pos, tables)
        require(np.array_equal(quarts, saved["biomes"]), f"Changed quart biomes at {pos}")
        for i in np.flatnonzero(blocks != saved["blocks"]).tolist():
            at = block_position(pos, i, 16)
            changes[at] = int(blocks[i]), int(saved["blocks"][i])
            if blocks[i] == ids["minecraft:brown_mushroom"]:
                require(i >= 256 and blocks[i - 256] == ids["minecraft:grass_block[snowy=false]"],
                        f"Unexpected host mushroom support at {at}")
                above = [names[int(v)] for v in blocks[i + 256::256] if v != ids["minecraft:air"]]
                require(not above or above[0].startswith("minecraft:spruce_leaves["),
                        f"Unexpected first canopy block at {at}")
                canopy[at] = bool(above)
        if pos in SOURCES:
            root = compare.read(trial.region, *pos)
            motion = heights(root["Heightmaps"]["MOTION_BLOCKING"])
            origin, candidates = proposals(pos, feature, motion)
            origins[pos] = candidates
            sites_by_source[str(pos)] = dict(rank=ranks[pos], origin_using_saved_motion=origin,
                                             neighbor_stages=timing(stages, pos))
    positions = witness(changes, ids)
    hits = {}
    for pos in positions:
        writers = [source for source, proposals_at in origins.items() if pos in proposals_at]
        require(len(writers) == 1, f"Candidate mismatch at {pos}")
        writer, = writers
        hits[pos] = dict(source=writer, first_offset=origins[writer].index(pos) + 1,
                         host_spruce_canopy=canopy[pos])
    require(Counter(h["source"] for h in hits.values()) == SOURCES, "Unexpected patch distribution")
    return hits, dict(sources=sites_by_source, columns_sha256=digest(folder / "columns.bin"))


def contrast(endpoints):
    left, right = (endpoints[name] for name in order.TRIALS)
    require(left == right, "Single-ticket saved sites differ")
    dim = {pos for pos, row in left.items() if row["state"] == "air" and row["saved_raw"] < 13}
    result = {}
    for name, rows in endpoints.items():
        require(rows.keys() == left.keys(), f"Different sampled positions in {name}")
        retained = {pos for pos, row in rows.items() if row["state"] == "brown_mushroom"}
        result[name] = dict(counts=Counter(row["state"] for row in rows.values()),
                            marked=sum(row["marked"] for row in rows.values()),
                            mushrooms_at_dim_air_sites=len(retained & dim),
                            mushrooms_elsewhere=len(retained - dim))
    return dict(single_ticket_dim_air=len(dim), outcomes=result)


def inspect(args):
    order.inspect(args.source, args.evidence, args.data, verify=True, control=CONTROL)
    tables = order.registry(args.data)
    host.block_names(args.blocks, tables[2])
    mapping = host.biome_map(args.host / "biomes.tsv", tables[1])
    feature = slot(args.data)
    require(feature == 83, "Unexpected taiga slot")
    plan = json.loads(order.limited_read(args.source / "plan.json", 65536))
    replays, endpoints, controls = {}, {}, {}
    hits = None
    for name in order.TRIALS:
        folder = args.source / name
        time, _, _ = order.metadata(folder, plan, CONTROL)
        trial = Trial(order.region_folder(folder), CONTROL.target, CONTROL.seed, time, "easy")
        current, replays[name] = matching(args.host / name, trial, args.evidence, tables, mapping, feature)
        require(hits is None or hits == current, "Different 35-site witnesses between replays")
        hits = current
        endpoints[name] = endpoint(trial, hits, tables[0])
    labels = {f"{label}/{name}": root / name for label, root in
              (("one-cpu", args.one), ("two-cpu", args.two)) for name in order.TRIALS}
    area = (1009, 1030, 1013, 1034)
    folders, bounds, _, sources = references(list(labels.values()), area, CONTROL.seed)
    require(bounds == (1008, 1008, 1039, 1039), "Wrong square bounds")
    for label, folder, source in zip(labels, folders, sources, strict=True):
        compare.region.cache_clear()
        square_plan = folder.parent / "plan.json"
        options = json.loads(order.limited_read(square_plan, 65536))["command"]
        cpus = 1 if label.startswith("one") else 2
        require([v for v in options if v.startswith("-XX:ActiveProcessorCount=")]
                == [f"-XX:ActiveProcessorCount={cpus}"], "Wrong CPU control")
        endpoints[label] = endpoint(source, hits, tables[0])
        controls[label] = dict(plan=digest(square_plan), run=digest(folder / "run.json"),
                               region=digest(source.region / "r.31.32.mca"))
    return dict(seed=CONTROL.seed, version=JAVA_26_3.version, target=CONTROL.target,
                evidence_sha256=digest(args.evidence / "summary.json"), square_sha256=controls,
                step=9, slot=feature, feature=PATCH, replays=replays,
                caveat="Candidate matches use saved heights. Neither placement-time light nor "
                       "individual callbacks were recorded. The squares have independent histories.",
                **contrast(endpoints),
                sites=[dict(at=pos, **value, saved={k: v[pos] for k, v in endpoints.items()})
                       for pos, value in hits.items()])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, type=Path, help="spruce pre-activation capture directory")
    parser.add_argument("--source", type=Path, default=CONTROL.study / "one")
    parser.add_argument("--evidence", type=Path, default=CONTROL.study / "evidence")
    parser.add_argument("--one", type=Path, default=order.BASE / "full-one")
    parser.add_argument("--two", type=Path, default=order.BASE / "full-pilot")
    parser.add_argument("--blocks", type=Path, default=order.BASE / "repeat/blocks.tsv")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    args = parser.parse_args()
    try:
        report = inspect(args)
    except (OSError, ValueError, TypeError, IndexError, KeyError, EOFError, struct.error) as error:
        parser.exit(1, f"26.3 spruce comparison failed: {error}\n")
    print(json.dumps(report, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
