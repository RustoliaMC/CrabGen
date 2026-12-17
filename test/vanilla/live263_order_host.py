"""Compare pre-activation host captures with both stopped Java 26.3 order controls.

Read-only, with no JVM or host process. Raw requests, first retained keys and
packed delays in the save are distinct observations.
"""

import argparse
from collections import Counter
from dataclasses import dataclass, field
import json
from pathlib import Path
import struct

import numpy as np

import live263_order as order
from check_live263 import registry
from live263 import BASE
from live263_check import dictionary, digest, require
from live263_window import block_position
from prepare_data import CACHE_ROOT, JAVA_26_3

HOSTS = (*order.TRIALS, "x-fast")
CHUNKS = tuple(sorted(order.square(order.TARGET, 2), key=lambda p: (p[1], p[0])))
HEADER = struct.Struct("<8siqI")
COORDS = struct.Struct("<ii")
BLOCKS, QUARTS = 16 * 384 * 16, 4 * 96 * 4
RECORD_SIZE = COORDS.size + 4 * (BLOCKS + QUARTS)


def chunks(control):
    if control == order.FOREST:
        return CHUNKS
    return tuple(sorted(order.square(control.target, 2), key=lambda p: (p[1], p[0])))


def check_order(path, scene, evidence, control=order.FOREST):
    if scene == "x-fast":
        tx, tz = control.target
        expected = "".join(f"{x} {z}\n" for z in range(tz - 3, tz + 4)
                           for x in range(tx - 3, tx + 4)).encode("ascii")
    else:
        require(scene in order.TRIALS, "Unknown order control")
        expected = order.limited_read(evidence / scene / "order.txt", 1024)
    require(order.limited_read(path, 1024) == expected, f"Wrong source order for {scene}")


def block_names(path, names):
    """The host validates its runtime IDs against the same three-column stock report."""
    require(0 < path.stat().st_size <= 8 * 1024**2, "Unexpected block table size")
    rows = dictionary(path, 3)
    full = {i: name + (f"[{props}]" if props else "") for i, (name, props) in enumerate(rows)}
    require(full == names, "Block states differ from the verified Java 26.3 registry")
    return {name for name, _ in rows}


def biome_map(path, names):
    mapping = {}
    for row in order.limited_read(path, 65536).decode("utf-8").splitlines():
        raw, name = row.split("\t")
        value = int(raw)
        require(0 <= value < 2**32 and value not in mapping and name in names,
                f"Invalid or duplicate biome entry {row}")
        mapping[value] = names[name]
    require(len(set(mapping.values())) == len(mapping), "Duplicate biome name")
    return mapping


def columns(path, state_count, biomes, control=order.FOREST):
    expected = chunks(control)
    require(path.stat().st_size == HEADER.size + len(expected) * RECORD_SIZE,
            f"Wrong host column length at {path}")
    with path.open("rb") as stream:
        require(HEADER.unpack(stream.read(HEADER.size)) == (b"CG263ORD", JAVA_26_3.data_version, control.seed, len(expected)),
                "Wrong host format, release, seed or column count")
        for pos in expected:
            require(COORDS.unpack(stream.read(COORDS.size)) == pos, f"Expected host column {pos}")
            blocks = np.frombuffer(stream.read(4 * BLOCKS), dtype="<u4", count=BLOCKS)
            require(blocks.max() < state_count, f"Unknown state ID at {pos}")
            raw = np.frombuffer(stream.read(4 * QUARTS), dtype="<u4", count=QUARTS)
            try:
                mapped = np.asarray([biomes[int(v)] for v in raw], dtype=np.uint32)
            except KeyError as exc:
                raise ValueError(f"Unknown biome ID {exc} at {pos}") from exc
            yield pos, blocks, mapped
        require(not stream.read(1), "Trailing host column data")


@dataclass
class Requests:
    first: dict = field(default_factory=dict)
    timings: Counter = field(default_factory=Counter)
    count: int = 0


