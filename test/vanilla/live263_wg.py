"""Compare retained Java 26.3 seed-zero generation heights with the stock terrain control.

Read the frozen single-ticket saves and existing live263_order evidence only.
Counts are X/Z columns per map. FULL saves omit the generation snapshots.
"""

import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path

import nbtlib
import numpy as np

import compare
import live263_order as order
from live263_check import digest, files, require
from live263_packet import heights
from prepare_data import JAVA_26_3

KINDS = ("WORLD_SURFACE", "OCEAN_FLOOR")
WINDOW = order.square(order.TARGET, 4)


def window(records):
    """Retain the first four layers only. LiveTerrain writes absolute first-free Y."""
    maps = {}
    for (seed, x, z), fields in records:
        pos = x, z
        if pos in WINDOW:
            require(seed == 0 and pos not in maps, f"Invalid or duplicate terrain control at {pos}")
            maps[pos] = fields[4][:4].copy()
    require(maps.keys() == WINDOW, "Incomplete 9x9 seed-zero terrain control")
    return maps


def terrain(folder):
    report = json.loads(order.limited_read(folder / "summary.json", 2**20))
    require(report["version"] == JAVA_26_3.version and report["data_version"] == JAVA_26_3.data_version
            and report["server_sha256"] == JAVA_26_3.server and report["inner_sha256"] == JAVA_26_3.inner
            and report["stage"] == "minecraft:terrain" and report["game_ticks"] == 0
            and report["structures"] is False and report["preset"] == "normal"
            and report["dimension"] == "minecraft:overworld", "Wrong terrain baseline")
    hashes = report["fixtures"]["zero"]["sha256"]
    for suffix in (".bin", ".zoom.bin", ".live.bin"):
        require(digest(folder / ("zero" + suffix)) == hashes[suffix], f"Changed zero{suffix}")
    return window(files(folder, "zero"))


def saved(root, pos, before):
    radius = order.distance(pos)
    stage = "full" if radius <= 2 else "initialize_light" if radius == 3 else "terrain"
    require(pos in WINDOW and root is not None and root.get("DataVersion") == JAVA_26_3.data_version
            and (root.get("xPos"), root.get("yPos"), root.get("zPos")) == (pos[0], -4, pos[1])
            and root.get("Status") == "minecraft:" + stage, f"Expected {stage} chunk at {pos}")
    layers = root.get("Heightmaps")
    require(isinstance(layers, dict), f"Missing Heightmaps compound at {pos}")

    def decode(key):
        words = layers.get(key)
        require(isinstance(words, nbtlib.LongArray), f"Expected long array for {key} at {pos}")
        return heights(words)

    counts = Counter(chunks=1, live_columns=256, wg_columns=0 if stage == "full" else 256)
    for i, kind in enumerate(KINDS):
        live = decode(kind)
        counts[kind + "_live_vs_terrain_live"] = int(np.count_nonzero(live != before[i + 2]))
        key = kind + "_WG"
        if stage == "full":
            require(key not in layers, f"Unexpected {key} in FULL chunk at {pos}")
            continue
        frozen = decode(key)
        counts[key + "_vs_terrain_wg"] = int(np.count_nonzero(frozen != before[i]))
        counts[key + "_vs_saved_live"] = int(np.count_nonzero(frozen != live))
    return stage, counts


def inspect(source, evidence, baseline):
    plan = json.loads(order.limited_read(source / "plan.json", 65536))
    proof = json.loads(order.limited_read(evidence / "summary.json", 2**20))
    require(proof["version"] == 1 and proof["plan_sha256"] == digest(source / "plan.json"),
            "Recording plan differs from retained evidence")
    controls = terrain(baseline)
    trials = {}
    for name in order.TRIALS:
        folder = source / name
        order.metadata(folder, plan)
        trial = proof["trials"][name]
        region = order.region_folder(folder)
        require(trial["jfr_sha256"] == digest(folder / "events.jfr")
                and trial["run_sha256"] == digest(folder / "run.json")
                and trial["region_sha256"] == {p.name: digest(p) for p in region.glob("*.mca")},
                f"Changed recording or saved regions in {name}")
        compare.region.cache_clear()
        results = defaultdict(Counter)
        for pos, before in controls.items():
            stage, counts = saved(compare.read(region, *pos), pos, before)
            results[stage].update(counts)
        trials[name] = results
    initial = {kind: sum(int(np.count_nonzero(m[i] != m[i + 2])) for m in controls.values())
               for i, kind in enumerate(KINDS)}
    differences = sum(value for stages in trials.values() for counts in stages.values()
                      for key, value in counts.items() if key.endswith("_vs_terrain_wg"))
    return dict(seed=0, target=order.TARGET, terrain_wg_vs_live=initial,
                saved_wg_mismatches=differences, trials=trials)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=order.STUDY / "one")
    parser.add_argument("--evidence", type=Path, default=order.STUDY / "evidence")
    parser.add_argument("--terrain", type=Path, default=order.BASE / "terrain")
    args = parser.parse_args()
    try:
        report = inspect(args.source, args.evidence, args.terrain)
        print(json.dumps(report, indent=2, sort_keys=True))
        require(report["saved_wg_mismatches"] == 0, "Saved generation maps differ from terrain")
    except (OSError, ValueError, KeyError, TypeError, IndexError, EOFError) as error:
        parser.exit(1, f"26.3 generation height check failed: {error}\n")


if __name__ == "__main__":
    main()
