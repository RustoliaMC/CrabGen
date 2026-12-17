"""Compare live 26.3 owner snapshots with frozen square trials, one chunk at a time."""

import argparse
from collections import Counter
from itertools import combinations
import json
from pathlib import Path
import shutil
import tempfile

import compare
from live263 import BASE
from live263_bubble import square
from live263_check import require
import live263_window as window
from prepare_data import CACHE_ROOT, JAVA_26_3
from vanilla import batches, bounds, signed_seed

MAX_REGION = 12 * 1024 * 1024
EXAMPLES = 8


def positions(area):
    x0, z0, x1, z1 = area
    for z in range(z0, z1 + 1):
        for x in range(x0, x1 + 1):
            yield x, z


def selection(plan, run, requested):
    """Validate the inclusive 32×32 reference and its completed request batches."""
    require(plan["side"] == 512, "Expected a 512-block square")
    (left, right), (top, bottom) = expected = [list(bounds(c, 512)) for c in plan["center"]]
    require(plan["area"] == expected and right - left == bottom - top == 31,
            "Expected a chunk-aligned 32×32 reference area")
    require([tuple(batch["chunks"]) for batch in run["batches"]] == list(batches(expected))
            and all(batch["gametime"] == run["before"] for batch in run["batches"]),
            "Incomplete or ticking reference batches")
    full = left, top, right, bottom
    x0, z0, x1, z1 = chosen = full if requested is None else tuple(requested)
    require(left <= x0 <= x1 <= right and top <= z0 <= z1 <= bottom,
            f"Bounds must be inclusive and inside {full}")
    return full, chosen


