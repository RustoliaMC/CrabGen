"""Probe inert support faces, unchanged water and confined lava in stock Java 26.3."""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

from live263 import BASE, tool, unpack
from live263_activation import FACES, input_record, marks, project, registry
from live263_check import require
from live263_wet import CHUNK, SPREAD, WATER, Scene, shift, validate, wet
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

OUTPUT = BASE / "supports"
LAVA = "minecraft:lava"
FLOWING = LAVA + "[level=1]"
FALLING = LAVA + "[level=8]"
CENTER = (-8, -60, -8)


def supports():
    for prefix in ("", "deepslate_"):
        for mineral in ("coal", "copper", "diamond", "emerald", "gold", "iron", "lapis"):
            yield f"minecraft:{prefix}{mineral}_ore"
        for flag in ("false", "true"):
            yield f"minecraft:{prefix}redstone_ore[lit={flag}]"
    for name in ("nether_gold_ore", "nether_quartz_ore", "moss_block", "smooth_basalt", "calcite",
                 "amethyst_block", "budding_amethyst", "sulfur", "cinnabar"):
        yield "minecraft:" + name
    for axis in "xyz":
        yield f"minecraft:spruce_log[axis={axis}]"


def scenes():
    """Keep each candidate and all six attached lichens within one section."""
    ground, lava = Scene(), Scene()
    names = list(supports())
    for i, support in enumerate(names):
        pos = shift(CENTER, (0, 8 * i, 0))
        water = shift(pos, (-4, 0, 0))
        ground.set(pos, support)
        ground.mark(pos)
        ground.set(water, WATER)
        ground.mark(water)
        lava.set(pos, LAVA)
        lava.mark(pos)
        for face, delta in enumerate(FACES):
            adjacent = shift(pos, delta)
            ground.set(adjacent, wet(FACES[face ^ 1]))
            ground.mark(adjacent)
            ground.set(shift(water, delta), support)
            lava.set(adjacent, support)

    # Pair each source with a second source and revisit it. Other faces default to stone.
    for i, delta in enumerate(FACES, len(names)):
        pos = shift(CENTER, (0, 8 * i, 0))
        adjacent = shift(pos, delta)
        lava.set(pos, LAVA)
        lava.set(adjacent, LAVA)
        for mark in (pos, adjacent, pos):
            lava.mark(mark)
    return {"supports": ground, "lava": lava}


@dataclass(frozen=True)
class Control:
    label: str
    center: str
    neighbor: str | None
    direction: int | None

    @property
    def reason(self):
        if self.direction is None:
            return "flowing"
        return "missing" if self.neighbor is None else "open"

    def record(self, ids):
        case = Scene()
        case.set(CENTER, self.center)
        case.mark(CENTER)
        pos = None if self.direction is None else shift(CENTER, SPREAD[self.direction])
        if pos is not None and self.neighbor is not None:
            case.set(pos, self.neighbor)
        before, _ = case.grids(ids)
        data = input_record(before)
        if self.reason == "missing":
            data["cells"] = [row for row in data["cells"] if tuple(row[:3]) != pos]
        return data, marks(before.root)


def controls():
    for label, center in (("flowing", FLOWING), ("falling", FALLING)):
        yield Control(label, center, None, None)
    for i, face in enumerate(("down", "north", "east", "south", "west")):
        for label, neighbor in (("air", "minecraft:air"), ("water", WATER),
                                ("flowing", FLOWING), ("falling", FALLING), ("missing", None)):
            yield Control(f"{label}-{face}", LAVA, neighbor, i)


