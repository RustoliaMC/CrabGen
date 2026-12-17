"""Compare two ordered, pre-activation 26.3 chamber replays with both stopped saves.

Reads the --chamber evidence exported by live263_order.py. Each comparison
retains the raw tick requests, serialized queues and typed record differences.
The stopped saves may include activation work missing from a preview.
"""

import argparse
from collections import Counter
import json
from pathlib import Path
import struct

import numpy as np

import compare
import live263_order as order
import live263_order_host as host
import live263_square as square
import live263_window as window
from check_live263 import cells, registry
from live263 import BASE
from live263_activation import marks, queues, unpack_offset
from live263_check import digest, require
from prepare_data import CACHE_ROOT, JAVA_26_3

CONTROL = order.CHAMBER
TRIALS = order.TRIALS
CHUNKS = host.chunks(CONTROL)
CHAMBER = "minecraft:trial_chambers"

# Local positions from the separate two-source disk, stone and lapis controls.
# The disk sample covers each substrate column, the gravel cap and its water.
CAPS = {(16365, 49, 16478): 2, (16366, 49, 16478): 1, (16364, 49, 16479): 2,
        (16365, 49, 16479): 2, (16366, 49, 16479): 2, (16365, 49, 16480): 2,
        (16366, 48, 16480): 1, (16365, 48, 16481): 1}
MARKS = {(x, y + dy, z) for x, y, z in CAPS for dy in (0, 1)}
POINTS = {
    "disk": [(x, y + dy, z) for (x, y, z), depth in CAPS.items() for dy in range(-depth, 2)],
    "stone": [(16369, 13, 16448), (16369, 13, 16450)],
    "lapis": [(16351, -4, 16478), (16351, -3, 16479), (16352, -3, 16479)],
}


def layout(root):
    """Require both captured scenes, no synthetic order, and all 25 receivers per scene."""
    def exact(folder, files, dirs=()):
        require({entry.name for entry in folder.iterdir()} == set(files) | set(dirs),
                f"Unexpected or missing capture entries at {folder}")
        for name in (*files, *dirs):
            path = folder / name
            require(not path.is_symlink() and (path.is_dir() if name in dirs else path.is_file()),
                    f"Invalid capture entry at {path}")

    exact(root, ("biomes.tsv",), TRIALS)
    for trial in TRIALS:
        exact(root / trial, ("order.txt", "columns.bin", "block_ticks.tsv"), ("window",))
        exact(root / trial / "window", [f"{x}.{z}.nbt" for x, z in CHUNKS])


def check_sources(folder, evidence):
    path = folder / "order.txt"
    host.check_order(path, folder.name, evidence, CONTROL)
    raw = order.limited_read(path, 1024).decode("ascii")
    sources = [tuple(map(int, row.split())) for row in raw.splitlines()]
    require(len(sources) == 49 and set(sources) == order.square(CONTROL.target, 3),
            f"Expected a permutation of 49 sources in {path}")
    return {p: rank for rank, p in enumerate(sources)}


def check_stock(source, trial):
    """Check the fixture's restricted structure signature, including the outer writers."""
    region = order.region_folder(source / trial)
    x, z = CONTROL.target
    for pos in order.square(CONTROL.target, 3):
        data = compare.read(region, *pos)["structures"]
        order.check_structures(data, pos, CONTROL)
        refs = {k: tuple(map(int, values)) for k, values in data["References"].items()}
        require(set(data["starts"]) == ({CHAMBER} if pos == CONTROL.target else set())
                and refs == {CHAMBER: (x | z << 32,)}, f"Unexpected stock structures at {pos}")


def preview(root, pos, tables, blocks, biomes, requests):
    """Validate preview status as saved, then bind NBT to its binary and TSV observations."""
    require(root["Status"] == "minecraft:biomes" and root["rustolia:terrain"] == "trial_chambers"
            and root["DataVersion"] == JAVA_26_3.data_version and root["yPos"] == -4
            and root["LastUpdate"] == root["InhabitedTime"] == 0
            and (root["xPos"], root["zPos"]) == pos, f"Unexpected chamber preview at {pos}")
    sections = {int(s["Y"]): s for s in root["sections"]}
    require(len(sections) == len(root["sections"]) and set(sections) == set(range(-4, 20)),
            f"Wrong preview sections at {pos}")
    require(np.array_equal(blocks, cells(sections, "block_states", 4, 4096, tables[0])),
            f"Preview blocks differ from binary at {pos}")
    require(np.array_equal(biomes, cells(sections, "biomes", 1, 64, tables[1])),
            f"Preview biomes differ from binary at {pos}")
    events = {key: list(map(tuple, rows)) for key, rows in queues(root).items()}
    expected = [(*key, *timing) for key, timing in requests.first.items()]
    require(events["block_ticks"] == expected, f"Preview block queue differs from first requests at {pos}")
    events["posts"] = [(section, offset, *unpack_offset(pos, section, offset))
                       for section, row in enumerate(marks(root), -4) for offset in row]
    return dict(blocks=blocks, biomes=biomes, **events)


