"""Compare a local NeighborhoodVectors transcript to frozen 26.4 pilot saves.

Only the seed-12345 square at chunks 1008..1039 is in scope. Keep each
difference, including order-dependent changes to spider spawners.
"""
import argparse
from pathlib import Path

import nbtlib

from check_roundtrip import ExactInput, OVERWORLD, VERSION
from compare import canonical, read


def number(stream, size=4):
    raw = stream.read(size)
    if len(raw) != size:
        raise ValueError("Truncated neighborhood transcript")
    return int.from_bytes(raw, "big")


def entities(stream, mines):
    """Decode records from one retired chunk, skipping the fixed state arrays."""
    stream.seek(2 * (98304 + 6 * 256), 1)
    for _ in range(24):
        stream.seek(2 * number(stream), 1)
    stream.seek(22 * number(stream), 1)
    stream.seek(21 * number(stream), 1)
    count = number(stream)
    if count > 98304:
        raise ValueError("Too many block entities")
    for _ in range(count):
        length = number(stream)
        if not 0 < length <= 1024 * 1024:
            raise ValueError("Invalid block entity size")
        data = ExactInput(stream.read(length))
        record = nbtlib.File.parse(data)
        if data.tell() != length:
            raise ValueError("Invalid block entity payload")
        yield record
    if mines:
        carts = number(stream)
        if len(stream.read(20 * min(carts, 98304))) != 20 * carts:
            raise ValueError("Invalid cart payload")


def collect(output, records, cx, cz, *, mines, full):
    for tag in records:
        pos = tuple(int(tag[k]) for k in "xyz")
        if (pos[0] // 16, pos[2] // 16) != (cx, cz):
            raise ValueError(f"Wrong owner for block entity {pos}")
        if not (1008 <= cx <= 1039 and 1008 <= cz <= 1039):
            continue
        if tag["id"] == "minecraft:mob_spawner":
            if not mines and tag["SpawnData"]["entity"]["id"] == "minecraft:cave_spider":
                continue
        elif tag.get("LootTable") != "minecraft:chests/simple_dungeon":
            continue
        if pos in output:
            raise ValueError(f"Duplicate block entity at {pos}")
        fields = dict(tag)
        if full:
            packed = fields.pop("keepPacked", None)
            if type(packed) is not nbtlib.Byte or packed != 0:
                raise ValueError(f"Expected unpacked block entity at {pos}")
        output[pos] = canonical(fields)


def transcript(path, mines):
    output = {}
    with path.open("rb") as stream:
        for cz in range(1006, 1042):
            if cz < 1040:
                for _ in range(34):
                    structures = 0
                    while (step := number(stream, 1)) != 255:
                        structures += int(step >= 128)
                        stream.seek(7, 1)
                    if structures != (2 if mines else 0):
                        raise ValueError("Select the matching --mines mode")
            for cx in range(1006, 1042):
                collect(output, entities(stream, mines), cx, cz, mines=mines, full=False)
        if stream.read(1):
            raise ValueError("Trailing bytes in transcript")
    return output


def saved(world, mines):
    output = {}
    for cz in range(1008, 1040):
        for cx in range(1008, 1040):
            chunk = read(world / OVERWORLD / "region", cx, cz)
            if (not chunk or chunk["DataVersion"] != VERSION
                    or (chunk["xPos"], chunk["zPos"]) != (cx, cz)
                    or chunk["status"] != "minecraft:full"):
                raise ValueError(f"Expected a complete 26.4 chunk at {cx}, {cz}")
            collect(output, chunk["block_entities"], cx, cz, mines=mines, full=True)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("transcript", type=Path)
    parser.add_argument("world", type=Path, nargs="+")
    parser.add_argument("--mines", action="store_true")
    args = parser.parse_args()
    generated = transcript(args.transcript, args.mines)
    for world in args.world:
        frozen = saved(world, args.mines)
        same = sum(frozen.get(k) == v for k, v in generated.items())
        print(f"{world} has {len(frozen)} records, replay has {len(generated)}, {same} identical")
        for pos in sorted(generated.keys() | frozen.keys()):
            if pos not in frozen:
                print("  only in replay", pos)
            elif pos not in generated:
                print("  only in save", pos)
            elif generated[pos] != frozen[pos]:
                print("  changed payload", pos)


if __name__ == "__main__":
    main()
