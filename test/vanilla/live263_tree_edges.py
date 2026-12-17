"""Check Java 26.3 tree edge callbacks and saved proto ticks without starting a server."""

import argparse
from collections import Counter
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

from prepare_data import JAVA_26_3, ROOT, digest

OUTPUT = ROOT.parent / "runs/live263/tree-edges"
CENTER = (-1, 64, -1)
FACES = ((0, 0, -1), (0, 0, 1), (0, -1, 0), (0, 1, 0), (-1, 0, 0), (1, 0, 0))
SUPPORTS = ("spruce_log", "oak_wood", "stripped_oak_log", "stripped_spruce_wood",
            "crimson_stem", "warped_hyphae", "mangrove_log")
JAVA_FLAGS = ("-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC", "-XX:TieredStopAtLevel=1",
              "-Xms16m", "-Xmx164m", "-Xss512k", "-XX:MaxMetaspaceSize=78m",
              "-XX:ReservedCodeCacheSize=25m", "-XX:MaxDirectMemorySize=12m",
              "-XX:-UsePerfData", "-Djava.io.tmpdir=.")


def state(name, **properties):
    return dict(id="minecraft:" + name, **properties)


def leaf(distance, wet=False, kind="spruce_leaves", persistent=False):
    return state(kind, distance=distance, wet=wet, persistent=persistent)


def shift(pos, delta):
    return tuple(a + b for a, b in zip(pos, delta, strict=True))


def scene(name, inside, outside=None, *, prior=(), roots=False, passes=1):
    """Supply every occupied cell and exactly its exposed halo. Stone is inert."""
    fringe = {shift(p, d) for p in inside for d in FACES} - inside.keys()
    outside = outside or {}
    if not inside or not outside.keys() <= fringe:
        raise ValueError(f"Invalid shape or halo for {name}")
    cells = []
    for pos in sorted(inside.keys() | fringe):
        value = inside.get(pos, outside.get(pos, state("stone")))
        cells.append(dict(x=pos[0], y=pos[1], z=pos[2], inside=pos in inside, **value))
    return dict(name=name, cells=cells, prior=list(prior), deriveRoots=roots, passes=passes)


def single(name, cell, adjacent, **kwargs):
    sides = {shift(CENTER, face): value for face, value in zip(FACES, adjacent, strict=True)}
    return scene(name, {CENTER: cell}, sides, **kwargs)


def prior(queue, name, priority):
    x, y, z = CENTER
    return dict(queue=queue, x=x, y=y, z=z, id="minecraft:" + name, delay=17, priority=priority)


def scenes():
    """Exercise both sides of each face, including across negative chunk boundaries."""
    logs = [state(name) for name in SUPPORTS[:6]]
    for distance in range(1, 8):
        for wet in (False, True):
            label = "wet" if wet else "dry"
            yield single(f"{label}_{distance}_logs", leaf(distance, wet), logs)

    sand, red, gravel = map(state, ("sand", "red_sand", "gravel"))
    stone, log = state("stone"), state("spruce_log")
    water = state("water")
    yield single("outside_leaves", log, [
        leaf(1), leaf(2), leaf(1, True), leaf(7, True), leaf(2, persistent=True),
        leaf(1, True, kind="azalea_leaves", persistent=True)])
    fringe = [log, leaf(2, kind="azalea_leaves"), sand, gravel, red, water]
    yield single("mixed_fringe", leaf(1, True), fringe)
    yield single("two_passes", leaf(1, True), fringe, passes=2, prior=[
        prior("block", "spruce_leaves", -1), prior("block", "spruce_leaves", 1),
        prior("block", "oak_leaves", 2), prior("fluid", "flowing_water", 1),
        prior("fluid", "water", -2)])
    yield single("source_inside", water, [state("water", level=i) for i in (1, 2, 7, 8, 9, 15)])
    yield single("source_outside", state("water", level=7), [
        water, state("water", level=2), leaf(2, True), stone, water, state("water", level=8)])
    yield single("no_source", state("water", level=8),
                 [state("water", level=i) for i in (1, 7, 8, 10, 14, 15)])
    yield single("flowing_lava", state("lava", level=4),
                 [water, stone, stone, stone, state("lava"), stone])
    yield single("source_over_magma", water, [stone, stone, state("magma_block"), stone, stone, stone])
    yield single("source_over_soul_sand", state("soul_sand"), [stone, stone, stone, water, stone, stone])
    for wet in (False, True):
        yield scene("wet_roots" if wet else "dry_roots",
                    {CENTER: state("mangrove_roots", wet=wet), (-1, 65, -1): state("mangrove_log")},
                    roots=True)
    yield single("outside_root", state("mangrove_log"),
                 [stone, stone, stone, stone, stone, state("mangrove_roots", wet=True)])
    # Irregular shape across four chunks. The same outside gravel faces two
    # occupied cells. Its first request must survive in its own chunk queue.
    yield scene("canopy", {
        (-17, 65, 15): log, (-16, 65, 15): leaf(1), (-16, 65, 16): leaf(2, True),
        (-16, 66, 15): leaf(2), (-16, 66, 16): leaf(3), (-15, 65, 16): leaf(3, True),
    }, {
        (-17, 65, 16): gravel, (-16, 64, 15): sand, (-15, 66, 16): red,
        (-15, 65, 15): water, (-16, 66, 17): leaf(4, True, kind="oak_leaves"),
        (-16, 65, 17): state("water", level=3),
    })


