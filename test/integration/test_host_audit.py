"""Synthetic C07 checks. Git writes are confined to temporary repositories."""

from contextlib import redirect_stdout
import io
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import host_audit

REV = "0123456789abcdef" * 2 + "01234567"
URL = "https://github.com/RustoliaMC/CrabGen.git"
SOURCE = f'git+{URL}?rev={REV}#{REV}'
MANIFEST = f"""[workspace]
[package]
name = "rustolia"
version = "0.1.0"
edition = "2021"

[dependencies.crabgen-engine]
git = "{URL}"
rev = "{REV}"
default-features = false
features = ["java-26-3"]
"""
LOCK = f"""version = 4

[[package]]
name = "rustolia"
version = "0.1.0"
dependencies = [
 "crabgen-engine",
]

[[package]]
name = "crabgen-engine"
version = "0.1.0"
source = "{SOURCE}"
dependencies = [
 "crabgen-java-26-3",
]

[[package]]
name = "crabgen-java-26-3"
version = "0.1.0"
source = "{SOURCE}"
"""


def git(root, *args):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
    return subprocess.check_output(
        ["git", "-c", "user.name=Fixture", "-c", "user.email=test@example.invalid",
         "-c", "core.hooksPath=disabled", *args], cwd=root, env=env, text=True).strip()


class HostAudit(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.host = self.root / "private host"
        self.source = self.root / "private source"
        for repo in (self.host, self.source):
            repo.mkdir()
            git(repo, "init", "-q", "-b", "topic/pin")
            (repo / ".gitignore").write_text("ignored/\n", encoding="utf-8")
            if repo == self.host:
                (repo / "src").mkdir()
                (repo / "src/lib.rs").touch()
                (repo / "Cargo.toml").write_text(MANIFEST, encoding="utf-8")
                (repo / "Cargo.lock").write_text(LOCK, encoding="utf-8")
            git(repo, "add", ".")
            git(repo, "commit", "-qm", "fixture")

    def audit(self, success):
        out = io.StringIO()
        with redirect_stdout(out):
            code = host_audit.main([str(self.host), "--crabgen", str(self.source)])
        text = out.getvalue()
        for sensitive in (self.root.name, "https:", "private host", "private source", "SECRET"):
            self.assertNotIn(sensitive, text)
        result = json.loads(text)
        self.assertEqual(code, int(not success), result)
        self.assertEqual(result["ok"], success, result)
        return result

    def test_clean_sources_may_differ(self):
        result = self.audit(True)
        self.assertEqual(result["engine"]["locked_rev"], REV)
        self.assertFalse(result["engine"]["matches_source_head"])
        for name, repo in (("rustolia", self.host), ("crabgen", self.source)):
            self.assertEqual(result[name], {"branch": "topic/pin", "dirty": False,
                                             "head": git(repo, "rev-parse", "HEAD"), "paths": []})

    def test_staged_renames_edits_and_untracked_files(self):
        git(self.host, "mv", "src/lib.rs", "src/old.rs")
        (self.host / "src/lib.rs").write_text("// SECRET", encoding="utf-8")
        git(self.source, "checkout", "--detach", "-q")
        (self.source / "ignored").mkdir()
        (self.source / "ignored/SECRET").touch()
        (self.source / "new dir").mkdir()
        (self.source / "new dir/untracked").touch()
        (self.source / ".gitignore").write_text("ignored/\n# SECRET\n", encoding="utf-8")
        result = self.audit(True)
        self.assertEqual(result["rustolia"]["paths"], ["src/lib.rs", "src/old.rs"])
        self.assertTrue(result["crabgen"]["dirty"])
        self.assertIsNone(result["crabgen"]["branch"])
        self.assertEqual(result["crabgen"]["paths"], [".gitignore", "new dir/untracked"])

    def test_reject_unpinned_features_aliases_and_credentials(self):
        for manifest in (MANIFEST.replace(REV, REV[:8]),
                         MANIFEST.replace("rev =", "branch ="),
                         MANIFEST.replace("false", "true"),
                         MANIFEST.replace("26-3", "26-4"),
                         MANIFEST.replace(URL, URL.replace("github", "SECRET@github")),
                         MANIFEST + '\n[dependencies.crabgen-data]\nversion = "1"\n',
                         MANIFEST.replace("crabgen-engine]", 'alias]\npackage = "crabgen-engine"')):
            with self.subTest():
                (self.host / "Cargo.toml").write_text(manifest, encoding="utf-8")
                self.audit(False)

    def test_reject_mismatched_or_duplicate_locked_packages(self):
        for lock in (LOCK.replace(f"#{REV}", "#" + "a" * 40, 1),
                     LOCK.replace("?rev=", "?branch="),
                     LOCK.replace("26-3", "26-4"),
                     LOCK.replace(URL, "https://SECRET@example.invalid"),
                     LOCK + LOCK, ""):
            with self.subTest():
                (self.host / "Cargo.lock").write_text(lock, encoding="utf-8")
                self.audit(False)

    def test_invalid_checkout_never_prints_argument(self):
        self.host = self.root / "SECRET"
        self.audit(False)


if __name__ == "__main__":
    unittest.main()