def references(folders, requested, seed):
    folders = [path.resolve() for path in folders]
    require(2 <= len(folders) <= 8 and len(set(folders)) == len(folders),
            "Use two to eight distinct frozen trials")
    sources = []
    reference = None
    for folder in folders:
        plan = json.loads((folder.parent / "plan.json").read_text(encoding="utf-8"))
        run = json.loads((folder / "run.json").read_text(encoding="utf-8"))
        full, area = selection(plan, run, requested)
        # Reuse the controller's release, preset, frozen clock and save metadata checks.
        source = square(folder, area[:2])
        require(source.seed == seed and source.difficulty == "easy", f"Wrong trial at {folder}")
        if reference is None:
            reference = full
        require(full == reference and (not sources or source.time == sources[0].time),
                "Reference areas or clocks differ")
        regions = {(x // 32, z // 32) for x, z in positions(area)}
        for rx, rz in regions:
            path = source.region / f"r.{rx}.{rz}.mca"
            require(8192 <= path.stat().st_size <= MAX_REGION, f"Unexpected region size at {path}")
        sources.append(source)
    return folders, reference, area, sources


def exact_matches(row, count):
    """A per-cell match to some trial is weaker than one matching whole record."""
    matching = set(range(count))
    stable = True
    for key in window.ARRAYS:
        field = row[key]
        matching.intersection_update(i for i, n in enumerate(field["per_trial_differences"]) if not n)
        stable &= not any(field["stock_pairwise_differences"])
    for key in window.LISTS:
        groups = row[key]["comparisons"]
        stable &= len(groups) == 1
        matching.intersection_update(i for group in groups if group["ordered_equal"]
                                     for i in group["trials"])
    return window.classify(stable, bool(matching)), sorted(matching)


def chunk_row(owner_dir, chunk, sources, tables, labels):
    root = window.owner_file(owner_dir, chunk)
    owner = window.decode(root, chunk, tables)
    stage = str(root.get("rustolia:terrain", ""))
    require(stage == "biome_features", f"Unexpected owner stage {stage!r} at {chunk}")
    stock = []
    for source in sources:
        data = compare.read(source.region, *chunk)
        require(data is not None and data["LastUpdate"] == source.time,
                f"Missing or out-of-time stock record at {chunk} in {source.region}")
        stock.append(window.decode(data, chunk, tables))
    row = dict(chunk=chunk, owner_stage=stage, owner_last_update=int(root["LastUpdate"]))
    for key in window.ARRAYS:
        # Keep IDs in examples and top transitions, then resolve only mentioned IDs.
        names = labels[key]
        field = window.compare_cells(chunk, key, owner[key], [s[key] for s in stock], range(len(names)))
        field["top_transitions"] = field["top_transitions"][:EXAMPLES]
        examples = field["examples"] + field["top_transitions"]
        ids = {i for example in examples for i in [example["owner"], *example["stock"]]}
        field["names"] = {i: names[i] for i in sorted(ids)}
        row[key] = field
    for key in window.LISTS:
        row[key] = window.compare_events(chunk, key, owner[key], [s[key] for s in stock])
    row["category"], row["matching_trials"] = exact_matches(row, len(sources))
    return row


def compact(row):
    """Keep only counts for the shared summary, never cell arrays or queue entries."""
    result = {key: {field: row[key][field] for field in
                    ("counts", "per_trial_differences", "stock_pairwise_differences")}
              for key in window.ARRAYS}
    for key in window.LISTS:
        field = row[key]
        groups = [{k: v for k, v in group.items() if k != "first_difference"}
                  for group in field["comparisons"]]
        result[key] = dict(category=field["category"], owner_count=field["owner_count"],
                           comparisons=groups)
    return result


def audit(data, owner_dir, folders, requested=None, seed=12345, stream=None):
    folders, full, area, sources = references(folders, requested, seed)
    tables = window.registry(data)
    labels = {"blocks": tables[2], "biomes": {i: name for name, i in tables[1].items()}}
    counts = Counter()
    matched = [0] * len(sources)
    examples = {}
    pending = 0
    rows = []
    compare.region.cache_clear()
    try:
        # At most two region columns per z row and eight references. All fit
        # compare.region's 16-entry cache until we advance to the next band.
        for chunk in positions(area):
            row = chunk_row(owner_dir, chunk, sources, tables, labels)
            category = row["category"]
            counts[category] += 1
            for index in row["matching_trials"]:
                matched[index] += 1
            if row["posts"]["owner_count"]:
                pending += 1
            if category != "stable_equal":
                first = examples.setdefault(category, [])
                if len(first) < EXAMPLES:
                    first.append(chunk)
            window.write_detail(stream, row)
            rows.append(compact(row))
    finally:
        compare.region.cache_clear()
    return dict(version=1, data_version=JAVA_26_3.data_version, stock_seed=seed,
                stock_time=sources[0].time, reference_bounds=full, bounds=area,
                trials=[str(p) for p in folders], stock_pairs=list(combinations(range(len(sources)), 2)),
                chunks=len(rows), chunks_by_category={key: counts[key] for key in window.CLASSES},
                owner_chunks_with_posts=pending, first_chunks=examples,
                matching_chunks_per_trial=matched, totals=window.summarize(rows, len(sources)))


def generate(args):
    folders = args.square or window.DEFAULT_TRIALS
    params = args.data, args.window, folders, args.bounds, args.seed
    if not args.details:
        return audit(*params)
    path = args.details.resolve()
    require(BASE.resolve() in path.parents and path.suffix == ".jsonl" and not path.exists(),
            "Use a new .jsonl file under test/runs/live263")
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8", dir=path.parent) as stream:
        result = audit(*params, stream=stream)
        stream.seek(0)
        with path.open("x", encoding="utf-8") as output:
            shutil.copyfileobj(stream, output)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--window", type=Path, required=True, help="flat directory of X.Z.nbt owner files")
    parser.add_argument("--bounds", type=int, nargs=4, metavar=("MIN_X", "MIN_Z", "MAX_X", "MAX_Z"),
                        help="inclusive absolute chunk bounds, default the entire reference")
    parser.add_argument("--seed", type=signed_seed, default=12345, help="expected world seed")
    parser.add_argument("--square", type=Path, action="append", help="frozen square trial, repeatable")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--details", type=Path, help="new per-chunk JSONL under test/runs/live263")
    try:
        result = generate(parser.parse_args())
    except (OSError, ValueError, KeyError, TypeError, IndexError, EOFError) as error:
        parser.exit(1, f"Square comparison failed: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
