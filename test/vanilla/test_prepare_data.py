"""Exercise cache preparation with synthetic archives and no Minecraft or Java."""
import hashlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import prepare_data as prep


def archive(entries):
    raw = io.BytesIO()
    with zipfile.ZipFile(raw, "w") as output:
        for name, data in entries.items():
            output.writestr(name, data)
    return raw.getvalue()


class PreparationTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        base = Path(temp.name)
        self.output = base / "cache"
        self.jar = base / "server.jar"
        self.name = "data/minecraft/worldgen/noise/test/example.json"
        inner = archive({
            "version.json": b'{"id":"26.4","world_version":5136}',
            self.name: b"{}",
            "data/minecraft/worldgen/../escape.json": b"invalid",
            "data/minecraft/worldgen/a.class": b"invalid",
            "data/minecraft/datapacks/optional.json": b"invalid",
        })
        outer = archive({prep.INNER: inner})
        self.jar.write_bytes(outer)
        entry_hash = hashlib.sha256(b"{}").hexdigest()
        self.fingerprint = hashlib.sha256(f"{entry_hash}  {self.name}\n".encode()).hexdigest()
        fixture = patch.multiple(prep, SHA256=prep.digest(outer), INNER_SHA256=prep.digest(inner),
                                 FINGERPRINTS={False: self.fingerprint})
        fixture.start()
        self.addCleanup(fixture.stop)

    def test_filtered_reproducible_cache(self):
        with patch.object(prep, "generate_reports") as generator:
            result = prep.prepare(self.jar, self.output)
            generator.assert_not_called()
        self.assertEqual(result["fingerprint"], self.fingerprint)
        self.assertEqual(list(result["files"]), [self.name])
        self.assertEqual((self.output / self.name).read_bytes(), b"{}")
        self.assertEqual(prep.verify(self.output), result)
        with self.assertRaises(FileExistsError):
            prep.prepare(self.jar, self.output)

    def test_wrong_jar_cannot_run_generator(self):
        self.jar.write_bytes(b"unexpected")
        with patch.object(prep, "generate_reports") as generator:
            with self.assertRaisesRegex(ValueError, "pinned vanilla"):
                prep.prepare(self.jar, self.output, reports=True)
            generator.assert_not_called()
        self.assertFalse(self.output.exists())

    def test_failed_reports_leave_no_partial_cache(self):
        with patch.object(prep, "generate_reports", side_effect=ValueError("failed")):
            with self.assertRaisesRegex(ValueError, "failed"):
                prep.prepare(self.jar, self.output, reports=True)
        self.assertFalse(self.output.exists())

    def test_changed_manifest_or_files_fail_verification(self):
        result = prep.prepare(self.jar, self.output)
        info = self.output / "manifest.json"
        info.write_text(json.dumps({**result, "data_version": 0}))
        with self.assertRaisesRegex(ValueError, "manifest"):
            prep.verify(self.output)
        info.write_text(json.dumps(result))
        member = self.output / self.name
        member.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "fingerprint"):
            prep.verify(self.output)
        member.unlink()
        with self.assertRaisesRegex(ValueError, "fingerprint"):
            prep.verify(self.output)


if __name__ == "__main__":
    unittest.main()
