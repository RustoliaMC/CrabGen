"""Build the documented host outside the workspace. Offline unless --fetch is requested."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

from check_dependencies import BASE, DESKTOP, ROOT
from host_audit import AuditError, locked

URL = "https://github.com/RustoliaMC/CrabGen.git"
HOST = """[package]
name = "contract-consumer"
version = "0.0.0"
edition = "2024"
publish = false
license = "GPL-3.0-only"

[workspace]

[lints.rust]
unsafe_code = "forbid"

"""


def pin(document):
    """Accept only the documented full Git pin, without executing Markdown as TOML."""
    blocks = re.findall(r"(?ms)^```toml\n(\[dependencies\.crabgen-engine\]\n.*?)^```$", document)
    if len(blocks) != 1:
        raise ValueError("expected one engine installation snippet")
    match = re.fullmatch(r'\[dependencies\.crabgen-engine\]\ngit = "' + re.escape(URL) +
                         r'"\nrev = "([a-f0-9]{40})"\ndefault-features = false\n'
                         r'features = \["java-26-3"\]\n', blocks[0])
    if not match:
        raise ValueError("expected a full CrabGen Git pin and only java-26-3")
    return match[1]


def manifest(revision, local):
    source = (f'path = {json.dumps((ROOT / "crates/crabgen-engine").as_posix(), ensure_ascii=False)}'
              if local else f'git = "{URL}"\nrev = "{revision}"')
    return HOST + f"""[dependencies.crabgen-engine]
{source}
default-features = false
features = ["java-26-3"]
"""


def verify(tree):
    names = {row.split()[0] for row in tree.splitlines() if row.strip()}
    packages = {name for name in names if name == "crabgen" or name.startswith("crabgen-")}
    if packages != BASE | {"crabgen-java-26-3"} or names & DESKTOP:
        raise ValueError("unexpected dependency in the independent consumer")


def exercise(root, revision, args):
    (root / "src").mkdir()
    shutil.copyfile(ROOT / "crates/crabgen-reference/src/main.rs", root / "src/main.rs")
    (root / "Cargo.toml").write_text(manifest(revision, args.local), encoding="utf-8")
    env = dict(os.environ)
    env.setdefault("CARGO_TARGET_DIR", str(ROOT / "target"))

    def cargo(*command, capture=False):
        return subprocess.run(["cargo", *command, "--manifest-path", str(root / "Cargo.toml")],
                              cwd=ROOT, env=env, text=True, check=True,
                              stdout=subprocess.PIPE if capture else None).stdout

    cargo("generate-lockfile", *([] if args.fetch else ["--offline"]))
    if args.fetch:
        cargo("fetch", "--locked")
    tree = cargo("tree", "--locked", "--offline", "--prefix", "none",
                 "--edges", "normal,build", "--format", "{p}", capture=True)
    verify(tree)
    if not args.local:
        locked(root, f"git+{URL}?rev={revision}", revision, consumer="contract-consumer")
    cargo("run" if args.run else "build", "--locked", "--offline")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--local", action="store_true", help="use the local engine in place of the Git pin")
    source.add_argument("--fetch", action="store_true", help="allow Cargo to fetch the pin and dependencies")
    parser.add_argument("--run", action="store_true", help="run the example with CRABGEN_DATA_263")
    args = parser.parse_args()
    if args.run and not os.environ.get("CRABGEN_DATA_263"):
        parser.error("--run needs a verified CRABGEN_DATA_263 cache with reports")
    document = (ROOT / "docs/project/integration-contract.md").read_text(encoding="utf-8")
    try:
        revision = pin(document)
        runs = ROOT / "test/runs"
        runs.mkdir(exist_ok=True)
        with TemporaryDirectory(prefix="consumer-", dir=runs) as folder:
            exercise(Path(folder), revision, args)
    except (AuditError, OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Consumer verification failed: {error}\n")
    print("Independent consumer passed using", "local sources" if args.local else revision)


if __name__ == "__main__":
    main()