def faces(inside):
    """Sort exposed pairs by scan line and signed face, without scanning a bounding volume."""
    for a, b, c in ((0, 1, 2), (2, 0, 1), (1, 2, 0)):
        for p in sorted(inside, key=lambda v: (v[a], v[b], v[c])):
            for sign in (-1, 1):
                other = list(p)
                other[c] += sign
                q = tuple(other)
                if q not in inside:
                    yield p, q


def source(cell):
    return cell.get("wet", False) or (cell["id"] in ("minecraft:water", "minecraft:lava")
                                      and not cell.get("level", 0))


def requests(cell, other, down):
    """Predict the selected stock block callbacks, including their original delays."""
    name = cell["id"].removeprefix("minecraft:")
    if cell.get("wet"):
        yield "fluid", "minecraft:water", 5
    if "distance" in cell:
        if cell["distance"] != 1 or other["id"].removeprefix("minecraft:") not in SUPPORTS:
            yield "block", cell["id"], 1
    elif name in ("sand", "red_sand", "gravel"):
        yield "block", cell["id"], 2
    elif name in ("water", "lava"):
        if source(cell) or source(other):
            fluid = name if source(cell) else "flowing_" + name
            yield "fluid", "minecraft:" + fluid, 5 if name == "water" else 30
        if down and name == "water" and source(cell) and other["id"] in (
                "minecraft:magma_block", "minecraft:soul_sand"):
            yield "block", cell["id"], 20
    elif name not in (*SUPPORTS, "stone", "magma_block", "soul_sand", "mangrove_roots"):
        raise ValueError(f"Unsupported synthetic block {name}")


def expected(case):
    cells = {(cell["x"], cell["y"], cell["z"]): cell for cell in case["cells"]}
    inside = {pos for pos, cell in cells.items() if cell["inside"]}
    events, seen, packed = [], set(), {}
    order = 0

    def tick(pos, queue, key, delay, priority=0):
        nonlocal order
        identity = (queue, pos, key)
        accepted = identity not in seen
        events.append([queue, *pos, key, delay, priority, order, int(accepted)])
        order += 1
        if accepted:
            seen.add(identity)
            chunk = f"{queue}:{pos[0] // 16},{pos[2] // 16}"
            packed.setdefault(chunk, []).append([*pos, key, 0, priority])

    for early in case["prior"]:
        tick((early["x"], early["y"], early["z"]), early["queue"], early["id"],
             early["delay"], early["priority"])
    for _ in range(case["passes"]):
        for p, q in faces(inside):
            events.extend([["read", *p, cells[p]["id"]], ["read", *q, cells[q]["id"]]])
            for here, other in ((p, q), (q, p)):
                events.append(["random"])
                for request in requests(cells[here], cells[other], other[1] < here[1]):
                    tick(here, *request)
    return dict(name=case["name"], events=events, packed=packed)