def read_ticks(path, known, control=order.FOREST):
    requests = {pos: Requests() for pos in chunks(control)}
    require(path.stat().st_size <= 16 * 1024**2, f"Unexpected tick file size at {path}")
    with path.open("r", encoding="utf-8") as stream:
        for line, row in enumerate(stream, 1):
            require(line <= 131072 and len(row) <= 256, "Oversized tick control")
            cx, cz, ordinal, x, y, z, block, delay, priority = row.rstrip("\r\n").split("\t")
            pos = int(cx), int(cz)
            at = int(x), int(y), int(z)
            timing = int(delay), int(priority)
            require(pos in requests and (at[0] // 16, at[2] // 16) == pos and -64 <= at[1] < 320,
                    f"Tick outside host column at line {line}")
            sequence = requests[pos]
            require(int(ordinal) == sequence.count and block in known
                    and 0 <= timing[0] < 2**31 and -3 <= timing[1] <= 3, f"Invalid tick at line {line}")
            sequence.count += 1
            sequence.timings[timing] += 1
            sequence.first.setdefault((block, *at), timing)
    return requests


@dataclass
class Cells:
    count: int = 0
    changed: Counter = field(default_factory=Counter)
    examples: dict = field(default_factory=dict)

    def add(self, pos, side, host, stock):
        require(host.shape == stock.shape, "Incompatible array dimensions")
        self.count += len(host)
        indices = np.flatnonzero(host != stock)
        for i in indices.tolist():
            transition = int(host[i]), int(stock[i])
            if transition not in self.examples:
                self.examples[transition] = block_position(pos, i, side)
            self.changed[transition] += 1
        return len(indices)

    def report(self, names):
        different = sum(self.changed.values())
        top = [dict(host=names[a], stock=names[b], count=n, first_position=self.examples[a, b])
               for (a, b), n in self.changed.most_common(12)]
        return dict(compared=self.count, equal=self.count - different, different=different,
                    distinct_transitions=len(self.changed), top_transitions=top)


def timing_rows(counts):
    return [dict(delay=delay, priority=priority, count=n) for (delay, priority), n in sorted(counts.items())]


@dataclass
class Ticks:
    counts: Counter = field(default_factory=Counter)
    raw: Counter = field(default_factory=Counter)
    first: Counter = field(default_factory=Counter)
    saved: Counter = field(default_factory=Counter)
    missing: Counter = field(default_factory=Counter)
    extra: Counter = field(default_factory=Counter)
    first_gap: dict | None = None

    def add(self, pos, requests, stock):
        # A key includes type and absolute position. Only the first request
        # for it survives. Never subtract a presumed elapsed tick from delays.
        selected = [(*key, *timing) for key, timing in requests.first.items()]
        saved = [tuple(row) for row in stock]
        delta = order.tick_diff(selected, saved)
        common = len(selected) - delta["first_only"]
        prefix = next((i for i, (a, b) in enumerate(zip(selected, saved)) if a[:4] != b[:4]),
                      min(len(selected), len(saved)))
        same_keys = prefix == len(selected) == len(saved)
        self.counts.update(raw_requests=requests.count, duplicate_requests=requests.count - len(selected),
                           distinct_keys=len(selected), saved_keys=len(saved), shared_keys=common,
                           host_only=delta["first_only"], stock_only=delta["second_only"],
                           common_timing_differences=delta["timing_changes"],
                           common_reordered_chunks=delta["common_reordered"],
                           ordered_key_matches=int(same_keys), exact_queue_matches=int(selected == saved),
                           prefix_keys=prefix)
        self.raw.update(requests.timings)
        self.first.update(requests.first.values())
        self.saved.update(row[4:] for row in saved)
        saved_keys = {row[:4] for row in saved}
        self.missing.update(key[0] for key in saved_keys - requests.first.keys())
        self.extra.update(key[0] for key in requests.first.keys() - saved_keys)
        if not same_keys and self.first_gap is None:
            self.first_gap = dict(chunk=pos, index=prefix,
                                  host=selected[prefix] if prefix < len(selected) else None,
                                  stock=saved[prefix] if prefix < len(saved) else None)

    def report(self):
        return dict(self.counts, first_key_mismatch=self.first_gap,
                    stock_only_types=self.missing, host_only_types=self.extra,
                    request_timings=timing_rows(self.raw), first_timings=timing_rows(self.first),
                    saved_timings=timing_rows(self.saved))


@dataclass
class Window:
    blocks: Cells = field(default_factory=Cells)
    biomes: Cells = field(default_factory=Cells)
    ticks: Ticks = field(default_factory=Ticks)
    chunks: int = 0

    def add(self, pos, blocks, quarts, tick_requests, saved):
        self.chunks += 1
        self.blocks.add(pos, 16, blocks, saved["blocks"])
        self.biomes.add(pos, 4, quarts, saved["biomes"])
        self.ticks.add(pos, tick_requests, saved["block_ticks"])

    def report(self, names, biomes):
        return dict(chunks=self.chunks, blocks=self.blocks.report(names), biomes=self.biomes.report(biomes),
                    block_ticks=self.ticks.report())


def compare_scene(folder, source, evidence, tables, known, mapping, control=order.FOREST):
    check_order(folder / "order.txt", folder.name, evidence, control)
    requests = read_ticks(folder / "block_ticks.tsv", known, control)
    windows = {t: {"center": Window(), "full": Window()} for t in order.TRIALS}
    for pos, blocks, quarts in columns(folder / "columns.bin", len(tables[2]), mapping, control):
        for trial, areas in windows.items():
            saved = order.read_column(order.region_folder(source / trial), pos, tables)
            areas["full"].add(pos, blocks, quarts, requests[pos], saved)
            if pos == control.target:
                areas["center"].add(pos, blocks, quarts, requests[pos], saved)
    names = {value: name for name, value in tables[1].items()}
    return {trial: {area: w.report(tables[2], names) for area, w in areas.items()}
            for trial, areas in windows.items()}


def full_bounds(features, full, target=order.TARGET):
    """Return a necessary lower bound, never an assertion that activation ran.

    Input dictionaries map positions to Visit instances. Other distant startup
    events are ignored. The caller has already checked the whole stage graph.
    """
    feature_area = order.square(target, 3)
    full_area = order.square(target, 2)
    for label, visits, area in (("features", features, feature_area), ("full", full, full_area)):
        require(area <= visits.keys(), f"Missing {label} observations")
        for p in area:
            visit = visits[p]
            require(visit.pos == p and visit.start > 0 and visit.duration > 0,
                    f"Invalid {label} observation for {p}")
    sources = [features[p] for p in feature_area]
    last = max(v.end for v in sources)
    first_full = min(full[p].start for p in full_area)

    holders = []
    for p in sorted(order.square(target, 1)):
        neighbors = order.square(p, 1)
        latest = max(full[q].end for q in neighbors)
        holders.append(dict(chunk=p, prerequisites_end_ns=latest, after_last_feature_ns=latest - last,
                            last_full_neighbors=sorted(q for q in neighbors if full[q].end == latest),
                            features_finished=sum(v.end <= latest for v in sources)))
    earliest = min(row["prerequisites_end_ns"] for row in holders)
    return dict(first_full_start_minus_last_feature_ns=first_full - last,
                last_feature_end_ns=last,
                earliest_prerequisites_end_ns=earliest,
                earliest_minus_last_feature_ns=earliest - last,
                activation_overlap_excluded=earliest > last,
                earliest_holders=[row["chunk"] for row in holders if row["prerequisites_end_ns"] == earliest],
                holders=holders)


def inspect(host, source, evidence, data, blocks, control=order.FOREST):
    # Re-validate stage coverage, independence, metadata and original save
    # hashes before interpreting any ordered replay as a stock comparison.
    order.inspect(source, evidence, data, verify=True, control=control)
    bounds = {}
    for trial in order.TRIALS:
        observations = order.limited_read(evidence / trial / "observed.tsv", 2 * 1024**2)
        visits = order.parse(observations.decode("ascii"), control)
        bounds[trial] = full_bounds(visits["features"], visits["full"], control.target)
    tables = registry(data)
    known = block_names(blocks, tables[2])
    mapping = biome_map(host / "biomes.tsv", tables[1])
    return {
        "data_version": JAVA_26_3.data_version, "seed": control.seed, "target": control.target,
        "full_bounds": bounds,
        "stage": "host before activation vs stopped saves",
        "evidence_sha256": digest(evidence / "summary.json"),
        "comparisons": {scene: compare_scene(host / scene, source, evidence, tables, known, mapping, control)
                        for scene in HOSTS},
    }


def require_matched(report):
    """Gate the two corresponding full windows, leaving the traversal controls diagnostic."""
    for scene in order.TRIALS:
        window = report["comparisons"][scene][scene]["full"]
        require(window["chunks"] == len(CHUNKS), f"{scene}: incomplete comparison")
        for field, count in (("blocks", BLOCKS), ("biomes", QUARTS)):
            totals = window[field]
            require(totals["compared"] == len(CHUNKS) * count and totals["different"] == 0,
                    f"{scene}: mismatched or missing {field}")
        require(window["block_ticks"]["exact_queue_matches"] == len(CHUNKS),
                f"{scene}: ordered block tick queues differ")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, type=Path, help="directory containing the three host replays")
    parser.add_argument("--spruce", action="store_true", help="use the seed 12345 spruce control")
    parser.add_argument("--source", type=Path)
    parser.add_argument("--evidence", type=Path)
    parser.add_argument("--blocks", type=Path, default=BASE / "repeat/blocks.tsv")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--require-matched", action="store_true",
                        help="fail on any corresponding state, quart or retained block queue mismatch")
    args = parser.parse_args()
    try:
        control = order.SPRUCE if args.spruce else order.FOREST
        report = inspect(args.host, args.source or control.study / "one",
                         args.evidence or control.study / "evidence", args.data, args.blocks, control)
        if args.require_matched:
            require_matched(report)
    except (OSError, ValueError, IndexError, KeyError, TypeError, EOFError, struct.error) as error:
        parser.exit(1, f"26.3 ordered host comparison failed: {error}\n")
    print(json.dumps(report, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