def samples(pos, rows, names, pairs):
    """Report observed states and per-column event order without inferring causation."""
    for label, points in POINTS.items():
        for x, y, z in points:
            if (x // 16, z // 16) == pos:
                i = (y + 64) * 256 + (z % 16) * 16 + x % 16
                states = {key: names[int(row["blocks"][i])] for key, row in rows.items()}
                pairs[label]["cells"].append(dict(position=(x, y, z), states=states))
    if pos in {(x // 16, z // 16) for x, _, z in CAPS}:
        events = {}
        for label, row in rows.items():
            events[label] = dict(
                marks=[mark for mark in row["posts"] if tuple(mark[2:]) in MARKS],
                ticks=[tick for tick in row["block_ticks"] if tuple(tick[1:4]) in CAPS])
        pairs["disk"].setdefault("caps", []).append(dict(chunk=pos, events=events))


def collect(pos, roots, rows, totals, details):
    records = square.diagnostics(pos, [square.record_inputs(root, pos) for root in roots])
    square.accumulate(totals, {"chunk": pos, "diagnostics": records})
    delta = {key: field for key, field in records.items() if field["ordered_category"] != "stable_equal"}
    for key in window.LISTS:
        diff = window.compare_events(pos, key, rows["host"][key], [rows[t][key] for t in TRIALS])
        for entry in diff["comparisons"]:
            for index in entry["trials"]:
                counts = totals.setdefault(key, {t: Counter() for t in TRIALS})[TRIALS[index]]
                counts.update(host=diff["owner_count"], stock=entry["count"],
                              ordered_matches=int(entry["ordered_equal"]),
                              missing=entry["missing"], extra=entry["extra"])
        if diff["category"] != "stable_equal":
            delta[key] = diff
    if delta:
        details.append(dict(chunk=pos, **delta))


def scene(folder, source, tables, known, mapping, ranks):
    requests = host.read_ticks(folder / "block_ticks.tsv", known, CONTROL)
    windows = {trial: {"full": host.Window(), "center": host.Window()} for trial in TRIALS}
    pairs = {key: dict(sources=pair, ranks=[ranks[p] for p in pair], cells=[])
             for key, pair in order.PAIRS.items()}
    totals, details = {}, []
    for pos, blocks, biomes in host.columns(folder / "columns.bin", len(tables[2]), mapping, CONTROL):
        root = window.owner_file(folder / "window", pos)
        rows = {"host": preview(root, pos, tables, blocks, biomes, requests[pos])}
        roots = [root]
        for trial in TRIALS:
            stock = compare.read(order.region_folder(source / trial), *pos)
            roots.append(stock)
            rows[trial] = window.decode(stock, pos, tables)
            windows[trial]["full"].add(pos, blocks, biomes, requests[pos], rows[trial])
            if pos == CONTROL.target:
                windows[trial]["center"].add(pos, blocks, biomes, requests[pos], rows[trial])
        collect(pos, roots, rows, totals, details)
        samples(pos, rows, tables[2], pairs)
    require(all(len(pairs[key]["cells"]) == len(points) for key, points in POINTS.items()),
            "Missing chamber pair outcomes")
    for pair in pairs.values():
        pair["different_cells"] = {
            trial: sum(cell["states"]["host"] != cell["states"][trial] for cell in pair["cells"])
            for trial in TRIALS
        }
    names = {value: name for name, value in tables[1].items()}
    comparisons = {trial: {area: w.report(tables[2], names) for area, w in areas.items()}
                   for trial, areas in windows.items()}
    return comparisons, dict(pairs=pairs, totals=totals, differences=details)


def inspect(root, source, evidence, data, blocks):
    layout(root)
    order.inspect(source, evidence, data, verify=True, control=CONTROL)
    ranks = {}
    for trial in TRIALS:
        ranks[trial] = check_sources(root / trial, evidence)
        check_stock(source, trial)
    tables = registry(data)
    known = host.block_names(blocks, tables[2])
    mapping = host.biome_map(root / "biomes.tsv", tables[1])
    comparisons, records = {}, {}
    for trial in TRIALS:
        comparisons[trial], records[trial] = scene(root / trial, source, tables, known, mapping, ranks[trial])
    return dict(data_version=JAVA_26_3.data_version, seed=CONTROL.seed, target=CONTROL.target,
                stage="pre-activation host previews vs stopped stock saves",
                trial_order=TRIALS, evidence_sha256=digest(evidence / "summary.json"),
                rank_base=0,
                comparisons=comparisons, records=records)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, type=Path, help="fresh two-scene chamber capture")
    parser.add_argument("--source", type=Path, default=CONTROL.study / "one")
    parser.add_argument("--evidence", type=Path, default=CONTROL.study / "evidence")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--blocks", type=Path, default=BASE / "repeat/blocks.tsv")
    args = parser.parse_args()
    try:
        report = inspect(args.host, args.source, args.evidence, args.data, args.blocks)
    except (OSError, ValueError, TypeError, IndexError, KeyError, EOFError, struct.error) as error:
        parser.exit(1, f"26.3 chamber comparison failed: {error}\n")
    print(json.dumps(report, sort_keys=True, indent=2))


if __name__ == "__main__":
    main()
