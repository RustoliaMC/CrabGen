"""Independent consumer checks use a closed dependency set and a full Git revision."""

import unittest

from check_consumer import BASE, ROOT, URL, manifest, pin, verify


class ConsumerTests(unittest.TestCase):
    def test_documented_revision_round_trips_into_external_manifest(self):
        revision = pin((ROOT / "docs/project/integration-contract.md").read_text(encoding="utf-8"))
        external = manifest(revision, False)
        self.assertIn(f'git = "{URL}"', external)
        self.assertIn(f'rev = "{revision}"', external)
        self.assertIn('unsafe_code = "forbid"', external)
        self.assertIn("[workspace]", external)
        self.assertNotIn("path =", external)
        local = manifest(revision, True)
        self.assertIn('path = "', local)
        self.assertNotIn("git =", local)

    def test_ambiguous_or_changed_snippets_fail_closed(self):
        document = (ROOT / "docs/project/integration-contract.md").read_text(encoding="utf-8")
        revision = pin(document)
        for changed in [document + document, document.replace(revision, revision[:7]),
                        document.replace(URL, "https://example.org/example"),
                        document.replace("default-features = false", "default-features = true"),
                        document.replace('["java-26-3"]', '["java-26-3", "java-26-4"]')]:
            with self.assertRaises(ValueError):
                pin(changed)

    def test_only_one_provider_and_no_application_or_gui(self):
        tree = "".join(f"{name} v0.1.0\n" for name in sorted(BASE | {"crabgen-java-26-3"}))
        verify(tree)
        for extra in ("crabgen-java-26-4", "crabgen-app", "crabgen", "crabgen-anvil", "egui"):
            with self.assertRaises(ValueError):
                verify(tree + extra)


if __name__ == "__main__":
    unittest.main()
