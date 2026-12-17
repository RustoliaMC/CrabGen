"""Read and independently validate stock 26.3 terrain vectors and companion layers."""

import hashlib
import json
from pathlib import Path
import struct

import numpy as np

from prepare_data import JAVA_26_3, verify


# Seed, minimum chunk X and Z, width and depth in chunks.
CASES = {
    "pilot": (12345, 1024, 1024, 1, 1),
    "negative": (0, -1, -1, 1, 1),
    "square": (12345, 1008, 1008, 32, 32),
    "zero": (0, -16, -16, 32, 32),
    "trial": (12345, 1022, 1029, 1, 2),
    "mine": (12345, 1029, 1017, 1, 1),
    "mesa": (12345, 1695175, -480231, 1, 1),
    "rejected": (0, -480707, -146474, 1, 1),
    "cold": (12345, 1021, 1020, 1, 1),
    "warm": (0, -797358, 645129, 1, 1),
    "cluster": (0, -142893, -646675, 1, 1),
    "snowy": (12345, 1007, 1045, 1, 1),
    "mixed": (12345, 1004, 1041, 1, 1),
    "mixed_pieces": (12345, -158061, -136669, 1, 1),
    "plains": (12345, 229725, -1279267, 1, 1),
    "taiga": (12345, -863687, 677179, 1, 1),
    "savanna": (12345, -252359, -398706, 1, 1),
    "desert": (12345, -937017, -360172, 1, 1),
    "city": (12345, 382850, -457023, 1, 1),
    "trail": (12345, -158061, -136666, 1, 1),
    "outpost": (12345, -1554704, 809517, 1, 1),
    "forest_camp": (0, 11, -11, 1, 1),
    "savanna_camp": (0, 19, 11, 1, 1),
    "stronghold": (12345, -105, 124, 1, 1),
    "stronghold_zero": (0, -13, -106, 1, 1),
    "monument": (12345, 1037, 1014, 1, 1),
    "monument_south": (12345, 1036, 1037, 1, 1),
    "portal": (12345, 1001, 1043, 1, 1),
    "ocean_portal": (12345, 1047, 1022, 1, 1),
    "mountain_portal": (12345, -588915, -1071018, 1, 1),
    "jungle_portal": (12345, 581421, 463401, 1, 1),
    "swamp_portal": (12345, -1619698, -288098, 1, 1),
    "desert_portal": (12345, 1590334, -767543, 1, 1),
    "treasure": (0, 0, -22, 1, 1),
    "temple": (12345, -1184976, 970253, 1, 1),
    "jungle": (12345, 1545605, 665892, 1, 1),
    "igloo": (12345, 1010, 1004, 1, 1),
    "hut": (12345, -824433, -989290, 1, 1),
    "ship": (12345, 1051, 1025, 1, 1),
    "beached": (0, 14, 8, 1, 1),
    "mansion": (12345, 390679, -1089234, 1, 1),
    "mansion_alt": (12345, 1314733, 1010426, 1, 1),
    "mansion_rejected": (12345, 273080, -377790, 1, 1),
}
VOLUME = 16 * 16 * 384


def require(condition, message):
    if not condition:
        raise ValueError(message)


def requests(case):
    seed, x0, z0, width, depth = CASES[case]
    return [(seed, x, z) for z in range(z0, z0 + depth) for x in range(x0, x0 + width)]


def read_exact(stream, size):
    data = stream.read(size)
    require(len(data) == size, f"Truncated {stream.name} at byte {stream.tell()}")
    return data


def numbers(stream, dtype, count):
    data = read_exact(stream, np.dtype(dtype).itemsize * count)
    return np.frombuffer(data, dtype=dtype)


def header(stream, count):
    spec = struct.unpack(">8sii", read_exact(stream, 16))
    require(spec == (b"CG263TER", 5023, count), f"Wrong 26.3 header {spec}")


