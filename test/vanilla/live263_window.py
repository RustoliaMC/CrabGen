"""Compare a 3x3 window of cold Rustolia owner chunks to stopped Java 26.3 saves."""

import argparse
from collections import Counter
import hashlib
import io
from itertools import combinations
import json
from pathlib import Path
import shutil
import tempfile

import nbtlib
import numpy as np

import compare
from check_live263 import LIMIT, cells, events, registry
from live263 import BASE
from live263_activation import marks, unpack_offset
from live263_bubble import square
from live263_check import require
from prepare_data import CACHE_ROOT, JAVA_26_3

DEFAULT_TRIALS = [BASE / run / trial for run in ("full-one", "full-pilot")
                  for trial in ("01-frozen", "02-frozen")]
ARRAYS = ("blocks", "biomes")
LISTS = ("posts", "block_ticks", "fluid_ticks")
CLASSES = ("stable_equal", "stable_difference", "observed_variant", "unseen_variant")
VAULT = (16361, -23, 16475)


def classify(stable, matches):
    return CLASSES[(0 if stable else 2) + (0 if matches else 1)]


def positions(center):
    x, z = center
    return [(x + dx, z + dz) for dz in (-1, 0, 1) for dx in (-1, 0, 1)]


def block_position(chunk, index, side):
    """Return the minimum world block of an X-fast block or quart entry."""
    scale = 16 // side
    return (chunk[0] * 16 + (index % side) * scale,
            -64 + (index // (side * side)) * scale,
            chunk[1] * 16 + (index // side % side) * scale)


def owner_file(window, chunk):
    name = window / f"{chunk[0]}.{chunk[1]}.nbt"
    require(0 < name.stat().st_size <= LIMIT, f"Unexpected capture size in {name}")
    stream = io.BytesIO(name.read_bytes())
    root = nbtlib.File.parse(stream)
    require(not stream.read(1), f"Trailing bytes in {name}")
    return root


def decode(root, chunk, tables):
    require(root is not None and root["DataVersion"] == JAVA_26_3.data_version and
            root["Status"] == "minecraft:full" and root["yPos"] == -4 and
            (root["xPos"], root["zPos"]) == chunk, f"Wrong version, status or coordinates at {chunk}")
    sections = {int(s["Y"]): s for s in root["sections"]}
    require(len(sections) == len(root["sections"]) and
            set(range(-4, 20)) <= sections.keys() <= set(range(-5, 21)),
            f"Wrong section range or duplicate at {chunk}")
    require(all("block_states" not in sections[y] and "biomes" not in sections[y]
                for y in (-5, 20) if y in sections), f"Unexpected boundary data at {chunk}")
    marks(root)
    require(all(len(root[key]) <= 4096 for key in LISTS[1:]), f"Large tick queue at {chunk}")
    ordered = events(root)
    for key in LISTS[1:]:
        for _, x, y, z, _, priority in ordered[key]:
            require((x // 16, z // 16) == chunk and -64 <= y < 320 and -3 <= priority <= 3,
                    f"Invalid {key} entry at {x},{y},{z}")
    ordered["posts"] = [(section, offset, *unpack_offset(chunk, section, offset))
                        for section, offset in ordered["posts"]]
    return dict(blocks=cells(sections, "block_states", 4, 4096, tables[0]),
                biomes=cells(sections, "biomes", 1, 64, tables[1]), **ordered)


def write_detail(stream, record):
    if stream is not None:
        stream.write(json.dumps(record, separators=(",", ":")) + "\n")


def compare_cells(chunk, key, observed, references, names, stream=None):
    raw = np.stack(references)
    require(raw.shape[1:] == observed.shape, f"Mismatched {key} resolution")
    varying = np.any(raw != raw[0], axis=0)
    matches = raw == observed
    unseen = ~np.any(matches, axis=0)
    classes = (2 * varying + unseen).astype(np.uint8)
    counts = dict(zip(CLASSES, np.bincount(classes, minlength=4).tolist()))
    differences = [int(np.count_nonzero(~row)) for row in matches]
    pairwise = [int(np.count_nonzero(a != b)) for a, b in combinations(raw, 2)]
    transitions, examples = Counter(), []
    side = 16 if key == "blocks" else 4
    for i in np.flatnonzero(classes).tolist():
        owner = int(observed[i])
        stock = tuple(raw[:, i].tolist())
        transitions[owner, stock] += 1
        if stream is not None or len(examples) < 8:
            row = dict(position=block_position(chunk, i, side), category=CLASSES[classes[i]],
                       owner=names[owner], stock=[names[s] for s in stock])
            write_detail(stream, dict(chunk=chunk, field=key, **row))
            if len(examples) < 8:
                examples.append(row)
    top = [dict(owner=names[owner], stock=[names[s] for s in stock], count=n)
           for (owner, stock), n in transitions.most_common(20)]
    return dict(counts=counts, per_trial_differences=differences,
                stock_pairwise_differences=pairwise, examples=examples,
                distinct_transitions=len(transitions), top_transitions=top)


def compare_events(chunk, key, observed, references, stream=None):
    groups = {}
    for i, ref in enumerate(references):
        groups.setdefault(tuple(ref), []).append(i)
    actual = Counter(observed)
    comparisons = []
    for values, indices in groups.items():
        expected = Counter(values)
        missing, extra = expected - actual, actual - expected
        equal = tuple(observed) == values
        result = dict(trials=indices, count=len(values), ordered_equal=equal,
                      missing=sum(missing.values()), extra=sum(extra.values()))
        if not equal:
            first = next((i for i, (a, b) in enumerate(zip(values, observed)) if a != b),
                         min(len(observed), len(values)))
            result["first_difference"] = dict(index=first,
                                              stock=values[first] if first < len(values) else None,
                                              owner=observed[first] if first < len(observed) else None)
            write_detail(stream, dict(chunk=chunk, field=key, trials=indices, stock=values,
                                      owner=observed, missing=list(missing.elements()),
                                      extra=list(extra.elements())))
        comparisons.append(result)
    return dict(category=classify(len(groups) == 1, tuple(observed) in groups),
                owner_count=len(observed), comparisons=comparisons)


def sorted_compounds(value):
    """Only reorder named fields. Keep the element type even on an empty list."""
    if isinstance(value, nbtlib.Compound):
        return nbtlib.Compound({k: sorted_compounds(value[k]) for k in sorted(value)})
    if isinstance(value, nbtlib.List):
        return type(value)(sorted_compounds(item) for item in value)
    return value


def payload(tag):
    if tag is None:
        return None
    require(isinstance(tag, nbtlib.Compound), "Expected a compound payload")
    buffer = io.BytesIO()
    tag.write(buffer)
    return buffer.getvalue()


def compare_payload(chunk, key, observed, references, stream=None):
    """Compare all bytes of the decoded compounds, with and without key-order differences."""
    tags = [observed, *references]
    ordered = [payload(tag) for tag in tags]
    typed = [payload(sorted_compounds(tag)) for tag in tags]

    def category(values):
        return classify(len(set(values[1:])) == 1, values[0] in values[1:])

    def describe(value):
        return None if value is None else dict(size=len(value), sha256=hashlib.sha256(value).hexdigest())

    comparisons = []
    for i, reference in enumerate(references):
        equal = typed[0] == typed[i + 1]
        exact = ordered[0] == ordered[i + 1]
        comparisons.append(dict(equal=equal, ordered_equal=exact, stock=describe(ordered[i + 1])))
        if stream is not None and not exact:
            write_detail(stream, dict(chunk=chunk, field=key, trial=i, equal=equal, ordered_equal=False,
                                      owner=None if observed is None else observed.snbt(),
                                      stock=None if reference is None else reference.snbt()))
    return dict(category=category(typed), ordered_category=category(ordered),
                owner=describe(ordered[0]), per_trial=comparisons)


def structure_diagnostics(root, chunk):
    structures = root["structures"]
    require(isinstance(structures, nbtlib.Compound) and
            all(isinstance(structures.get(k), nbtlib.Compound) for k in ("starts", "References")),
            f"Invalid 26.3 structures compound at {chunk}")
    result = dict(structures=structures)
    if chunk == (VAULT[0] // 16, VAULT[2] // 16):
        matches = [entity for entity in root["block_entities"]
                   if tuple(entity[k] for k in "xyz") == VAULT]
        require(len(matches) <= 1, f"Duplicate block entities at {VAULT}")
        vault = matches[0] if matches else None
        result["vault"] = vault
        result["vault_config"] = vault.get("config") if vault and vault.get("id") == "minecraft:vault" else None
    return result


def summarize(rows, trial_count):
    totals = {}
    for key in ARRAYS:
        fields = [row[key] for row in rows]
        totals[key] = dict(counts={c: sum(f["counts"][c] for f in fields) for c in CLASSES})
        for stat in ("per_trial_differences", "stock_pairwise_differences"):
            totals[key][stat] = [sum(group) for group in zip(*(f[stat] for f in fields), strict=True)]
    for key in LISTS:
        fields = [row[key] for row in rows]
        ordered = [dict(stock=0, missing=0, extra=0, unequal_chunks=0) for _ in range(trial_count)]
        for field in fields:
            for group in field["comparisons"]:
                for i in group["trials"]:
                    ordered[i]["stock"] += group["count"]
                    ordered[i]["missing"] += group["missing"]
                    ordered[i]["extra"] += group["extra"]
                    ordered[i]["unequal_chunks"] += int(not group["ordered_equal"])
        totals[key] = dict(owner=sum(f["owner_count"] for f in fields),
                           chunks=Counter(f["category"] for f in fields), per_trial=ordered)
    for key in ("structures", "vault", "vault_config"):
        fields = [row[key] for row in rows if key in row]
        if fields:
            totals[key] = dict(chunks=Counter(f["category"] for f in fields),
                               ordered_chunks=Counter(f["ordered_category"] for f in fields))
    return totals


def audit(data, window, center, folders, stream=None, *, structures=False):
    folders = [p.resolve() for p in folders]
    require(2 <= len(folders) <= 8 and len(set(folders)) == len(folders),
            "Use two to eight distinct stopped frozen trials")
    chunks = positions(center)
    tables = registry(data)
    labels = {"blocks": tables[2], "biomes": {i: name for name, i in tables[1].items()}}
    rows = []
    clock = None
    for chunk in chunks:
        root = owner_file(window, chunk)
        stage = "trial_chambers" if structures else "biome_features"
        require(root.get("rustolia:terrain") == stage, f"Expected owner stage {stage} at {chunk}")
        owner = decode(root, chunk, tables)
        diagnostics = structure_diagnostics(root, chunk) if structures else {}
        stock = []
        for folder in folders:
            source = square(folder, chunk, structures=structures)
            require(source.seed == 12345 and source.difficulty == "easy", f"Wrong trial at {folder}")
            if clock is None:
                clock = source.time
            require(source.time == clock, f"Different frozen game time at {folder}")
            path = source.region / f"r.{chunk[0] // 32}.{chunk[1] // 32}.mca"
            require(8192 <= path.stat().st_size <= 12 * 1024 * 1024, f"Unexpected region size at {path}")
            reference = compare.read(source.region, *chunk)
            decoded = decode(reference, chunk, tables)
            if structures:
                decoded.update(structure_diagnostics(reference, chunk))
            stock.append(decoded)
        row = dict(chunk=chunk, owner_stage=str(root.get("rustolia:terrain", "")),
                   owner_last_update=int(root["LastUpdate"]))
        for key in ARRAYS:
            row[key] = compare_cells(chunk, key, owner[key], [s[key] for s in stock], labels[key], stream)
        for key in LISTS:
            row[key] = compare_events(chunk, key, owner[key], [s[key] for s in stock], stream)
        for key, tag in diagnostics.items():
            row[key] = compare_payload(chunk, key, tag, [s[key] for s in stock], stream)
        if "vault" in diagnostics:
            row["vault_position"] = VAULT
        rows.append(row)
    return dict(version=1, data_version=5023, stock_seed=12345, stock_time=clock, center=center,
                trials=[str(p) for p in folders], stock_pairs=list(combinations(range(len(folders)), 2)),
                totals=summarize(rows, len(folders)), chunks=rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--window", type=Path, required=True, help="directory of absolute X.Z.nbt files")
    parser.add_argument("--center", type=int, nargs=2, default=(1024, 1024), metavar=("X", "Z"))
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--square", type=Path, action="append", help="stopped frozen square trial, repeatable")
    parser.add_argument("--structures", action="store_true",
                        help="compare trial_chambers owners to explicit structure-enabled squares")
    parser.add_argument("--details", type=Path, help="new local JSONL file under test/runs/live263")
    args = parser.parse_args()
    if args.structures and not args.square:
        parser.error("--structures requires explicit --square trials")
    try:
        trials = args.square or DEFAULT_TRIALS
        if args.details:
            path = args.details.resolve()
            require(BASE.resolve() in path.parents and path.suffix == ".jsonl" and not path.exists(),
                    "Use a new .jsonl file under test/runs/live263")
            with tempfile.TemporaryFile(mode="w+", encoding="utf-8", dir=path.parent) as stream:
                result = audit(args.data, args.window, args.center, trials, stream, structures=args.structures)
                stream.seek(0)
                with path.open("x", encoding="utf-8") as output:
                    shutil.copyfileobj(stream, output)
        else:
            result = audit(args.data, args.window, args.center, trials, structures=args.structures)
    except (OSError, ValueError, KeyError, TypeError, IndexError, EOFError) as error:
        parser.exit(1, f"Window comparison failed: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