def audit(cases, traces):
    """Compare ordered attempts separately from the first accepted entry per key."""
    names = [c["name"] for c in cases]
    if not names or len(set(names)) != len(names) or [t["name"] for t in traces] != names:
        raise ValueError("Missing, reordered or duplicate cases")
    totals = Counter()
    for case, trace in zip(cases, traces, strict=True):
        name = case["name"]
        want = expected(case)
        if trace.keys() != want.keys() or not isinstance(trace["events"], list):
            raise ValueError(f"{name}: unexpected trace format")
        if len(trace["events"]) != len(want["events"]):
            raise ValueError(f"{name}: event count")
        for index, (actual, predicted) in enumerate(zip(trace["events"], want["events"], strict=True)):
            if actual != predicted:
                raise ValueError(f"{name} event {index}: expected {predicted}, got {actual}")
            if actual[0] == "random":
                totals["callbacks"] += 1
            if actual[0] in ("block", "fluid"):
                totals["requests"] += 1
                totals["saved_" + actual[0]] += actual[-1]
        if trace["packed"] != want["packed"]:
            raise ValueError(f"{name}: packed queue mismatch")
        totals["prior"] += len(case["prior"])
        totals["cases"] += 1
    return dict(totals)


def run(jar, inputs, work):
    from live263 import tool, unpack

    cp = unpack(jar.read_bytes(), work)
    subprocess.run([tool("javac"), *["-J" + flag for flag in JAVA_FLAGS],
                    "-proc:none", "-cp", cp, "-d", ".", ROOT / "LiveStatus.java",
                    ROOT / "LiveTreeEdges.java"], cwd=work, check=True)
    (work / "scenes.json").write_text(json.dumps(inputs), encoding="utf-8")
    subprocess.run([tool("java"), *JAVA_FLAGS, "-cp", cp, "LiveTreeEdges", "scenes.json",
                    "traces.json"], cwd=work, check=True)
    return json.loads((work / "traces.json").read_text(encoding="utf-8"))


def encode(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode("utf-8")


def summary(inputs, traces):
    return dict(version=JAVA_26_3.version, data_version=JAVA_26_3.data_version,
                server_sha256=JAVA_26_3.server, inner_sha256=JAVA_26_3.inner,
                synthetic=True, game_ticks=0, inputs_sha256=digest(encode(inputs)),
                traces_sha256=digest(encode(traces)), counts=audit(inputs, traces))


def generate(folder, jar):
    if OUTPUT.resolve() not in folder.parents or folder.exists():
        raise ValueError(f"Use a new output directory under {OUTPUT}")
    folder.parent.mkdir(parents=True, exist_ok=True)
    inputs = list(scenes())
    with tempfile.TemporaryDirectory(dir=folder.parent) as temp:
        traces = run(jar, inputs, Path(temp))
    result = summary(inputs, traces)
    folder.mkdir()
    for name, data in (("scenes", inputs), ("traces", traces), ("summary", result)):
        with (folder / f"{name}.json").open("xb") as stream:
            stream.write(encode(data))
    return result


def verify(folder):
    inputs = list(scenes())
    traces = json.loads((folder / "traces.json").read_text(encoding="utf-8"))
    result = summary(inputs, traces)
    for name, data in (("scenes", inputs), ("traces", traces), ("summary", result)):
        if (folder / f"{name}.json").read_bytes() != encode(data):
            raise ValueError(f"Changed {name}.json")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--out", type=Path, default=OUTPUT / "stock")
    parser.add_argument("--verify", action="store_true", help="check an existing capture without Java")
    args = parser.parse_args()
    folder = args.out.resolve()
    try:
        result = verify(folder) if args.verify else generate(folder, args.jar)
        print(json.dumps(result["counts"], sort_keys=True))
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 tree edge audit failed: {error}\n")


if __name__ == "__main__":
    main()
