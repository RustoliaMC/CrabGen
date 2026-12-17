"""Compare the 26.3 Rustolia player pilot with stopped stock saves at chunk 1024,1024."""

import argparse
from collections import Counter
import json
from pathlib import Path

import nbtlib
import numpy as np

from compare import canonical, check_settings, read, release_for_plan, state, unpack
from live263_check import require
from live263_packet import LAYERS, heights, packet
from prepare_data import JAVA_26_3, verify

POS = (1024, 1024)
EDIT = (16392, 280, 16392)
EDIT_INDEX = (EDIT[1] + 64) * 256 + (EDIT[2] & 15) * 16 + (EDIT[0] & 15)
LIMIT = 4 * 1024 * 1024


def registry(data):
    require(verify(data, JAVA_26_3.version)["reports"], "Prepare 26.3 reports")
    table = json.loads((data / "reports/blocks.json").read_text(encoding="utf-8"))
    names = {}
    ids = {}
    for name, block in table.items():
        for entry in block["states"]:
            key = state({"id": name, "properties": entry.get("properties", {})})
            names[entry["id"]] = key
            ids[key] = entry["id"]
            if entry.get("default"):
                ids[name] = entry["id"]
    require(set(names) == set(range(len(names))), "Non-contiguous block IDs")
    files = sorted(p.stem for p in (data / "data/minecraft/worldgen/biome").glob("*.json"))
    return ids, {"minecraft:" + key: i for i, key in enumerate(files)}, names


def cells(sections, key, bits, count, ids):
    size = len(ids)
    result = np.concatenate([unpack(sections[y][key], bits, ids, count=count)
                             for y in range(-4, 20)])
    require(len(ids) == size, f"Unknown {key} palette entry")
    return result


def decode(root, ids, biomes):
    require(root is not None and root["DataVersion"] == 5023 and root["Status"] == "minecraft:full"
            and (root["xPos"], root["zPos"]) == POS and root["yPos"] == -4,
            "Expected the full Java 26.3 pilot chunk")
    sections = {int(s["Y"]): s for s in root["sections"]}
    require(len(sections) == len(root["sections"]), "Repeated section")
    light = {key: {y: section[key].tobytes() for y, section in sections.items() if key in section}
             for key in LAYERS}
    require(all(len(layer) == 2048 for layers in light.values() for layer in layers.values()),
            "Invalid light layer")
    return dict(blocks=cells(sections, "block_states", 4, 4096, ids),
                biomes=cells(sections, "biomes", 1, 64, biomes),
                heights={k: heights(v) for k, v in root.get("Heightmaps", {}).items()},
                light=light)


def difference(left, right):
    require(left.shape == right.shape, "Mismatched arrays")
    return int(np.count_nonzero(left != right))


def validate_packet(client, resident):
    for field in ("blocks", "biomes"):
        require(difference(client[field], resident[field]) == 0, f"Packet and owner {field} differ")
    for key, values in client["heights"].items():
        if key in resident["heights"]:
            require(difference(values, resident["heights"][key]) == 0, f"Packet {key} differs")


def phase(folder, ids, biomes, names):
    files = [folder / f for f in ("owner.nbt", "persisted.nbt", "client.46.bin")]
    require(all(0 < f.stat().st_size <= LIMIT for f in files), "Unexpected capture size")
    owner, saved = [nbtlib.load(f, gzipped=False) for f in files[:2]]
    chunk = decode(owner, ids, biomes)
    client = packet(files[2].read_bytes(), POS, len(names), len(biomes))
    validate_packet(client, chunk)
    return owner, saved, chunk, client


def light_diff(reference, observed):
    shared = sorted(reference.keys() & observed.keys())
    changed = 0
    for section in shared:
        for a, b in zip(reference[section], observed[section], strict=True):
            changed += ((a & 15) != (b & 15)) + ((a >> 4) != (b >> 4))
    return {"compared": 4096 * len(shared), "different": changed,
            "only_packet": sorted(observed.keys() - reference.keys()),
            "only_save": sorted(reference.keys() - observed.keys())}


