"""Check the public consumer and both engine configurations without running a server."""

import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
BASE = {"crabgen-engine", "crabgen-data", "crabgen-worldgen", "crabgen-nbt"}
DESKTOP = {"clap", "egui", "eframe", "winit"}


def check(package, providers, *, reference=False):
    args = ["cargo", "tree", "--locked", "-p", package, "--edges", "normal,build",
            "--prefix", "none", "--format", "{p}"]
    if not reference:
        args.extend(["--no-default-features", "--features", ",".join(sorted(providers))])
    tree = subprocess.check_output(args, cwd=ROOT, text=True)
    names = {row.split()[0] for row in tree.splitlines() if row.strip()}
    local = {name for name in names if name == "crabgen" or name.startswith("crabgen-")}
    expected = BASE | {package} | {f"crabgen-{feature}" for feature in providers}
    if local != expected or names & DESKTOP:
        raise SystemExit(f"{package} dependency mismatch: {sorted(local ^ expected | (names & DESKTOP))}")
    print(package, *sorted(providers), "isolated")


def main():
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"], cwd=ROOT))
    consumer = next(p for p in metadata["packages"] if p["name"] == "crabgen-reference")
    if [dep["name"] for dep in consumer["dependencies"]] != ["crabgen-engine"]:
        raise SystemExit("The reference consumer must depend on the engine alone")
    check("crabgen-reference", {"java-26-3"}, reference=True)
    for providers in [{"java-26-3"}, {"java-26-4"}, {"java-26-3", "java-26-4"}]:
        check("crabgen-engine", providers)


if __name__ == "__main__":
    main()
