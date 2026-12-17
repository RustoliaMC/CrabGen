"""Capture isolated Java Edition 26.3 Overworld terrain and status dependencies."""

import argparse
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

from live263_check import CASES, audit, digest, requests, require
from prepare_data import JAVA_26_3, load_inner
from vanilla import ROOT

BASE = ROOT.parent / "runs/live263"
SOURCES = ("LiveStatus.java", "LiveTerrain.java", "LiveDensity.java")


def unpack(bundle, work):
    """Use only the pinned application and libraries bundled with this release."""
    inner = load_inner(bundle, JAVA_26_3.version)
    with zipfile.ZipFile(io.BytesIO(bundle)) as archive:
        files = sorted(f for f in archive.namelist()
                       if f.startswith("META-INF/libraries/") and f.endswith(".jar"))
        (work / "server.jar").write_bytes(inner)
        for index, name in enumerate(files):
            (work / f"lib{index}.jar").write_bytes(archive.read(name))
    return os.pathsep.join([".", "server.jar", *[f"lib{i}.jar" for i in range(len(files))]])


def tool(name):
    return str(Path(os.environ["JAVA_HOME"]) / "bin" / name) if "JAVA_HOME" in os.environ else name


def generate(folder, cases, jar):
    require(BASE.resolve() in folder.parents, "Output must be a new directory under test/runs/live263")
    require(len(set(cases)) == len(cases), "Duplicate case")
    folder.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=folder) as temp:
        work = Path(temp)
        cp = unpack(jar.read_bytes(), work)
        subprocess.run([tool("javac"), "-J-Xmx1G", "-J-XX:ActiveProcessorCount=3",
                        "-proc:none", "-cp", cp, "-d", ".", *(ROOT / file for file in SOURCES)],
                       check=True, cwd=work)
        java = [tool("java"), "-XX:ActiveProcessorCount=3", "-Xmx3500m", "-cp", cp]
        graph = subprocess.check_output([*java, "LiveStatus"], cwd=work, text=True)
        require(graph.startswith("pyramid\tstatus\t"), "Expected the vanilla dependency table")
        (folder / "graph.tsv").write_bytes(graph.encode("utf-8"))
        subprocess.run([*java, "LiveDensity", folder / "density.bin"], cwd=work, check=True)
        for case in cases:
            path = folder / (case + ".txt")
            path.write_text("".join(f"{seed} {x} {z}\n" for seed, x, z in requests(case)),
                            encoding="ascii")
            subprocess.run([*java, "LiveTerrain", path, folder / case], cwd=work, check=True)


def metadata(folder, cases, data):
    # Captures made before the density audit still carry a valid terrain summary.
    density = folder / "density.bin"
    extra = {}
    if density.exists():
        require(density.stat().st_size == 4 * (16 + 2 * 4 * (98304 + 3072)), "Density layout")
        extra["density_sha256"] = digest(density)
    return {
        **extra,
        "version": JAVA_26_3.version,
        "data_version": JAVA_26_3.data_version,
        "server_sha256": JAVA_26_3.server,
        "inner_sha256": JAVA_26_3.inner,
        "stage": "minecraft:terrain",
        "preset": "normal",
        "dimension": "minecraft:overworld",
        "structures": False,
        "game_ticks": 0,
        "tables": {name: digest(folder / name) for name in ("graph.tsv", "biomes.tsv", "blocks.tsv")},
        "fixtures": audit(folder, cases, data),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=BASE / "terrain")
    parser.add_argument("--cases", nargs="+", choices=CASES,
                        help="default: pilot negative, or all recorded cases with --verify")
    parser.add_argument("--data", type=Path, help="also verify against the pinned 26.3 cache with reports")
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--verify", action="store_true", help="recheck stored data without Java")
    args = parser.parse_args()
    out = args.out.resolve()
    manifest = out / "summary.json"
    try:
        if args.verify:
            require(not args.cases, "Verification uses all cases in summary.json")
            saved = json.loads(manifest.read_text(encoding="utf-8"))
            cases = list(saved["fixtures"])
            require(cases and set(cases) <= CASES.keys(), "Unexpected recorded cases")
            result = metadata(out, cases, args.data)
            require(result == saved, "Fixture files differ from summary.json")
        else:
            cases = args.cases or ["pilot", "negative"]
            generate(out, cases, args.jar)
            result = metadata(out, cases, args.data)
            with manifest.open("x", encoding="utf-8") as stream:
                json.dump(result, stream, sort_keys=True, indent=2)
    except (ValueError, KeyError, TypeError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 terrain capture failed: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
