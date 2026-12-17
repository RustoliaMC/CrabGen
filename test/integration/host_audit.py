"""Read-only C07 source audit for Rustolia. Requires Git and Cargo, with no fetches.

Run host_audit.py RUSTOLIA [--crabgen CRABGEN]. This checks declared host
features and the provider recorded in Cargo.lock, not a particular executable.
The local CrabGen HEAD may differ from Rustolia's dependency revision.
"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess

ENGINE = "crabgen-engine"
FEATURE = "java-26-3"
PROVIDER = f"crabgen-{FEATURE}"
PIN = re.compile(r"git\+https://github\.com/RustoliaMC/CrabGen(?:\.git)?\?rev=([0-9a-f]{40})")


class AuditError(Exception):
    """Only fixed, publishable diagnostics may leave the process."""


def run(root, *args):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_ALLOW_PROTOCOL="", GIT_NO_LAZY_FETCH="1", CARGO_NET_OFFLINE="true",
               RUSTUP_AUTO_INSTALL="0")
    try:
        return subprocess.check_output(args, cwd=root, env=env, stderr=subprocess.DEVNULL)
    except (OSError, subprocess.CalledProcessError):
        raise AuditError(f"cannot read {args[0]} metadata offline") from None


def checkout(root):
    if not (root / ".git").exists():
        raise AuditError("expected a Git checkout root")
    raw = run(root, "git", "--no-optional-locks", "-c", "core.fsmonitor=false",
              "status", "--porcelain=v2", "--branch", "--no-ahead-behind", "-z",
              "--no-renames", "--untracked-files=all", "--ignore-submodules=none")
    records = raw.decode().rstrip("\0").split("\0")
    head = records[0].removeprefix("# branch.oid ")
    branch = records[1].removeprefix("# branch.head ")
    if not re.fullmatch("[0-9a-f]{40}", head):
        raise AuditError("checkout needs a committed HEAD")
    paths = set()
    for record in records[2:]:
        if record.startswith("# "):
            continue
        # Rename detection is off. NUL framing preserves whitespace in names.
        spaces = {"1": 8, "u": 10, "?": 1}[record[0]]
        paths.add(record.split(" ", spaces)[spaces])
    for label in [branch, *paths]:
        if ":" in label or "\\" in label or label.startswith("/") or ".." in label.split("/"):
            raise AuditError("cannot report a non-relative path")
    return {"head": head, "branch": None if branch == "(detached)" else branch,
            "dirty": bool(paths), "paths": sorted(paths)}


def host_dependency(root):
    metadata = json.loads(run(root, "cargo", "metadata", "--format-version", "1",
                              "--locked", "--offline", "--no-deps"))
    direct = [(package["name"], dep) for package in metadata["packages"]
              for dep in package["dependencies"]
              if dep["name"] == "crabgen" or dep["name"].startswith("crabgen-")]
    if len(direct) != 1 or direct[0][0] != "rustolia":
        raise AuditError("expected a single Rustolia dependency on CrabGen")
    dep = direct[0][1]
    pin = PIN.fullmatch(dep["source"] or "")
    if (dep["name"] != ENGINE or not pin or dep["rename"] or dep["kind"]
            or dep["optional"] or dep["target"]):
        raise AuditError("expected a direct crabgen-engine dependency pinned by full Git revision")
    if dep["uses_default_features"] or dep["features"] != [FEATURE]:
        raise AuditError("expected only java-26-3 with defaults disabled")
    return dep["source"], pin[1]


def locked(root, source, revision, *, consumer="rustolia"):
    # Cargo-generated lockfile format, including trailing commas in arrays.
    text = (root / "Cargo.lock").read_text(encoding="utf-8")
    packages = {}
    for entry in re.split(r"(?m)^\[\[\s*package\s*\]\]\s*$", text)[1:]:
        name, = re.findall(r'(?m)^name = "([^"]+)"$', entry)
        if name == "crabgen":
            raise AuditError("unexpected application dependency in Cargo.lock")
        if name != consumer and not name.startswith("crabgen-"):
            continue
        if name in packages:
            raise AuditError("duplicate consumer or CrabGen package in Cargo.lock")
        if name != consumer:
            sources = re.findall(r'(?m)^source = "([^"]+)"$', entry)
            if sources != [f"{source}#{revision}"]:
                raise AuditError("Cargo.lock source or revision differs from the manifest")
        arrays = re.findall(r"(?ms)^dependencies = \[(.*?)\]", entry)
        if len(arrays) > 1:
            raise AuditError("duplicate dependency list in Cargo.lock")
        values = json.loads("[" + arrays[0].rstrip().removesuffix(",") + "]") if arrays else []
        packages[name] = [v.split()[0] for v in values if v.startswith("crabgen-")]
    if packages.get(consumer) != [ENGINE] or ENGINE not in packages:
        raise AuditError("expected a single locked direct engine dependency")
    providers = [p for p in packages if p.startswith("crabgen-java-")]
    if providers != [PROVIDER] or PROVIDER not in packages[ENGINE]:
        raise AuditError("locked provider differs from declared Java feature")


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise AuditError("expected RUSTOLIA [--crabgen CRABGEN]")


def main(argv=None):
    parser = Parser(description=__doc__)
    parser.add_argument("rustolia", type=Path)
    parser.add_argument("--crabgen", type=Path, default=Path(__file__).resolve().parents[2])
    report = {"ok": False}
    try:
        args = parser.parse_args(argv)
        report["rustolia"] = checkout(args.rustolia)
        report["crabgen"] = checkout(args.crabgen)
        source, revision = host_dependency(args.rustolia)
        locked(args.rustolia, source, revision)
        report["engine"] = {"manifest_rev": revision, "locked_rev": revision,
                            "features": [FEATURE], "default_features": False,
                            "locked_provider": PROVIDER,
                            "matches_source_head": report["crabgen"]["head"] == revision}
        report["ok"] = True
    except AuditError as exc:
        report["error"] = str(exc)
    except (OSError, ValueError, KeyError, IndexError, TypeError, AttributeError):
        report["error"] = "incomplete or malformed local provenance data"
    print(json.dumps(report, sort_keys=True))
    return int(not report["ok"])


if __name__ == "__main__":
    raise SystemExit(main())
