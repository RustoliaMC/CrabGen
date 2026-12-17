"""Verify dry glow lichen support loss using Java 26.3 callbacks and two frozen saves."""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

import compare
from live263 import BASE, tool, unpack
from live263_activation import FACES
from live263_bubble import square
from live263_check import require
from live263_window import decode, owner_file, registry
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

OUTPUT = BASE / "lichen-study"
FACE_NAMES = ("west", "east", "north", "south", "down", "up")
CHUNK = (1022, 1028)
EAST = (16367, -26, 16460)
EAST_UP = (16367, -30, 16460)
STOCK = [BASE / "full-structures" / name for name in ("01-frozen", "02-frozen")]


def states(ids):
    table = {0: ids["minecraft:air"]}
    for mask in range(1, 64):
        properties = {name: str(bool(mask & (1 << i))).lower() for i, name in enumerate(FACE_NAMES)}
        properties["waterlogged"] = "false"
        key = compare.state(dict(id="minecraft:glow_lichen", properties=properties))
        table[mask] = ids[key]
    require(len(set(table.values())) == 64, "Expected all 63 dry attachment shapes and air")
    return table


def sites(ids, table):
    air, stone, tuff = (ids["minecraft:" + key] for key in ("air", "stone", "polished_tuff"))
    yield dict(name="east", pos=list(EAST), initial=table[2], neighbors=[air] * 6, marks=1)
    yield dict(name="east_up", pos=list(EAST_UP), initial=table[34], neighbors=[air] * 5 + [tuff], marks=2)
    # Every nonempty arrangement and every subset of its original support.
    for attached in range(1, 64):
        for retained in range(64):
            if retained & ~attached:
                continue
            # An attachment cannot appear on an unrelated full cube.
            supports = retained if retained & 1 else retained | (63 ^ attached)
            neighbors = [stone if supports & (1 << i) else air for i in range(6)]
            yield dict(name=f"faces-{attached}-{retained}", pos=[-1, -30, -5],
                       initial=table[attached], neighbors=neighbors, marks=2)


