"""Capture or verify the stock Java 26.3 Overworld terrain stage with structures enabled."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile
import zipfile

from live263 import BASE, ROOT, metadata, tool, unpack
from live263_check import CASES, requests, require
from live263_structures_check import check

SOURCES = ("LiveStatus.java", "LiveTerrain.java", "LiveStructures.java", "LiveStructureDensity.java")


def generate(folder, cases, jar):
    require(BASE.resolve() in folder.parents, "Use a new output directory under test/runs/live263")
    require(len(set(cases)) == len(cases), "Duplicate case")
    folder.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=folder) as temp:
        work = Path(temp)
        cp = unpack(jar.read_bytes(), work)
        subprocess.run([tool("javac"), "-J-Xmx512m", "-J-XX:ActiveProcessorCount=2",
                        "-proc:none", "-cp", cp, "-d", ".", *(ROOT / file for file in SOURCES)],
                       check=True, cwd=work)
        java = [tool("java"), "-XX:ActiveProcessorCount=2", "-Xmx2G", "-cp", cp]
        graph = subprocess.check_output([*java, "LiveStatus"], cwd=work, text=True)
        require(graph.startswith("pyramid\tstatus\t"), "Expected the vanilla dependency table")
        (folder / "graph.tsv").write_bytes(graph.encode("utf-8"))
        for case in cases:
            path = folder / (case + ".txt")
            path.write_text("".join(f"{seed} {x} {z}\n" for seed, x, z in requests(case)),
                            encoding="ascii")
            subprocess.run([*java, "LiveStructures", path, folder / case], cwd=work, check=True)


def summary(directory, cases, data):
    result = metadata(directory, cases, data)
    result["structures"] = True
    for case in cases:
        result["fixtures"][case]["structures"] = check(directory, case)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=BASE / "structures")
    parser.add_argument("--cases", nargs="+", choices=CASES,
                        help="default: pilot negative, or all recorded cases with --verify")
    parser.add_argument("--data", type=Path, help="verified 26.3 cache including reports")
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--verify", action="store_true", help="recheck a capture without Java")
    args = parser.parse_args()
    folder = args.out.resolve()
    manifest = folder / "summary.json"
    try:
        if args.verify:
            require(not args.cases, "Verification uses all cases in summary.json")
            saved = json.loads(manifest.read_text(encoding="utf-8"))
            cases = list(saved["fixtures"])
            require(cases and set(cases) <= CASES.keys(), "Unexpected recorded cases")
            result = summary(folder, cases, args.data)
            require(result == saved, "Structure fixtures differ from summary.json")
        else:
            cases = args.cases or ["pilot", "negative"]
            generate(folder, cases, args.jar)
            result = summary(folder, cases, args.data)
            with manifest.open("x", encoding="utf-8") as stream:
                json.dump(result, stream, indent=2, sort_keys=True)
    except (ValueError, KeyError, TypeError, IndexError, EOFError, OSError,
            subprocess.CalledProcessError, zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 structured terrain capture failed: {error}\n")
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