def validate_control(control, record, rows, trace):
    """Check the exact stopping point. Keep negative evidence separate from completed traces."""
    states = {tuple(cell[:3]): cell[3] for cell in record["cells"]}
    lines = trace.read_text(encoding="utf-8").splitlines()
    require(lines and lines.pop() == control.reason, f"Wrong lava outcome for {control.label}")
    stop = 0 if control.direction is None else control.direction + (control.reason != "missing")
    reads = [shift(CENTER, d) for d in SPREAD[:stop]]
    expected = [(1, "mark", *CENTER, states[CENTER], *record["marks"][0])]
    expected += [(1, "read", *p, states[p]) for p in reads]
    require(lines == ["\t".join(map(str, row)) for row in expected],
            f"Wrong lava trace for {control.label}")
    return dict(case=control.label, reason=control.reason, marks=rows, cells=record["cells"],
                reads=reads, resolved=False)


def validate_lava(scene, result):
    expected = [[i, *shift(p, face)] for i, p in enumerate(scene.visits) for face in SPREAD]
    effects = ("writes", "attempts", "block_ticks", "fluid_ticks", "final_block_ticks", "final_fluid_ticks")
    require(result["reads"] == expected, "Incorrect confined lava read order")
    require(result["resolved"] and not any(result[k] for k in effects), "Unexpected lava effect")


def run_probe(work, names, jar):
    cp = unpack(jar.read_bytes(), work)
    subprocess.run([tool("javac"), "-J-Xmx160m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
                    "-J-Djava.io.tmpdir=.", "-proc:none", "-cp", cp, "-d", ".",
                    ROOT / "LiveStatus.java", ROOT / "LiveActivation.java", ROOT / "LiveSupports.java"],
                   cwd=work, check=True)
    subprocess.run([tool("java"), "-Xmx360m", "-XX:ActiveProcessorCount=1", "-XX:+UseSerialGC",
                    "-Djava.io.tmpdir=.", "-cp", cp, "LiveSupports", "lava", *names],
                   cwd=work, check=True)


def generate(args):
    folder = args.out.resolve()
    require(BASE.resolve() in folder.parents and (folder == OUTPUT.resolve()
            or OUTPUT.resolve() in folder.parents), "Expected output under test/runs/live263/supports")
    require(not folder.exists() or (folder.is_dir() and not any(folder.iterdir())),
            "Use a new or empty directory under test/runs/live263/supports")
    ids = registry(args.data)
    cases = scenes()
    folder.mkdir(parents=True, exist_ok=True)
    results = {}
    with tempfile.TemporaryDirectory(dir=folder) as tmp:
        work = Path(tmp)
        inputs = {name: scene.grids(ids) for name, scene in cases.items()}
        negatives = {c.label: (c, *c.record(ids)) for c in controls()}
        for name, (before, _) in inputs.items():
            (work / f"{name}.json").write_text(json.dumps(input_record(before)), encoding="utf-8")
        for name, (_, record, _) in negatives.items():
            (work / f"{name}.json").write_text(json.dumps(record), encoding="utf-8")
        run_probe(work, negatives, args.jar)
        for name, (before, after) in inputs.items():
            trace = work / f"{name}.tsv"
            result = project(trace, before, after)
            require(result["resolved"], f"Mutation in {name}")
            if name == "lava":
                validate_lava(cases[name], result)
            else:
                validate(cases[name], trace)
            results[name] = dict(result, case=name, synthetic=True)
        rejected = [validate_control(*row, work / f"{name}.tsv") for name, row in negatives.items()]
        results["lava-controls"] = dict(version=1, data_version=JAVA_26_3.data_version,
                                        synthetic=True, chunk=CHUNK, controls=rejected)
    for name, result in results.items():
        with (folder / f"{name}.json").open("x", encoding="utf-8") as stream:
            json.dump(result, stream, separators=(",", ":"))
        if "controls" in result:
            print(name, len(result["controls"]), "negative cases")
        else:
            print(name, sum(map(len, result["marks"])), "marks,", len(result["reads"]), "reads,",
                  len(result["writes"]), "write attempts,", len(result["attempts"]), "tick requests,",
                  len(result["final_fluid_ticks"]), "water ticks")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUTPUT)
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    try:
        generate(parser.parse_args())
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 support probe failed: {error}\n")


if __name__ == "__main__":
    main()
