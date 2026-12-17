"""Check 26.3 owner tags, reference traversal, ordered Beardifier inputs and scalar samples."""

from collections import Counter, defaultdict
import struct

import nbtlib as nbt
import numpy as np

from live263_check import VOLUME, digest, numbers, read_exact, requests, require

MASK = (1 << 64) - 1


def position(row):
    return int(row["x"]), int(row["z"])


def packed(pos):
    x, z = pos
    word = ((z & 0xffff_ffff) << 32) | (x & 0xffff_ffff)
    return word if word < 1 << 63 else word - (1 << 64)


def ordered(owners):
    """Reconstruct stock LongOpenHashSet from the X-major neighborhood scan."""
    def put(slots, word):
        bits = word * 0x9e37_79b9_7f4a_7c15 & MASK
        bits ^= bits >> 32
        i = (bits ^ (bits >> 16)) % len(slots)
        while slots[i]:
            i = (i + 1) % len(slots)
        slots[i] = word

    slots = [0] * 32
    prefix = []
    for count, owner in enumerate(sorted(owners), 1):
        word = packed(owner)
        if word:
            put(slots, word)
        else:
            prefix.append(0)
        if count > len(slots) * 3 // 4:
            old, slots = slots, [0] * (len(slots) * 2)
            for old_word in reversed(old):
                if old_word:
                    put(slots, old_word)
    return prefix + [word for word in reversed(slots) if word]


def adjustment(name):
    if name.startswith(("minecraft:village_", "minecraft:abandoned_camp_")):
        return "beard_thin"
    return {
        "minecraft:stronghold": "bury",
        "minecraft:pillager_outpost": "beard_thin",
        "minecraft:trail_ruins": "bury",
        "minecraft:ancient_city": "beard_box",
        "minecraft:trial_chambers": "encapsulate",
    }.get(name)


def check_owner(row, counts):
    pos = position(row)
    starts = row["structures"]["starts"]
    require(set(starts) == set(row["bounds"]), f"{pos} start and bounds keys disagree")
    for name, item in starts.items():
        require(str(item["id"]) == name, f"{pos} wrong start identifier for {name}")
        require((int(item["ChunkX"]), int(item["ChunkZ"])) == pos, f"{pos} misplaced {name}")
        require(int(item["references"]) == 0, f"{pos} explored {name}")
        require(item["Children"], f"{pos} empty start {name}")
        boxes = []
        for child in item["Children"]:
            box = tuple(map(int, child["BB"]))
            require(len(box) == 6 and all(box[i] <= box[i+3] for i in range(3)),
                    f"{pos} invalid {name} piece bounds {box}")
            boxes.append(box)
        padding = 12 if adjustment(name) else 0
        low = [min(box[i] for box in boxes) - padding for i in range(3)]
        high = [max(box[i] for box in boxes) + padding for i in range(3, 6)]
        require(low + high == list(row["bounds"][name]), f"{pos} incorrect {name} bounds")
        counts[name] += 1


def neighborhood(targets, radius):
    return {(x + dx, z + dz) for x, z in targets for dz in range(-radius, radius+1)
            for dx in range(-radius, radius+1)}


def check_links(owners, pos):
    x, z = pos
    owner = owners[pos]
    intersections = defaultdict(list)
    for near in neighborhood([pos], 8):
        for name, box in owners[near]["bounds"].items():
            if (box[3] >= x * 16 and box[0] <= x * 16 + 15
                    and box[5] >= z * 16 and box[2] <= z * 16 + 15):
                intersections[name].append(near)
    expected = {name: ordered(members) for name, members in intersections.items()}
    refs = owner["structures"]["References"]
    require({name: list(map(int, words)) for name, words in refs.items()} == expected,
            f"{pos} reference arrays differ from owner intersections")
    visited = defaultdict(list)
    last = None
    for entry in owner["traversal"]:
        name = str(entry["id"])
        require(name == last or name not in visited, f"{pos} noncontiguous traversal of {name}")
        visited[name].append(packed(position(entry)))
        last = name
    require(visited == expected, f"{pos} structure traversal disagrees with packed arrays")
    return len(owner["traversal"])


