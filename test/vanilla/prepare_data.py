"""Prepare a pinned, local 26.4 worldgen data cache for development.

The default operation only needs the Python standard library. --reports also
uses Java 25 once to run Minecraft's built-in data generator in isolation.
"""
import argparse
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time
import zipfile

from vanilla import ROOT, SHA256

VERSION = "26.4"
DATA_VERSION = 5136
INNER = "META-INF/versions/26.4/server-26.4.jar"
INNER_SHA256 = "1f599a361965ad5026d7398d4109713217d0507e1b7b13acb8192a0a860279c7"
CACHE_ROOT = ROOT.parent / "runs" / "data-dev"
PREFIXES = (
    "worldgen/", "dimension_type/", "structure/", "tags/block/", "tags/fluid/",
    "tags/worldgen/", "tags/entity_type/", "context_int_provider/",
    "context_float_provider/", "block_transformer/",
)
REPORTS = (
    "reports/blocks.json",
    "reports/registries.json",
    "reports/biome_parameters/minecraft/overworld.json",
    "reports/biome_parameters/minecraft/nether.json",
)
# Pin the expected file set independently of the local manifest.
FINGERPRINTS = {
    False: "f67eb09003086a3424afbd8d3b81ad59ee421ed75966bb5dc490f6eb9fb452d2",
    True: "a41299878a6af2d6d317f3e60d7745614c1e01392598f35b8310f079abdaaf9f",
}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def load_inner(bundle):
    if digest(bundle) != SHA256:
        raise ValueError("Expected the pinned vanilla 26.4 server JAR")
    with zipfile.ZipFile(io.BytesIO(bundle)) as archive:
        inner = archive.read(INNER)
    if digest(inner) != INNER_SHA256:
        raise ValueError("Unexpected inner server JAR")
    return inner


def selected(name):
    prefix = "data/minecraft/"
    return (name.startswith(prefix) and name[len(prefix):].startswith(PREFIXES)
            and name.endswith((".json", ".nbt"))
            and "\\" not in name and ":" not in name
            and all(part not in ("", ".", "..") for part in name.split("/")))


def write_entry(output, name, data):
    path = output / name
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("xb") as f:
        f.write(data)


def extract_data(inner, output):
    with zipfile.ZipFile(io.BytesIO(inner)) as archive:
        version = json.loads(archive.read("version.json"))
        if version["id"] != VERSION or version["world_version"] != DATA_VERSION:
            raise ValueError("Unexpected game or data version")
        for name in archive.namelist():
            if selected(name):
                write_entry(output, name, archive.read(name))


def generate_reports(bundle, output, work, java):
    # Run the exact bytes already verified by load_inner. No server is started.
    jar = work / "server.jar"
    jar.write_bytes(bundle)
    if java is None:
        home = os.environ.get("JAVA_HOME")
        java = str(Path(home) / "bin/java") if home else "java"
    command = [java, "-Xmx1G", "-XX:ActiveProcessorCount=2",
               "-DbundlerMainClass=net.minecraft.data.Main", "-jar", str(jar), "--reports"]
    run = subprocess.run(command, cwd=work, stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, timeout=180, check=False)
    if run.returncode:
        raise ValueError("Data generator failed. Use Java 25.\n"
                         + run.stdout[-1024:].decode("utf8", errors="replace"))
    for name in REPORTS:
        write_entry(output, name, (work / "generated" / name).read_bytes())


def manifest(output, reports):
    files = {}
    for path in output.rglob("*"):
        if path.is_symlink():
            raise ValueError(f"Unexpected symlink in cache: {path}")
        if not path.is_file() or path == output / "manifest.json":
            continue
        name = path.relative_to(output).as_posix()
        files[name] = digest(path.read_bytes())
    lines = "".join(f"{files[name]}  {name}\n" for name in sorted(files))
    fingerprint = digest(lines.encode("utf8"))
    if fingerprint != FINGERPRINTS[reports]:
        raise ValueError(f"Incomplete or modified data cache, got fingerprint {fingerprint}")
    return dict(schema=1, version=VERSION, data_version=DATA_VERSION, server_sha256=SHA256,
                inner_sha256=INNER_SHA256, reports=reports, fingerprint=fingerprint, files=files)


def prepare(jar, output, reports=False, java=None):
    if output.exists():
        raise FileExistsError(f"Refusing to replace {output}. Use --verify or a new path.")
    bundle = jar.read_bytes()
    inner = load_inner(bundle)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as directory:
        work = Path(directory)
        stage = work / "cache"
        extract_data(inner, stage)
        if reports:
            generate_reports(bundle, stage, work, java)
        info = manifest(stage, reports)
        write_entry(stage, "manifest.json",
                    (json.dumps(info, indent=2, sort_keys=True) + "\n").encode("utf8"))
        # Windows scanners can hold a newly written member briefly. Retry
        # transient sharing failures only while the destination is absent.
        for attempt in range(6):
            if output.exists():
                raise FileExistsError(f"Refusing to replace {output}")
            try:
                stage.rename(output)
                break
            except PermissionError as error:
                if getattr(error, "winerror", None) not in (5, 32) or attempt == 5:
                    raise
                time.sleep(0.1 * (attempt + 1))
    return info


def verify(output):
    actual = json.loads((output / "manifest.json").read_bytes())
    if not isinstance(actual, dict) or type(actual.get("reports")) is not bool:
        raise ValueError("Malformed cache manifest")
    expected = manifest(output, actual["reports"])
    if json.dumps(actual, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError("Cache manifest does not match the pinned inputs")
    return expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=CACHE_ROOT / VERSION,
                        help="New directory under test/runs/data-dev (default 26.4)")
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.4server.jar")
    parser.add_argument("--java", help="Java 25 executable (default JAVA_HOME or PATH)")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--reports", action="store_true",
                      help="Also generate block, static registry and biome parameter reports")
    mode.add_argument("--verify", action="store_true", help="Check an existing cache offline")
    args = parser.parse_args()
    output = args.out.resolve()
    if CACHE_ROOT not in output.parents:
        parser.error("Output must be inside test/runs/data-dev")
    if args.java and not args.reports:
        parser.error("--java requires --reports")
    try:
        info = verify(output) if args.verify else prepare(args.jar, output, args.reports, args.java)
    except (OSError, ValueError, subprocess.TimeoutExpired, zipfile.BadZipFile) as error:
        parser.exit(1, f"Preparation failed: {error}\n")
    print(json.dumps({**info, "files": len(info["files"])}, sort_keys=True))


if __name__ == "__main__":
    main()
