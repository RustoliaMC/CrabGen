"""Check an offline CrabGen save against the direct FULL 26.4 fixture."""

import argparse
from collections import Counter
import json
from pathlib import Path

import numpy as np

import compare
from check_decorated import profile
from check_proto import require
from vanilla import DIMENSIONS

TARGETS = {"overworld": (1004, 1045), "nether": (-97, 5), "end": (-120, -78)}
STAGES = ("full", "initialize_light", "terrain", "noise_biomes", "structure_starts")


def footprint(center):
    x, z = center
    for dz in range(-11, 12):
        for dx in range(-11, 12):
            radius = max(abs(dx), abs(dz))
            yield (x + dx, z + dz), STAGES[min(radius, 4)]


def inventory(folder):
    """Read every allocated location, independent of saved NBT coordinates."""
    slots = set()
    for file in folder.glob("*.mca"):
        _, x, z, _ = file.name.split(".")
        header = compare.region(file)[:4096]
        require(len(header) == 4096, f"Truncated {file}")
        for i in range(1024):
            if any(header[4*i:4*i+4]):
                slots.add((32 * int(x) + i % 32, 32 * int(z) + i // 32))
    return slots


def earlier(world, name, pos, status):
    folder = world / DIMENSIONS[name].directory
    doc = compare.read(folder / "region", *pos)
    require(doc and doc["status"] == status and doc["DataVersion"] == 5136
            and (doc["xPos"], doc["zPos"]) == pos, f"Wrong earlier stage at {pos}")
    return {key: compare.canonical(value) for key, value in doc.items()}


def dimension(world, control, name):
    expected = dict(footprint(TARGETS[name]))
    base = world / DIMENSIONS[name].directory
    require(inventory(base / "region") == expected.keys(), f"Wrong {name} footprint")
    for store in ("entities", "poi"):
        require(inventory(base / store) <= expected.keys(), f"Orphan {store} in {name}")
    counts = Counter(expected.values())
    differing = {stage: Counter() for stage in STAGES}
    cells = {stage: Counter(blocks=0, biomes=0) for stage in STAGES[:3]}
    for pos, stage in expected.items():
        status = "minecraft:" + stage
        if stage in cells:
            ids = {}
            data, actual = compare.chunk(world, pos, 5136, ids, name, status=status)
            other, vanilla = compare.chunk(control, pos, 5136, ids, name, status=status)
            for field, left, right in zip(("blocks", "biomes"), data, other, strict=True):
                changes = int(np.count_nonzero(left != right))
                if changes:
                    differing[stage][field] += 1
                    cells[stage][field] += changes
        else:
            actual = earlier(world, name, pos, status)
            vanilla = earlier(control, name, pos, status)
        differing[stage].update(k for k in actual.keys() | vanilla.keys()
                                 if actual.get(k) != vanilla.get(k))
        for store in ("entities", "poi"):
            def saved(root):
                return compare.canonical(compare.read(root / DIMENSIONS[name].directory / store, *pos))
            if saved(world) != saved(control):
                differing[stage][store + "_store"] += 1
    return dict(records=counts, differing_fields=differing, differing_cells=cells)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("generated", type=Path)
    parser.add_argument("control", type=Path)
    parser.add_argument("--exact", action="store_true", help="Fail on any decoded difference")
    args = parser.parse_args()
    require(profile(args.generated) == profile(args.control) == (12345, True, "normal"),
            "Expected seed 12345, enabled structures and normal preset")
    results = {name: dimension(args.generated, args.control, name) for name in TARGETS}
    print(json.dumps(results, indent=2, sort_keys=True))
    if args.exact and any(field for value in results.values()
                          for field in value["differing_fields"].values()):
        raise SystemExit("Decoded fields differ")


if __name__ == "__main__":
    main()