def entry(raw, zoom, live, request):
    position = struct.unpack(">qii", read_exact(raw, 16))
    require(position == request, f"Expected {request}, got {position}")
    blocks = numbers(raw, ">u2", VOLUME)
    quarts = numbers(raw, ">u2", VOLUME // 64)
    lookup = numbers(zoom, ">u2", VOLUME)
    flags = numbers(raw, "u1", VOLUME)
    maps = np.concatenate([numbers(raw, ">i2", 512), numbers(live, ">i2", 1024)]).reshape(6, 256)
    require(maps.min() >= -64 and maps.max() <= 320, f"{request} invalid first-free Y")
    ordered = []
    projected = bytearray(VOLUME)
    for section in range(24):
        count, = struct.unpack(">I", read_exact(raw, 4))
        require(count <= VOLUME, f"{request} oversized mark count in section {section - 4}")
        row = numbers(raw, ">u2", count)
        for offset in row.tolist():
            require(offset < 4096, f"{request} invalid packed mark {offset}")
            x, y, z = offset & 15, (offset >> 4) & 15, offset >> 8
            projected[section * 4096 + x + 16 * z + 256 * y] = 1
        ordered.append(row.tobytes())
    require(projected == flags.tobytes(), f"{request} flag projection disagrees with pending marks")
    return blocks, quarts, lookup, flags, maps, ordered


def files(directory, case):
    expected = requests(case)
    with (directory / (case + ".bin")).open("rb") as raw, \
            (directory / (case + ".zoom.bin")).open("rb") as zoom, \
            (directory / (case + ".live.bin")).open("rb") as live:
        header(raw, len(expected))
        for request in expected:
            yield request, entry(raw, zoom, live, request)
        for stream in (raw, zoom, live):
            require(not stream.read(1), f"Unexpected bytes in {stream.name}")


def dictionary(path, columns):
    result = []
    for line in path.read_text(encoding="utf-8").splitlines():
        fields = line.split("\t")
        require(len(fields) == columns and fields[0] == str(len(result)), f"Bad row in {path}")
        result.append(tuple(fields[1:]))
    require(0 < len(result) <= 65536 and len(set(result)) == len(result), f"Invalid table {path}")
    return result


def dictionaries(directory, data):
    blocks = dictionary(directory / "blocks.tsv", 3)
    biomes = dictionary(directory / "biomes.tsv", 2)
    if data is not None:
        info = verify(data, JAVA_26_3.version)
        require(info["reports"], "Expected a verified 26.3 data cache with reports")
        raw = json.loads((data / "reports/blocks.json").read_text(encoding="utf-8"))
        expected = {}
        for name, block in raw.items():
            for state in block["states"]:
                props = sorted(state.get("properties", {}).items())
                expected[state["id"]] = (name, ",".join(f"{k}={v}" for k, v in props))
        require(dict(enumerate(blocks)) == expected, "State IDs or properties differ from stock report")
        names = (data / "data/minecraft/worldgen/biome").glob("*.json")
        require(biomes == sorted(("minecraft:" + file.stem,) for file in names),
                "Biome names differ from stock data")
    return blocks, biomes


def digest(file):
    value = hashlib.sha256()
    with file.open("rb") as stream:
        for data in iter(lambda: stream.read(1024 * 1024), b""):
            value.update(data)
    return value.hexdigest()


def summary(directory, case, tables):
    blocks, biomes = tables
    count = total = unique = differences = 0
    samples = []
    for pos, (states, quarts, lookup, flags, heights, ordered) in files(directory, case):
        require(states.max() < len(blocks), f"{pos} unknown state ID")
        require(max(quarts.max(), lookup.max()) < len(biomes), f"{pos} unknown biome ID")
        marks = sum(map(len, ordered)) // 2
        marked = int(np.count_nonzero(flags))
        total += marks
        unique += marked
        count += 1
        differences += int(np.count_nonzero(heights[:2] != heights[2:4]))
        samples.append("\t".join(map(str, (*pos, marks, marked))))
    lines = (directory / (case + ".tsv")).read_text(encoding="utf-8").splitlines()
    require(lines == ["seed\tx\tz\tmarks\tunique", *samples], f"{case} mark diagnostics disagree")
    return {
        "chunks": count, "pending": total, "unique": unique, "generation_live_differences": differences,
        "sha256": {suffix: digest(directory / (case + suffix))
                   for suffix in (".bin", ".zoom.bin", ".live.bin")},
    }


def audit(directory: Path, cases, data=None):
    tables = dictionaries(directory, data)
    return {case: summary(directory, case, tables) for case in cases}