def inputs(owners, pos):
    """Follow actual cross-type traversal rather than sorting structure identifiers."""
    x, z = (v * 16 for v in pos)
    boxes = []
    joints = []
    for entry in owners[pos]["traversal"]:
        name = str(entry["id"])
        mode = adjustment(name)
        if not mode:
            continue
        start = owners[position(entry)]["structures"]["starts"][name]
        for child in start["Children"]:
            box = tuple(map(int, child["BB"]))
            if box[3] < x - 12 or box[0] > x + 27 or box[5] < z - 12 or box[2] > z + 27:
                continue
            if name == "minecraft:stronghold":
                boxes.append((box, mode, 0))
                continue
            projection = child["pool_element"]["projection"]
            require(projection in ("rigid", "terrain_matching"), f"{pos} unknown projection")
            if projection == "rigid":
                boxes.append((box, mode, int(child["ground_level_delta"])))
            for joint in child["junctions"]:
                point = tuple(int(joint[key]) for key in ("source_x", "source_ground_y", "source_z"))
                if x - 12 < point[0] < x + 27 and z - 12 < point[2] < z + 27:
                    joints.append(point)
    return boxes, joints


def check_target(owners, target, stream, expected):
    pos = position(target)
    require(pos == expected[1:], f"Wrong density target {pos} for {expected}")
    pieces = [(tuple(map(int, p["box"])), str(p["adjustment"]), int(p["delta"])) for p in target["rigid"]]
    joints = [tuple(map(int, p["source"])) for p in target["junctions"]]
    require((pieces, joints) == inputs(owners, pos), f"{pos} ordered density inputs disagree")
    count = 0
    if pieces or joints:
        request = struct.unpack(">qii", read_exact(stream, 16))
        require(request == expected, f"Expected {expected}, got {request}")
        values = numbers(stream, ">f4", VOLUME)
        require(np.isfinite(values).all(), f"{pos} nonfinite structure density")
        count = int(np.count_nonzero(values))
    require(count == int(target["nonzero"]), f"{pos} density counts disagree")
    return len(pieces), len(joints), count


def check(directory, case):
    nbt_file = directory / (case + ".structures.nbt")
    raw_file = directory / (case + ".beard.bin")
    expected = requests(case)
    positions = [row[1:] for row in expected]
    with nbt_file.open("rb") as stream:
        root = nbt.File.parse(stream)
        require(not stream.read(1), f"Trailing bytes in {nbt_file}")
    require(int(root["DataVersion"]) == 5023 and int(root["seed"]) == expected[0][0],
            f"{case} structure release or seed mismatch")
    owners = {position(row): row for row in root["owners"]}
    require(len(owners) == len(root["owners"]) and set(owners) == neighborhood(positions, 9),
            f"{case} missing or duplicate structure owners")
    links = neighborhood(positions, 1)
    winners = Counter()
    references = 0
    for pos, row in owners.items():
        check_owner(row, winners)
        if pos in links:
            references += check_links(owners, pos)
        else:
            require("traversal" not in row and not row["structures"]["References"],
                    f"{pos} unexpected outer references")
    total_boxes = total_joints = cells = affected = 0
    with raw_file.open("rb") as stream:
        for target, request in zip(root["targets"], expected, strict=True):
            boxes, joints, nonzero = check_target(owners, target, stream, request)
            total_boxes += boxes
            total_joints += joints
            cells += nonzero
            affected += int(nonzero > 0)
        require(not stream.read(1), f"Trailing bytes in {raw_file}")
    return {
        "owners": len(owners), "starts": dict(winners), "linked_chunks": len(links),
        "references": references, "rigid": total_boxes, "junctions": total_joints,
        "affected_chunks": affected, "nonzero": cells,
        "structure_sha256": digest(nbt_file), "beard_sha256": digest(raw_file),
    }
