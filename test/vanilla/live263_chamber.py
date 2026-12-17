"""Read the Java 26.3 seed 12345 chamber witnesses from stopped vanilla.py runs.

Each trial is independent. State and queue signatures describe the saved
outcome. Only a separate feature trace can establish the source visit order.
No Java process, owner capture or server connection is required.
"""

import argparse
import json
from pathlib import Path
import re
import zlib

import nbtlib

import compare
from live263_activation import STORES, queues
from live263_check import digest, require
import live263_order as order
from live263_order import limited_read, region_folder
from live263_window import decode, registry
from prepare_data import CACHE_ROOT, JAVA_26_3
from vanilla import batches, bounds

TARGET = (1022, 1029)
CHAMBER = "minecraft:trial_chambers"
# Each cap's absolute block coordinates and number of contiguous replacements
# below it. Preserve only within-owner queue order. No inter-chunk order exists
# in a save. The unrelated tick at (16364,49,16481) is outside this projection.
STACKS = (
    ((16365, 49, 16478), 2), ((16366, 49, 16478), 1),
    ((16364, 49, 16479), 2), ((16365, 49, 16479), 2), ((16366, 49, 16479), 2),
    ((16365, 49, 16480), 2), ((16366, 48, 16480), 1), ((16365, 48, 16481), 1),
)
SITES = {
    "disk": [(x, y - i, z) for (x, y, z), depth in STACKS for i in range(1, depth + 1)],
    "caps": [p for p, _ in STACKS],
    "above": [(x, y + 1, z) for (x, y, z), _ in STACKS],
    "rocks": [(16369, 13, 16448), (16369, 13, 16450)],
    "lapis": [(16351, -4, 16478), (16351, -3, 16479), (16352, -3, 16479)],
}
POINTS = frozenset(p for group in SITES.values() for p in group)


def owner(p):
    return p[0] // 16, p[2] // 16


OWNERS = sorted({owner(p) for p in POINTS}, key=lambda p: (p[1], p[0]))


def index(chunk, p):
    x, y, z = p
    require(owner(p) == chunk and -64 <= y < 320, f"Outside {chunk} at {p}")
    return 256 * (y + 64) + 16 * (z % 16) + x % 16


def plan_for(source):
    plan = json.loads(limited_read(source / "plan.json", 65536))
    require(compare.release_for_plan(plan) == JAVA_26_3 and type(plan["seed"]) is int
            and plan["seed"] == 12345 and plan["preset"] == "normal" and plan["difficulty"] == "easy"
            and plan["dimension"] == "overworld" and type(plan["structures"]) is bool,
            f"Wrong Java 26.3 chamber plan in {source}")
    names = plan["trials"]
    require(isinstance(names, list) and 1 <= len(names) <= 64 and all(
        isinstance(name, str) and re.fullmatch(fr"{i:02d}-(frozen|normal)", name)
        for i, name in enumerate(names, 1)), "Invalid controller trial list")
    center, side = plan["center"], plan["side"]
    require(type(side) is int and 0 < side <= 512 and isinstance(center, list)
            and len(center) == 2 and all(type(v) is int for v in center), "Invalid control geometry")
    area = [list(bounds(v, side)) for v in center]
    require(plan["area"] == area, "Controller area differs from center and side")
    (west, east), (north, south) = area
    require(all(west - 1 <= x <= east + 1 and north - 1 <= z <= south + 1 for x, z in OWNERS),
            "All witnesses must be inside the activation ring of the requested area")
    return plan


def runs(sources, trials):
    folders = []
    for source in sources:
        selected = [source / name for name in plan_for(source)["trials"] if name.endswith("-frozen")]
        require(selected, f"No frozen trials in {source}")
        folders.extend(selected)
    folders.extend(p.parent if p.name == "world" else p for p in trials)
    folders = [p.resolve() for p in folders]
    require(1 <= len(folders) <= 32 and len(set(folders)) == len(folders),
            "Supply one to 32 distinct frozen trial directories")
    return folders


def clock(plan, name, run):
    require(name in plan["trials"] and name.endswith("-frozen"), "Unlisted or unfrozen trial")
    time = run["before"]
    require(run["frozen"] is True and type(time) is int and time >= 0
            and run["after"] == time and run["elapsed_ticks"] == 0
            and [b["chunks"] for b in run["batches"]] == [list(b) for b in batches(plan["area"])]
            and all(b["gametime"] == time for b in run["batches"]), "Wrong frozen batches or clock")
    return time


