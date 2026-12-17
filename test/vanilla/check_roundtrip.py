"""Independently check a selected copy of the Java 26.4 Overworld pilot.

Only for local, stopped test saves with inline zlib records. This checks
storage fidelity. It cannot establish the correctness of terrain generation.
"""
import argparse
import io
import json
from pathlib import Path
import re
import struct
import zlib

import nbtlib

from compare import canonical, unpack
from vanilla import bounds

OVERWORLD = Path("dimensions/minecraft/overworld")
STORES = ("region", "entities", "poi")
VERSION = 5136
SECTOR = 4096
MAX_DOCUMENT = 16 * 1024 * 1024


class ExactInput(io.BytesIO):
    """Prevent nbtlib's normal fallback to zero on truncated numeric fields."""

    def read(self, size=-1):
        data = super().read(size)
        if size < 0 or len(data) != size:
            raise ValueError("Invalid length or truncated NBT")
        return data


def document(payload, location, *, gzip=False):
    try:
        stream = zlib.decompressobj(31 if gzip else 15)
        data = stream.decompress(payload, MAX_DOCUMENT + 1)
        if len(data) > MAX_DOCUMENT or not stream.eof or stream.unused_data:
            raise ValueError("Invalid compressed length, trailing data or oversized document")
        reader = ExactInput(data)
        result = nbtlib.File.parse(reader)
        if reader.tell() != len(data):
            raise ValueError("Trailing NBT data")
        # nbtlib can otherwise accept duplicate names or replace invalid text.
        # Confirm lossless parsing before ignoring order across the two worlds.
        reproduced = io.BytesIO()
        result.write(reproduced)
        if reproduced.getvalue() != data:
            raise ValueError("nbtlib cannot reproduce the decoded input exactly")
        return result
    except (ValueError, TypeError, KeyError, zlib.error) as error:
        raise ValueError(f"{location}: {error}") from error


def compare_tags(a, b, path):
    """Compare field and list types (even for empty lists), names and values."""
    if type(a) is not type(b):
        raise ValueError(f"{path}: {type(a).__name__} changed to {type(b).__name__}")
    if isinstance(a, dict):
        if a.keys() != b.keys():
            raise ValueError(f"{path}: changed fields {sorted(a.keys() ^ b.keys())}")
        for key, value in a.items():
            compare_tags(value, b[key], f"{path}.{key}")
    elif isinstance(a, list):
        if len(a) != len(b):
            raise ValueError(f"{path}: list length changed")
        for index, (left, right) in enumerate(zip(a, b)):
            compare_tags(left, right, f"{path}[{index}]")
    elif isinstance(a, float):
        # Compare signed zeros as well.
        fmt = ">f" if isinstance(a, nbtlib.Float) else ">d"
        if struct.pack(fmt, a) != struct.pack(fmt, b):
            raise ValueError(f"{path}: floating-point value changed")
    elif canonical(a) != canonical(b):
        raise ValueError(f"{path}: value changed")


def compare_documents(a, b, location):
    if a.root_name != b.root_name:
        raise ValueError(f"{location}: root name changed")
    compare_tags(a, b, str(location))


def check_settings(source, copied, seed):
    def metadata(path):
        a = document((source / path).read_bytes(), source / path, gzip=True)
        b = document((copied / path).read_bytes(), copied / path, gzip=True)
        compare_documents(a, b, path)
        return a

    level = metadata("level.dat")["Data"]
    settings = metadata("data/minecraft/world_gen_settings.dat")
    version = level["Version"]
    if (level["DataVersion"] != VERSION or settings["DataVersion"] != VERSION
            or version["Id"] != VERSION or version["Name"] != "26.4"):
        raise ValueError("Expected Java 26.4 metadata with DataVersion 5136")
    data = settings["data"]
    if data["seed"] != seed or data["generate_structures"] != 1:
        raise ValueError("Unexpected seed or structures setting")
    dim = data["dimensions"]["minecraft:overworld"]
    generator = dim["generator"]
    if (dim["type"] != "minecraft:overworld" or generator["type"] != "minecraft:noise"
            or generator["settings"] != "minecraft:overworld"
            or generator["biome_source"]["type"] != "minecraft:multi_noise"
            or generator["biome_source"]["preset"] != "minecraft:overworld"):
        raise ValueError("Expected a normal Overworld")


