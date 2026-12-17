"""Compare live 26.3 owner snapshots with frozen square trials, one chunk at a time."""

import argparse
from collections import Counter
import io
from itertools import combinations
import json
from pathlib import Path
import shutil
import tempfile

import nbtlib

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


def references(folders, requested, seed, *, structures=False):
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
        source = square(folder, area[:2], structures=structures)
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


def entity_records(root, chunk):
    """Retain both exact list order and typed compound payloads keyed by position."""
    entries = root["block_entities"]
    require(isinstance(entries, nbtlib.List) and entries.subtype in (nbtlib.Compound, nbtlib.End)
            and len(entries) <= 4096, f"Invalid block entity list at {chunk}")
    raw = io.BytesIO()
    entries.write(raw)
    records = {}
    for entity in entries:
        require(isinstance(entity.get("id"), nbtlib.String) and
                all(isinstance(entity.get(k), nbtlib.Int) for k in "xyz"), f"Invalid entity at {chunk}")
        x, y, z = pos = tuple(int(entity[k]) for k in "xyz")
        require((x // 16, z // 16) == chunk and -64 <= y < 320 and pos not in records,
                f"Duplicate or out-of-range block entity at {pos}")
        records[pos] = window.payload(window.sorted_compounds(entity)), entity
    return raw.getvalue(), records


def compare_entities(owner, references):
    raw, actual = owner
    ordered, comparisons = [], []
    # Compare the full typed records first. Count absent keepPacked only as a
    # subset of differences, never as equality or a change to the input.
    for image, expected in references:
        ordered.append(image)
        missing = expected.keys() - actual.keys()
        extra = actual.keys() - expected.keys()
        changed = 0
        packed = 0
        examples = []
        for pos in sorted(expected.keys() & actual.keys()):
            value, tag = actual[pos]
            target, stock = expected[pos]
            if value == target:
                continue
            changed += 1
            only_flag = False
            if "keepPacked" not in tag and stock.get("keepPacked") == 0:
                candidate = nbtlib.Compound({**tag, "keepPacked": nbtlib.Byte(0)})
                only_flag = window.payload(window.sorted_compounds(candidate)) == target
                packed += int(only_flag)
            if len(examples) < EXAMPLES:
                examples.append(dict(position=pos, owner=str(tag["id"]), stock=str(stock["id"]),
                                     keep_packed_only=only_flag))
        comparisons.append(dict(equal=not (missing or extra or changed), ordered_equal=raw == image,
                                stock=len(expected), missing=len(missing), extra=len(extra),
                                changed=changed, keep_packed_only=packed, changes=examples,
                                first_missing=sorted(missing)[:EXAMPLES], first_extra=sorted(extra)[:EXAMPLES]))
    first = references[0][1]
    stable = all(records.keys() == first.keys() and all(records[p][0] == first[p][0] for p in first)
                 for _, records in references[1:])
    return dict(category=window.classify(stable, any(c["equal"] for c in comparisons)),
                ordered_category=window.classify(len(set(ordered)) == 1, raw in ordered),
                owner_count=len(actual), per_trial=comparisons)


def record_inputs(root, chunk):
    structures = window.structure_diagnostics(root, chunk)["structures"]
    require(all(isinstance(v, nbtlib.Compound) for v in structures["starts"].values()) and
            all(isinstance(v, nbtlib.LongArray) for v in structures["References"].values()),
            f"Invalid starts or references at {chunk}")
    return structures, entity_records(root, chunk)


def diagnostics(chunk, inputs):
    # Keep complete payloads transient. JSONL receives only hashes, counts and bounded examples.
    structures, entities = zip(*inputs)
    result = window.compare_payload(chunk, "structures", structures[0], structures[1:])
    result["owner_starts"] = len(structures[0]["starts"])
    result["owner_references"] = sum(map(len, structures[0]["References"].values()))
    for field, record in zip(result["per_trial"], structures[1:], strict=True):
        field["stock_starts"] = len(record["starts"])
        field["stock_references"] = sum(map(len, record["References"].values()))
    return dict(structures=result, block_entities=compare_entities(entities[0], entities[1:]))


def accumulate(totals, row):
    """Keep only aggregate counts and first mismatching chunks between iterations."""
    for key, record in row["diagnostics"].items():
        if key not in totals:
            totals[key] = dict(chunks=Counter(), ordered_chunks=Counter(), first_mismatches=[],
                               per_trial=[Counter() for _ in record["per_trial"]])
        field = totals[key]
        field["chunks"][record["category"]] += 1
        field["ordered_chunks"][record["ordered_category"]] += 1
        if record["ordered_category"] != "stable_equal" and len(field["first_mismatches"]) < EXAMPLES:
            field["first_mismatches"].append(row["chunk"])
        for name in ("owner_starts", "owner_references", "owner_count"):
            if name in record:
                field[name] = field.get(name, 0) + record[name]
        for counts, trial in zip(field["per_trial"], record["per_trial"], strict=True):
            counts.update({k: int(v) for k, v in trial.items() if isinstance(v, int)})


def chunk_row(owner_dir, chunk, sources, tables, labels, *, structures=False):
    root = window.owner_file(owner_dir, chunk)
    owner = window.decode(root, chunk, tables)
    stage = str(root.get("rustolia:terrain", ""))
    expected = "trial_chambers" if structures else "biome_features"
    require(stage == expected, f"Expected owner stage {expected}, got {stage!r} at {chunk}")
    inputs = [record_inputs(root, chunk)] if structures else []
    stock = []
    for source in sources:
        data = compare.read(source.region, *chunk)
        require(data is not None and data["LastUpdate"] == source.time,
                f"Missing or out-of-time stock record at {chunk} in {source.region}")
        stock.append(window.decode(data, chunk, tables))
        if structures:
            inputs.append(record_inputs(data, chunk))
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
    if structures:
        row["diagnostics"] = diagnostics(chunk, inputs)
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


def audit(data, owner_dir, folders, requested=None, seed=12345, stream=None, *, structures=False):
    folders, full, area, sources = references(folders, requested, seed, structures=structures)
    tables = window.registry(data)
    labels = {"blocks": tables[2], "biomes": {i: name for name, i in tables[1].items()}}
    counts = Counter()
    matched = [0] * len(sources)
    examples = {}
    pending = 0
    records = {}
    rows = []
    compare.region.cache_clear()
    try:
        # At most two region columns per z row and eight references. All fit
        # compare.region's 16-entry cache until we advance to the next band.
        for chunk in positions(area):
            row = chunk_row(owner_dir, chunk, sources, tables, labels, structures=structures)
            if structures:
                accumulate(records, row)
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
                matching_chunks_per_trial=matched, totals=window.summarize(rows, len(sources)),
                **({"diagnostics": records} if structures else {}))


def generate(args):
    structures = getattr(args, "structures", False)
    require(not structures or args.square, "--structures requires explicit --square trials")
    folders = args.square or window.DEFAULT_TRIALS
    params = args.data, args.window, folders, args.bounds, args.seed
    if not args.details:
        return audit(*params, structures=structures)
    path = args.details.resolve()
    require(BASE.resolve() in path.parents and path.suffix == ".jsonl" and not path.exists(),
            "Use a new .jsonl file under test/runs/live263")
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8", dir=path.parent) as stream:
        result = audit(*params, stream=stream, structures=structures)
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
    parser.add_argument("--structures", action="store_true",
                        help="compare trial_chambers owners to explicit structure-enabled squares")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--details", type=Path, help="new per-chunk JSONL under test/runs/live263")
    try:
        result = generate(parser.parse_args())
    except (OSError, ValueError, KeyError, TypeError, IndexError, EOFError) as error:
        parser.exit(1, f"Square comparison failed: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