def evidence(folder):
    files = {
        "plan": folder.parent / "plan.json", "run": folder / "run.json",
        "level": folder / "world/level.dat",
        "settings": folder / "world/data/minecraft/world_gen_settings.dat",
    }
    for x, z in OWNERS:
        key = f"r.{x // 32}.{z // 32}.mca"
        files[key] = region_folder(folder) / key
    for key, path in files.items():
        lo, hi = (8192, 16 * 1024**2) if key.endswith(".mca") else (1, 2 * 1024**2)
        require(lo <= path.stat().st_size <= hi, f"Unexpected evidence size at {path}")
    return {key: digest(path) for key, path in files.items()}


def validate(root, pos, time, structures):
    require(root is not None and root.get("DataVersion") == JAVA_26_3.data_version
            and root.get("Status") == "minecraft:full" and root.get("yPos") == -4
            and (root.get("xPos"), root.get("zPos")) == pos and root.get("InhabitedTime") == 0
            and root.get("LastUpdate") == time and "rustolia:terrain" not in root,
            f"Expected full stock chunk at {pos} and time {time}")
    starts = root["structures"]["starts"]
    refs = root["structures"]["References"]
    if structures:
        packed = (TARGET[1] << 32) | TARGET[0]
        require(isinstance(refs.get(CHAMBER), nbtlib.LongArray) and list(refs[CHAMBER]) == [packed],
                f"Wrong chamber reference at {pos}")
        if pos == TARGET:
            start = starts.get(CHAMBER, {})
            require(start.get("id") == CHAMBER and (start.get("ChunkX"), start.get("ChunkZ")) == TARGET
                    and len(start.get("Children", [])) > 0, "Missing or misplaced chamber start")
    else:
        require(not starts and not refs, f"Unexpected structures in disabled trial at {pos}")
    for key in STORES:
        require(len(root[key]) <= 4096 and all(isinstance(t["i"], nbtlib.String)
                and all(isinstance(t[k], nbtlib.Int) for k in "xyztp") for t in root[key]),
                f"Malformed {key} at {pos}")
    queues(root)  # Reject repeated keys and events saved by the wrong owner.


def observation(root, pos, time, structures, tables):
    validate(root, pos, time, structures)
    column = decode(root, pos, tables)
    require(not column["posts"], f"Pending postprocessing at {pos}")
    names = tables[2]
    states = {p: names[int(column["blocks"][index(pos, p)])] for p in POINTS if owner(p) == pos}
    projection = {}
    for key in STORES:
        ticks = column[key]
        projection[key] = dict(total=len(ticks), witnesses=[
            [i, *t] for i, t in enumerate(ticks) if tuple(t[1:4]) in POINTS])
    return states, projection


def signatures(states, projected, structures):
    """Classify each overlap separately. Mixed and unexpected values remain in the report."""
    require(states.keys() == POINTS and projected.keys() == set(OWNERS), "Incomplete observations")

    def uniform(group, options):
        return next((name for name in options if all(states[p] == "minecraft:" + name
                                                     for p in SITES[group])), "other")

    disk = uniform("disk", ("sand", "dirt"))
    caps = uniform("caps", ("gravel",))
    above = uniform("above", ("water[level=0]",))
    rocks = uniform("rocks", ("granite", "diorite"))
    if structures:
        lapis = uniform("lapis", ("lapis_ore", "deepslate_lapis_ore"))
    else:
        lapis = "air_air_granite" if [states[p] for p in SITES["lapis"]] == [
            "minecraft:air", "minecraft:air", "minecraft:granite"] else "other"
    saved = {c: [row[1:] for row in projected[c]["block_ticks"]["witnesses"]] for c in OWNERS}
    expected = {c: [["minecraft:gravel", *p, 2, 0] for p in SITES["caps"] if owner(p) == c]
                for c in OWNERS}
    gravel = "ordered_eight" if saved == expected else "absent" if not any(saved.values()) else "other"
    fluid = "other" if any(v["fluid_ticks"]["witnesses"] for v in projected.values()) else "absent"
    known = ("other" not in (disk, caps, above, rocks, lapis, fluid)
             and (disk, gravel) in (("sand", "ordered_eight"), ("dirt", "absent")))
    return dict(disk=disk, caps=caps, above=above, gravel=gravel, fluid=fluid,
                rocks=rocks, lapis=lapis, known=known)