def extract(directory, tables, before):
    region = None
    if not before:
        trial = square(directory, CHUNK, structures=True)
        require(trial.seed == 12345, "Expected a seed 12345 structured square")
        region = trial.region
    data = {}
    for c in (CHUNK, (CHUNK[0] + 1, CHUNK[1])):
        root = owner_file(directory, c) if before else compare.read(region, *c)
        data[c] = decode(root, c, tables)

    def cell(pos):
        x, y, z = pos
        index = (y + 64) * 256 + (z % 16) * 16 + x % 16
        return int(data[x // 16, z // 16]["blocks"][index])

    center = data[CHUNK]
    targets = (EAST, EAST_UP)
    marks = [tuple(row[2:]) for row in center["posts"] if tuple(row[2:]) in targets]
    require(marks == ([EAST, EAST_UP, EAST_UP] if before else []), "Wrong lichen mark order")
    for key in ("block_ticks", "fluid_ticks"):
        require(not any(tuple(row[1:4]) in targets for row in center[key]), f"Unexpected lichen {key}")
    return [(cell(p), [cell(tuple(a + b for a, b in zip(p, offset))) for offset in FACES])
            for p in targets]


def compare_sites(owner, stock, tables, cases):
    if owner:
        expected = [(c["initial"], c["neighbors"]) for c in cases[:2]]
        require(extract(owner, tables, True) == expected, "Different owner lichen inputs")
    require(len(stock) == 2 and stock[0].resolve() != stock[1].resolve(), "Expected two separate frozen saves")
    for directory in stock:
        expected = [(c["results"][-1], c["neighbors"]) for c in cases[:2]]
        require(extract(directory, tables, False) == expected, f"Different lichen result in {directory}")


def run(scenes, jar, work):
    cp = unpack(jar.read_bytes(), work)
    flags = ["-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC", "-Xmx360m", "-Djava.io.tmpdir=."]
    subprocess.run([tool("javac"), *["-J" + f for f in flags],
                    "-proc:none", "-cp", cp, "-d", ".", ROOT / "LiveStatus.java",
                    Path(__file__).with_name("LiveLichen.java").resolve()], cwd=work, check=True)
    (work / "sites.json").write_text(json.dumps(scenes), encoding="utf-8")
    subprocess.run([tool("java"), *flags, "-cp", cp, "LiveLichen"], cwd=work, check=True)
    return json.loads((work / "traces.json").read_text(encoding="utf-8"))


def validate(site, trace, table, ids):
    require(set(trace) == {"name", "ticks", "results", "steps", "light", "heights", "randomCalls"},
            "Unexpected callback fields")
    require(trace["name"] == site["name"] and type(trace["ticks"]) is int and trace["ticks"] == 0,
            "Unexpected site or dry tick")
    before = {v: k for k, v in table.items()}.get(site["initial"])
    require(before and site["marks"] in (1, 2) and len(site["neighbors"]) == 6, "Invalid input shape")
    supports = (ids["minecraft:polished_tuff"], ids["minecraft:stone"])
    for key in ("results", "steps", "light", "heights", "randomCalls"):
        require(len(trace[key]) == site["marks"], f"Wrong number of {key} entries")
    for i in range(site["marks"]):
        require(trace["randomCalls"][i] == 6, "Unexpected shape callback count")
        mask = before
        steps = []
        for face, neighbor in enumerate(site["neighbors"]):
            if neighbor == table[0]:
                mask &= ~(1 << face)
            else:
                require(neighbor in supports, "Unknown attachment support")
            steps.append(table[mask])
        require(trace["steps"][i] == steps, f"Unexpected face transitions in {site['name']}")
        require(trace["results"][i] == table[mask], f"Wrong final state in {site['name']}")
        removed = bool(before and not mask)
        require(trace["light"][i] is removed and trace["heights"][i] is removed,
                f"Unexpected light or height in {site['name']}")
        before = mask
    return {**site, **trace}


def audit(scenes, traces, table, ids):
    require(len(scenes) == len(traces) == 730, "Unexpected case count")
    cases = [validate(site, trace, table, ids) for site, trace in zip(scenes, traces, strict=True)]
    return dict(version=1, data_version=JAVA_26_3.data_version,
                server_sha256=JAVA_26_3.server, faces=list(FACE_NAMES), cases=cases)


def destination(path):
    folder = path.resolve()
    require(BASE.resolve() in folder.parents and OUTPUT.resolve() in folder.parents and not folder.exists(),
            f"Expected fresh output under {OUTPUT}")
    return folder


def inspect(args):
    folder = args.out.resolve() if args.verify else destination(args.out)
    tables = registry(args.data)
    ids = tables[0]
    table = states(ids)
    scenes = list(sites(ids, table))
    target = folder / "lichen.json"
    if args.verify:
        require(0 < target.stat().st_size <= 1024 * 1024, "Unexpected lichen file size")
        saved = json.loads(target.read_text(encoding="utf-8"))
        traces = [{key: v for key, v in case.items() if key not in ("pos", "initial", "neighbors", "marks")}
                  for case in saved["cases"]]
    else:
        folder.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=folder.parent) as temp:
            traces = run(scenes, args.jar, Path(temp))
    record = audit(scenes, traces, table, ids)
    compare_sites(args.owner, args.stock, tables, record["cases"])
    if args.verify:
        require(saved == record, "Changed lichen cases or metadata")
    else:
        folder.mkdir()
        with target.open("x", encoding="utf-8") as stream:
            json.dump(record, stream, separators=(",", ":"))

    def outcome(case):
        if case["results"][0] == case["initial"]:
            return "unchanged"
        return "removed" if case["results"][0] == table[0] else "reduced"

    return Counter(map(outcome, record["cases"]))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUTPUT / "stock")
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--stock", type=Path, nargs=2, default=STOCK)
    parser.add_argument("--owner", type=Path, help="also verify the pre-activation Rustolia window")
    parser.add_argument("--verify", action="store_true", help="recheck the saved probe without Java")
    try:
        print(json.dumps(inspect(parser.parse_args()), sort_keys=True))
    except (OSError, ValueError, KeyError, IndexError, TypeError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 dry lichen audit failed: {error}\n")


if __name__ == "__main__":
    main()
