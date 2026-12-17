"""Extend a private copy of the frozen 26.4 pilot. Never pass the source to a writer."""

import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import nbtlib

import compare
from check_decorated import BASE, DIM, ROOT, profile, require, trial
from check_dependencies import footprint, inventory

CENTER = (17408, 16384)
AREA = [[1086, 1089], [1022, 1025]]


def hashes(root):
    return {path.relative_to(root): hashlib.sha256(path.read_bytes()).digest()
            for path in root.rglob("*") if path.is_file()}


def exercise(binary, data, source, folder):
    require(profile(source) == (12345, True, "normal"), "Expected the normal 12345 pilot")
    require(not any(p.is_symlink() or p.resolve() != p for p in source.rglob("*")),
            "Expected only ordinary files and directories")
    world = folder / "expanded"
    shutil.copytree(source, world)
    command = [str(binary), "expand", str(world), "--center", *map(str, CENTER),
               "--side", "64", "--threads", "2", "--data", str(data)]
    before = hashes(world)
    old = inventory(world / DIM / "region")
    targets = [(x, z) for x in range(1086, 1090) for z in range(1022, 1026)]
    added = {pos for center in targets for pos, _ in footprint(center)}
    require(not old.intersection(added), "Selection overlaps old terrain")
    preview = subprocess.check_output(command, text=True, encoding="utf8")
    print(preview, flush=True)
    require(before == hashes(world), "Preview changed the copy")
    match = re.search(r"Approval token ([0-9a-f]{64})", preview)
    require(match is not None, "Expected an expansion approval")
    confirm = [*command, "--confirm", match[1]]
    subprocess.run(confirm, check=True)
    compare.region.cache_clear()
    final = hashes(world)
    for name, digest in before.items():
        if name != Path("session.lock"):
            require(final.get(name) == digest, f"Replaced old data {name}")
    require(inventory(world / DIM / "region") == old | added, "Unexpected slot membership")
    game_time = nbtlib.load(source / "level.dat")["Data"]["Time"]
    for x, z in added:
        record = compare.read(world / DIM / "region", x, z)
        require(record["LastUpdate"] == game_time, f"Incorrect save clock at {x},{z}")
        require((record["status"] == "minecraft:full") == ((x, z) in targets),
                f"Incorrect target status at {x},{z}")
    subprocess.run([str(binary), "verify", str(world), "64", *map(str, CENTER),
                    "--seed", "12345"], check=True)
    require(subprocess.run(confirm, capture_output=True, check=False).returncode == 1,
            "Old approval unexpectedly succeeded")
    repeated = subprocess.check_output(command, text=True, encoding="utf8")
    require("Nothing to change" in repeated and "Approval token" not in repeated,
            "Expected an all-skipped repeat")
    require(hashes(world) == final, "Stale or repeated expansion changed files")
    print(f"Retained {len(old)} old slots, added {len(added)} including {len(targets)} targets")
    return world


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--data", type=Path, default=ROOT.parent / "runs/data-dev/26.4")
    parser.add_argument("--reload", action="store_true", help="Load a separate witness copy twice")
    parser.add_argument("--accept-eula", action="store_true")
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.4server.jar")
    parser.add_argument("--java", default=str(Path(os.environ["JAVA_HOME"]) / "bin/java")
                        if "JAVA_HOME" in os.environ else "java")
    args = parser.parse_args()
    if args.reload and not args.accept_eula:
        parser.error("--reload requires --accept-eula")
    BASE.mkdir(parents=True, exist_ok=True)
    folder = Path(tempfile.mkdtemp(prefix="expand-", dir=BASE))
    print(folder, flush=True)
    source = ROOT.parent / "runs/pilot/02-frozen/world"
    world = exercise(args.binary.resolve(strict=True), args.data.resolve(strict=True), source, folder)
    if args.reload:
        args.witness = True
        witness = folder / "reload"
        witness.mkdir()
        trial(world, witness, AREA, args, "overworld")


if __name__ == "__main__":
    main()
