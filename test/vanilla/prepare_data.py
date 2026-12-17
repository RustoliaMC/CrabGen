"""Prepare a pinned, local Java 26.3 or 26.4 worldgen data cache for development.

The default operation only needs the Python standard library. --reports also
uses Java 25 once to run Minecraft's built-in data generator in isolation.
"""
import argparse
from dataclasses import dataclass
import hashlib
import io
import json
import os
from pathlib import Path
import stat
import subprocess
import tempfile
import time
import zipfile

ROOT = Path(__file__).resolve().parent
VERSION = "26.4"
DATA_VERSION = 5136
SHA256 = "1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d"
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


@dataclass(frozen=True)
class Release:
    version: str
    data_version: int
    server: str
    inner_path: str
    inner: str
    fingerprints: dict[bool, str]


JAVA_26_3 = Release(
    "26.3", 5023,
    "d052f14d7a173734fba553711e5b570162e2f2a313267ee31a21b975a679be64",
    "META-INF/versions/26.3/server-26.3.jar",
    "a362163eec5d1612d520772bc16e5b39c09e3b234fdc045f56bf544284ee8ae6",
    {
        False: "3f88efe775328609e86d50c5cd2c840653e7293434dfa394dc963a6ae0eb345f",
        True: "22e75a6a22bf1361e3cc95e813f28e01bdf563c9f36aacd90eabc5899f42ef8b",
    },
)


def profile(release):
    if release == JAVA_26_3.version:
        return JAVA_26_3
    if release == VERSION:
        return Release(VERSION, DATA_VERSION, SHA256, INNER, INNER_SHA256, FINGERPRINTS)
    raise ValueError(f"Unsupported Java release: {release!r}")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def load_inner(bundle, release=VERSION):
    expected = profile(release)
    if digest(bundle) != expected.server:
        raise ValueError(f"Expected the pinned vanilla {release} server JAR")
    with zipfile.ZipFile(io.BytesIO(bundle)) as archive:
        inner = archive.read(expected.inner_path)
    if digest(inner) != expected.inner:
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


def extract_data(inner, output, release=VERSION):
    expected = profile(release)
    with zipfile.ZipFile(io.BytesIO(inner)) as archive:
        version = json.loads(archive.read("version.json"))
        if version["id"] != release or version["world_version"] != expected.data_version:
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


def read_member(path, limit):
    info = path.lstat()
    if (not stat.S_ISREG(info.st_mode) or info.st_size > limit
            or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
        raise ValueError(f"Invalid or oversized cache member: {path}")
    with path.open("rb") as source:
        data = source.read(info.st_size + 1)
    if len(data) != info.st_size:
        raise ValueError(f"Cache member changed during verification: {path}")
    return data


def cache_members(output):
    # Check links before descending. Only nonempty directories are meaningful.
    stack = [output]
    while stack:
        directory = stack.pop()
        info = directory.lstat()
        if (not stat.S_ISDIR(info.st_mode)
                or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT):
            raise ValueError(f"Invalid cache directory: {directory}")
        count = 0
        for member in directory.iterdir():
            count += 1
            if member.is_dir():
                stack.append(member)
            elif member != output / "manifest.json":
                yield member
        if count == 0:
            raise ValueError(f"Unexpected empty directory in cache fingerprint: {directory}")


def manifest(output, reports, release=VERSION):
    expected = profile(release)
    files = {}
    for path in cache_members(output):
        name = path.relative_to(output).as_posix()
        files[name] = digest(read_member(path, 8 * 1024 * 1024))
    lines = "".join(f"{files[name]}  {name}\n" for name in sorted(files))
    fingerprint = digest(lines.encode("utf8"))
    if fingerprint != expected.fingerprints[reports]:
        raise ValueError(f"Incomplete or modified data cache, got fingerprint {fingerprint}")
    return dict(schema=1, version=release, data_version=expected.data_version,
                server_sha256=expected.server, inner_sha256=expected.inner,
                reports=reports, fingerprint=fingerprint, files=files)


def encode_manifest(info):
    return (json.dumps(info, indent=2, sort_keys=True) + "\n").encode("utf8")


def prepare(jar, output, reports=False, java=None, release=VERSION):
    if output.exists():
        raise FileExistsError(f"Refusing to replace {output}. Use --verify or a new path.")
    bundle = jar.read_bytes()
    inner = load_inner(bundle, release)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as directory:
        work = Path(directory)
        stage = work / "cache"
        extract_data(inner, stage, release)
        if reports:
            generate_reports(bundle, stage, work, java)
        info = manifest(stage, reports, release)
        write_entry(stage, "manifest.json", encode_manifest(info))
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


def verify(output, release=VERSION):
    data = read_member(output / "manifest.json", 512 * 1024)
    actual = json.loads(data)
    if not isinstance(actual, dict) or type(actual.get("reports")) is not bool:
        raise ValueError("Malformed cache manifest")
    if actual.get("version") != release:
        raise ValueError(f"Expected a Java {release} cache manifest")
    expected = manifest(output, actual["reports"], release)
    if data != encode_manifest(expected):
        raise ValueError("Cache manifest does not match the pinned inputs")
    return expected


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", choices=(JAVA_26_3.version, VERSION), default=VERSION,
                        help="Expected vanilla Java release (default 26.4)")
    parser.add_argument("--out", type=Path,
                        help="Directory under test/runs/data-dev (defaults to the version)")
    parser.add_argument("--jar", type=Path,
                        help="Vanilla bundle (default test/vanilla/vanilla<VERSION>server.jar)")
    parser.add_argument("--java", help="Java 25 executable (default JAVA_HOME or PATH)")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--reports", action="store_true",
                      help="Also generate block, static registry and biome parameter reports")
    mode.add_argument("--verify", action="store_true", help="Check an existing cache offline")
    args = parser.parse_args()
    output = (args.out or CACHE_ROOT / args.version).resolve()
    jar = args.jar or ROOT / f"vanilla{args.version}server.jar"
    if CACHE_ROOT not in output.parents:
        parser.error("Output must be inside test/runs/data-dev")
    if args.java and not args.reports:
        parser.error("--java requires --reports")
    try:
        info = (verify(output, args.version) if args.verify else
                prepare(jar, output, args.reports, args.java, args.version))
    except (OSError, ValueError, subprocess.TimeoutExpired, zipfile.BadZipFile) as error:
        parser.exit(1, f"Preparation failed: {error}\n")
    print(json.dumps({**info, "files": len(info["files"])}, sort_keys=True))


if __name__ == "__main__":
    main()