def events(root):
    posts = [(section - 4, int(offset)) for section, row in enumerate(root["PostProcessing"])
             for offset in row]
    require(all(-4 <= section < 20 and 0 <= value < 4096 for section, value in posts),
            "Postprocessing outside target")
    queues = {}
    for name in ("block_ticks", "fluid_ticks"):
        queues[name] = [tuple([str(tag["i"])] + [int(tag[k]) for k in ("x", "y", "z", "t", "p")])
                        for tag in root[name]]
    return {"posts": posts, **queues}


def event_diff(stock, mounted):
    before, after = events(stock), events(mounted)
    result = {}
    for kind, expected in before.items():
        actual = after[kind]
        missing = Counter(expected) - Counter(actual)
        extra = Counter(actual) - Counter(expected)
        result[kind] = {"stock": len(expected), "mounted": len(actual),
                        "ordered_equal": expected == actual, "missing": list(missing.elements()),
                        "extra": list(extra.elements())}
    return result


def inspect_trial(folder, plan, tables, owner, client, rejoin):
    run = json.loads((folder / "run.json").read_text())
    require(run["frozen"] and run["before"] == run["after"] and run["elapsed_ticks"] == 0,
            "Expected frozen generation")
    world = folder / "world"
    check_settings(world, plan, JAVA_26_3)
    stock = read(world / "dimensions/minecraft/overworld/region", *POS)
    reference = decode(stock, *tables[:2])
    require(stock["isLightOn"] and not stock["block_entities"], "Unexpected stock pilot contents")
    return {
        "blocks": difference(client["blocks"], reference["blocks"]),
        "biomes": difference(client["biomes"], reference["biomes"]),
        "rejoin_blocks": difference(rejoin["blocks"], reference["blocks"]),
        "heights": {k: difference(v, reference["heights"][k]) for k, v in client["heights"].items()},
        "light": {k: light_diff(reference["light"][k], client["light"][k]) for k in LAYERS},
        "pending": event_diff(stock, owner),
    }


def compare(data, captured, trials):
    plan = json.loads((trials / "plan.json").read_text())
    require(release_for_plan(plan) == JAVA_26_3 and plan["seed"] == 12345
            and plan["dimension"] == "overworld" and plan["preset"] == "normal"
            and plan["difficulty"] == "easy" and plan["structures"] is False
            and all(lo <= v <= hi for (lo, hi), v in zip(plan["area"], POS, strict=True)),
            "Wrong trial settings")
    tables = registry(data)
    owner, saved, cold, client = phase(captured / "cold", *tables)
    restored, final, rejoin, _ = phase(captured / "rejoin", *tables)
    require(canonical(saved) == canonical(restored) == canonical(final),
            "Persisted and rejoined NBT differ")
    require(np.flatnonzero(cold["blocks"] != rejoin["blocks"]).tolist() == [EDIT_INDEX]
            and tables[2][cold["blocks"][EDIT_INDEX]] == "minecraft:air"
            and tables[2][rejoin["blocks"][EDIT_INDEX]] == "minecraft:diamond_block",
            "Expected only the marker edit")
    require(not difference(cold["biomes"], rejoin["biomes"]), "Biomes changed on rejoin")
    require(events(owner) == events(saved), "Pending events changed while checkpointing")
    require(plan["trials"] and all(Path(t).name == t and t not in ("", ".", "..")
                                   for t in plan["trials"]), "Invalid trial list")
    return {name: inspect_trial(trials / name, plan, tables, owner, client, rejoin)
            for name in plan["trials"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("data", "captured", "trials"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        result = compare(args.data, args.captured, args.trials)
    except (OSError, ValueError, KeyError, TypeError, IndexError, EOFError) as error:
        parser.exit(1, f"Pilot audit failed: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