def region_slots(path, rx, rz):
    """Validate sector ownership and return (timestamp, compressed bytes) per slot."""
    if not path.exists():
        return {}
    raw = memoryview(path.read_bytes())
    if len(raw) < 2 * SECTOR or len(raw) % SECTOR:
        raise ValueError(f"{path}: truncated region")
    occupied = {0, 1}
    result = {}
    for index in range(1024):
        location = struct.unpack_from(">I", raw, index * 4)[0]
        if location == 0:
            continue
        start, count = divmod(location, 256)
        sectors = range(start, start + count)
        if count == 0 or sectors.stop > len(raw) // SECTOR or not occupied.isdisjoint(sectors):
            raise ValueError(f"{path}: invalid sector allocation at slot {index}")
        occupied.update(sectors)
        offset = start * SECTOR
        size, codec = struct.unpack_from(">IB", raw, offset)
        if codec != 2 or size < 2 or size + 4 > count * SECTOR:
            raise ValueError(f"{path}: expected inline zlib at slot {index}")
        timestamp = struct.unpack_from(">I", raw, SECTOR + index * 4)[0]
        pos = rx * 32 + index % 32, rz * 32 + index // 32
        result[pos] = timestamp, raw[offset + 5:offset + 4 + size]
    return result


def validate_record(store, pos, record):
    if record.get("DataVersion") != VERSION:
        raise ValueError(f"{store} {pos}: unexpected DataVersion")
    if store == "entities" and tuple(record["Position"]) != pos:
        raise ValueError(f"{store} {pos}: wrong entity coordinates")
    if store != "region":
        return
    if (record["xPos"], record["zPos"]) != pos or record["status"] != "minecraft:full":
        raise ValueError(f"{store} {pos}: wrong coordinates or incomplete terrain")
    sections = [s for s in record["sections"] if -4 <= s["Y"] < 20]
    if sorted(s["Y"] for s in sections) != list(range(-4, 20)):
        raise ValueError(f"{store} {pos}: incomplete Overworld sections")
    for section in sections:
        unpack(section["block_states"], 4, {})
        unpack(section["biomes"], 1, {})


def check_copy_paths(copied, regions):
    for path in copied.rglob("*"):
        if path.suffix.lower() == ".mcc":
            raise ValueError(f"{path}: unexpected external record")
        if path.suffix.lower() != ".mca":
            continue
        match = re.fullmatch(r"r\.(-?\d+)\.(-?\d+)\.mca", path.name)
        if (path.parent.parent != copied / OVERWORLD or path.parent.name not in STORES
                or not match):
            raise ValueError(f"{path}: unexpected region file")
        rx, rz = map(int, match.groups())
        if (rx not in regions[0] or rz not in regions[1] or path.name != f"r.{rx}.{rz}.mca"):
            raise ValueError(f"{path}: unexpected region file")


def check_roundtrip(source, copied, seed=12345, side=512, center=(16384, 16384)):
    """Return counts of identical selected records, or stop on the first mismatch."""
    if source.samefile(copied):
        raise ValueError("Expected distinct source and copied worlds")
    axes = [bounds(c, side) for c in center]
    regions = [range(lo // 32, hi // 32 + 1) for lo, hi in axes]
    check_settings(source, copied, seed)
    check_copy_paths(copied, regions)
    counts = dict.fromkeys(STORES, 0)
    for rz in regions[1]:
        for rx in regions[0]:
            (x0, x1), (z0, z1) = axes
            selected = {(x, z)
                        for x in range(max(x0, rx * 32), min(x1 + 1, rx * 32 + 32))
                        for z in range(max(z0, rz * 32), min(z1 + 1, rz * 32 + 32))}
            for store in STORES:
                path = OVERWORLD / store / f"r.{rx}.{rz}.mca"
                original = region_slots(source / path, rx, rz)
                actual = region_slots(copied / path, rx, rz)
                expected = selected if store == "region" else selected & original.keys()
                if missing := expected - original.keys():
                    raise ValueError(f"{path}: source missing {min(missing)}")
                if missing := expected - actual.keys():
                    raise ValueError(f"{path}: copy missing {min(missing)}")
                if extra := actual.keys() - expected:
                    raise ValueError(f"{path}: unexpected slot {min(extra)}")
                for pos in sorted(expected):
                    before_time, before = original[pos]
                    after_time, after = actual[pos]
                    label = f"{path} {pos}"
                    if before_time != after_time:
                        raise ValueError(f"{label}: timestamp changed")
                    a = document(before, f"source {label}")
                    b = document(after, f"copy {label}")
                    validate_record(store, pos, a)
                    compare_documents(a, b, label)
                    counts[store] += 1
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("copied", type=Path)
    parser.add_argument("--seed", type=int, default=12345)
    parser.add_argument("--side", type=int, default=512)
    parser.add_argument("--center", type=int, nargs=2, default=(16384, 16384), metavar=("X", "Z"))
    args = parser.parse_args()
    try:
        counts = check_roundtrip(args.source, args.copied, args.seed, args.side, args.center)
    except (OSError, ValueError, KeyError, TypeError, IndexError) as error:
        parser.exit(1, f"Round-trip check failed: {error}\n")
    print(json.dumps({"seed": args.seed, "side": args.side, "center": args.center,
                      "matched_records": counts}, sort_keys=True))


if __name__ == "__main__":
    main()