def trial(folder, tables):
    before = evidence(folder)
    plan = plan_for(folder.parent)
    time = clock(plan, folder.name, json.loads(limited_read(folder / "run.json", 65536)))
    world = folder / "world"
    compare.check_settings(world, plan, JAVA_26_3)
    level = nbtlib.load(world / "level.dat")["Data"]
    require(level["Time"] == time, f"Wrong saved time at {folder}")
    compare.region.cache_clear()
    states, projected = {}, {}
    for pos in OWNERS:
        root = compare.read(region_folder(folder), *pos)
        values, projected[pos] = observation(root, pos, time, plan["structures"], tables)
        states.update(values)
    require(before == evidence(folder), f"Changed inputs during read at {folder}")
    return dict(source=folder.parent.name, trial=folder.name, structures=plan["structures"],
                center=plan["center"], side=plan["side"], time=time, sha256=before,
                signatures=signatures(states, projected, plan["structures"]),
                states={k: [states[p] for p in group] for k, group in SITES.items()},
                queues=[dict(chunk=c, **projected[c]) for c in OWNERS])


def inspect(folders, data):
    tables = registry(data)
    return dict(version=1, data_version=JAVA_26_3.data_version, seed=12345, target=TARGET,
                sites=SITES, queue_fields=["index", "id", "x", "y", "z", "delay", "priority"],
                trials=[trial(folder, tables) for folder in folders])


def pair_results(ranks, observed):
    """Compare both possible pair orders with the saved outcome, independently."""
    results = {}
    for name, (sw, ne) in order.PAIRS.items():
        first, second = ranks[sw], ranks[ne]
        require(first != second, f"Ambiguous {name} order")
        expected = {
            "disk": (dict(disk="sand", gravel="ordered_eight"), dict(disk="dirt", gravel="absent")),
            "stone": (dict(rocks="diorite"), dict(rocks="granite")),
            "lapis": (dict(lapis="lapis_ore"), dict(lapis="deepslate_lapis_ore")),
        }[name][int(first > second)]
        results[name] = dict(sw=first, ne=second, predicted=expected,
                             matched=all(observed[k] == value for k, value in expected.items()))
    return results


def compare_order(source, evidence, data):
    """Restrict order comparisons to the two reverified single-ticket recordings."""
    control = order.CHAMBER
    order.inspect(source, evidence, data, verify=True, control=control)
    result = inspect([source / name for name in order.TRIALS], data)
    for row in result["trials"]:
        raw = limited_read(evidence / row["trial"] / "observed.tsv", 2 * 1024**2)
        stages = order.parse(raw.decode("ascii"), control)
        visits = order.select(stages["features"], control)
        row["pairs"] = pair_results({v.pos: i for i, v in enumerate(visits)}, row["signatures"])
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, action="append", default=[],
                        help="controller plan folder, all frozen trials, repeatable")
    parser.add_argument("--trial", type=Path, action="append", default=[],
                        help="controller trial folder or its world subdirectory, repeatable")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--order", type=Path, help="check measured pairs using verified chamber JFR evidence")
    parser.add_argument("--require-known", action="store_true",
                        help="also fail on unclassified witness outcomes after showing the report")
    parser.add_argument("--verify", type=Path, help="recheck a previously saved JSON report")
    args = parser.parse_args()
    try:
        if args.order:
            if len(args.source) != 1 or args.trial:
                parser.error("--order needs one single-ticket --source and no --trial")
            result = compare_order(args.source[0], args.order, args.data)
        else:
            result = inspect(runs(args.source, args.trial), args.data)
        raw = json.dumps(result, indent=2, sort_keys=True)
        if args.verify:
            require(json.loads(limited_read(args.verify, 4 * 1024**2)) == json.loads(raw),
                    "Evidence or observations differ from the saved report")
        print(raw)
        if args.require_known:
            require(all(row["signatures"]["known"] for row in result["trials"]),
                    "Unclassified chamber outcome")
        if args.order:
            require(all(pair["matched"] for row in result["trials"] for pair in row["pairs"].values()),
                    "Recorded order disagrees with pair prediction")
    except (OSError, ValueError, KeyError, TypeError, IndexError, EOFError, zlib.error) as error:
        parser.exit(1, f"26.3 chamber check failed: {error}\n")


if __name__ == "__main__":
    main()
