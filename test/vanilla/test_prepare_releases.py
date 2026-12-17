"""Synthetic dual-release cache and CLI checks. No Minecraft or Java needed."""
from contextlib import redirect_stdout
from dataclasses import replace
import io
import json
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
import zipfile

import prepare_data as prep


def archive(entries):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as jar:
        for name, body in entries.items():
            jar.writestr(name, body)
    return data.getvalue()


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.output = self.root / "cache"
        self.jar = self.root / "vanilla26.3server.jar"
        self.name = "data/minecraft/worldgen/noise_settings/overworld.json"
        self.inner = archive({
            "version.json": b'{"id":"26.3","world_version":5023}',
            self.name: b"{}",
        })
        outer = archive({prep.JAVA_26_3.inner_path: self.inner})
        self.jar.write_bytes(outer)
        fingerprint = prep.digest(f"{prep.digest(b'{}')}  {self.name}\n".encode())
        self.pin = replace(prep.JAVA_26_3, server=prep.digest(outer),
                           inner=prep.digest(self.inner), fingerprints={False: fingerprint})

    def test_selected_release_sets_archive_manifest_and_default_directory(self):
        with patch.multiple(prep, JAVA_26_3=self.pin, ROOT=self.root, CACHE_ROOT=self.output):
            for flags in ([], ["--verify"]):
                args = ["prepare_data.py", "--version", "26.3", *flags]
                output = io.StringIO()
                with patch.object(sys, "argv", args), redirect_stdout(output):
                    prep.main()
                result = json.loads(output.getvalue())
                self.assertEqual((result["version"], result["data_version"]), ("26.3", 5023))
                self.assertEqual(result["fingerprint"], self.pin.fingerprints[False])
            path = self.output / "26.3"
            self.assertEqual((path / self.name).read_bytes(), b"{}")
            with self.assertRaisesRegex(ValueError, "26.4"):
                prep.verify(path)

    def test_release_mismatch_rejected_before_reports_or_publication(self):
        with patch.object(prep, "generate_reports") as generator:
            with self.assertRaisesRegex(ValueError, "26.4"):
                prep.prepare(self.jar, self.output, reports=True)
            with self.assertRaisesRegex(ValueError, "Unsupported"):
                prep.prepare(self.jar, self.output, reports=True, release="26.5")
            for pin, message in (
                (replace(self.pin, inner="modified"), "inner server"),
                (replace(self.pin, data_version=5136), "data version"),
            ):
                with patch.object(prep, "JAVA_26_3", pin):
                    with self.assertRaisesRegex(ValueError, message):
                        prep.prepare(self.jar, self.output, reports=True, release="26.3")
            generator.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_noncanonical_manifest_or_extra_directory_is_rejected(self):
        with patch.object(prep, "JAVA_26_3", self.pin):
            prep.prepare(self.jar, self.output, release="26.3")
            path = self.output / "manifest.json"
            original = path.read_bytes()
            path.write_bytes(original + b" ")
            with self.assertRaisesRegex(ValueError, "manifest"):
                prep.verify(self.output, "26.3")
            path.write_bytes(original)
            (self.output / "unknown").mkdir()
            with self.assertRaisesRegex(ValueError, "empty directory"):
                prep.verify(self.output, "26.3")

    def test_release_pins_are_independent(self):
        newer = prep.profile("26.4")
        older = prep.profile("26.3")
        self.assertEqual((older.data_version, newer.data_version), (5023, 5136))
        self.assertNotEqual(older.server, newer.server)
        self.assertNotEqual(older.inner, newer.inner)
        self.assertEqual(len(set(older.fingerprints.values()) | set(newer.fingerprints.values())), 4)


if __name__ == "__main__":
    unittest.main()
