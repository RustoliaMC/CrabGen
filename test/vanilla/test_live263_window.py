"""Small 26.3 window comparisons without a world, game data or Java."""

import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import nbtlib as nbt
import numpy as np

import live263_window as window
from test_roundtrip import terrain


def sample():
    root = terrain()
    root["Status"] = root.pop("status")
    root["DataVersion"] = nbt.Int(5023)
    root["yPos"] = nbt.Int(-4)
    root["LastUpdate"] = nbt.Long(0)
    root["block_ticks"] = nbt.List[nbt.Compound]()
    root["fluid_ticks"] = nbt.List[nbt.Compound]()
    rows = [nbt.List[nbt.Short]() for _ in range(24)]
    rows[0].extend([nbt.Short(4095), nbt.Short(4095)])
    root["PostProcessing"] = nbt.List[nbt.List](rows)
    return root


class WindowTests(unittest.TestCase):
    def test_coordinates_and_quart_origins(self):
        self.assertEqual(window.positions((0, 0))[0], (-1, -1))
        self.assertEqual(window.positions((0, 0))[-1], (1, 1))
        self.assertEqual(window.block_position((-1, -2), 98303, 16), (-1, 319, -17))
        self.assertEqual(window.block_position((-1, -2), 1535, 4), (-4, 316, -20))

    def test_owner_name_position_and_shape(self):
        tables = ({"minecraft:air": 0}, {"minecraft:plains": 2}, {})
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "-1.-1.nbt"
            nbt.File(sample()).save(path, gzipped=False)
            root = window.owner_file(path.parent, (-1, -1))
            decoded = window.decode(root, (-1, -1), tables)
            self.assertEqual(decoded["blocks"].shape, (98304,))
            self.assertEqual(decoded["biomes"].shape, (1536,))
            self.assertEqual(decoded["posts"], [(-4, 4095, -1, -49, -1)] * 2)
            with self.assertRaisesRegex(ValueError, "coordinates"):
                window.decode(root, (0, 0), tables)
            with path.open("ab") as stream:
                stream.write(b"extra")
            with self.assertRaisesRegex(ValueError, "Trailing"):
                window.owner_file(path.parent, (-1, -1))

    def test_incompatible_records_rejected(self):
        tables = ({"minecraft:air": 0}, {"minecraft:plains": 2}, {})
        for key, value in (("DataVersion", 5136), ("Status", "minecraft:terrain"), ("yPos", 0)):
            root = sample()
            root[key] = value
            with self.assertRaisesRegex(ValueError, "version"):
                window.decode(root, (-1, -1), tables)
        root = sample()
        root["sections"].pop()
        with self.assertRaisesRegex(ValueError, "section"):
            window.decode(root, (-1, -1), tables)
        root = sample()
        root["block_ticks"] = [dict(i="minecraft:gravel", x=0, y=50, z=-1, t=2, p=0)]
        with self.assertRaisesRegex(ValueError, "tick"):
            window.decode(root, (-1, -1), tables)

    def test_four_cell_classes_and_exact_details(self):
        owner = np.array([1, 0, 2, 0])
        stock = [np.array([1, 1, 1, 1]), np.array([1, 1, 2, 2]), np.array([1, 1, 2, 1])]
        out = io.StringIO()
        result = window.compare_cells((-1, -1), "blocks", owner, stock, ["air", "a", "b"], out)
        self.assertEqual(result["counts"], {key: 1 for key in window.CLASSES})
        self.assertEqual(result["per_trial_differences"], [3, 2, 2])
        self.assertEqual(result["stock_pairwise_differences"], [2, 1, 1])
        rows = [json.loads(line) for line in out.getvalue().splitlines()]
        self.assertEqual(len(rows), 3)
        self.assertEqual(rows[0]["position"], [-15, -64, -16])
        self.assertEqual(rows[1]["category"], "observed_variant")
        self.assertEqual(rows[2]["stock"], ["a", "b", "a"])

    def test_queue_order_and_multiplicity(self):
        a = ("minecraft:water", 1, 0, 1, 5, 0)
        b = (*a[:-1], 1)
        out = io.StringIO()
        record = window.compare_events((0, 0), "fluid_ticks", [b, a], [[a, b], [b, a], [a, b]], out)
        self.assertEqual(record["category"], "observed_variant")
        mismatch = record["comparisons"][0]
        self.assertEqual(mismatch["trials"], [0, 2])
        self.assertEqual((mismatch["missing"], mismatch["extra"]), (0, 0))
        self.assertEqual(mismatch["first_difference"]["index"], 0)
        self.assertEqual(json.loads(out.getvalue())["stock"][0], list(a))

        mark = (-1, 0, 0, -16, 0)
        record = window.compare_events((0, 0), "posts", [mark, mark], [[mark], []])
        self.assertEqual(record["category"], "unseen_variant")
        self.assertEqual([v["extra"] for v in record["comparisons"]], [1, 2])

    def test_totals_keep_equal_groups_and_per_reference_counts(self):
        row = {field: window.compare_cells((0, 0), field, np.array([1]), [np.array([0])] * 2, ["a", "b"])
               for field in window.ARRAYS}
        row.update({key: window.compare_events((0, 0), key, [], [[(1,)], [(1,)]]) for key in window.LISTS})
        totals = window.summarize([row, row], 2)
        self.assertEqual(totals["blocks"]["counts"]["stable_difference"], 2)
        self.assertEqual(totals["biomes"]["per_trial_differences"], [2, 2])
        self.assertEqual(totals["posts"]["chunks"], {"stable_difference": 2})
        self.assertEqual(totals["block_ticks"]["per_trial"][1]["missing"], 2)

    def test_duplicate_trial_cannot_stand_in_for_independent_reference(self):
        with self.assertRaisesRegex(ValueError, "distinct"):
            window.audit(None, None, (0, 0), [Path("."), Path(".")])


class StructureWindowTests(unittest.TestCase):
    def test_structure_mode_requires_explicit_trials_and_matching_owner(self):
        with patch("sys.argv", ["check", "--window", ".", "--structures"]), \
                patch("sys.stderr", new_callable=io.StringIO) as errors:
            with self.assertRaises(SystemExit):
                window.main()
            self.assertIn("explicit --square", errors.getvalue())
        with patch.object(window, "registry", return_value=({}, {}, {})):
            for enabled, wrong in ((True, "biome_features"), (False, "trial_chambers"), (True, "")):
                with patch.object(window, "owner_file", return_value={"rustolia:terrain": wrong}):
                    with self.assertRaisesRegex(ValueError, "stage"):
                        window.audit(None, None, (0, 0), [Path("a"), Path("b")], structures=enabled)

    def test_square_strict_boolean_and_settings_check(self):
        release = window.JAVA_26_3
        plan = dict(version=release.version, sha256=release.server, data_version=release.data_version,
                    preset="normal", dimension="overworld", side=512, trials=["01-frozen"],
                    seed=12345, center=[0, 0], area=[[-16, 15], [-16, 15]], difficulty="easy")
        run = dict(frozen=True, before=1, after=1, elapsed_ticks=0, batches=[{"chunks": [0, 0, 0, 0]}])
        with tempfile.TemporaryDirectory() as tmp, patch.object(window.compare, "check_settings") as check:
            trial = Path(tmp) / "01-frozen"
            trial.mkdir()
            (trial / "run.json").write_text(json.dumps(run), encoding="utf-8")
            for flag in (True, False, 1, 0, None):
                (trial.parent / "plan.json").write_text(json.dumps(dict(plan, structures=flag)), encoding="utf-8")
                for enabled in (False, True):
                    options = {"structures": True} if enabled else {}
                    if flag is enabled:
                        self.assertEqual(window.square(trial, (0, 0), **options).seed, 12345)
                        check.assert_called_once_with(trial / "world", dict(plan, structures=flag), release)
                        check.reset_mock()
                        with self.assertRaisesRegex(ValueError, "not requested"):
                            window.square(trial, (1, 0), **options)
                    else:
                        with self.assertRaisesRegex(ValueError, "structures"):
                            window.square(trial, (0, 0), **options)
                    check.assert_not_called()

    def test_complete_typed_compounds_and_ordered_references(self):
        def data(refs=(5, 5, 7), children=(2, 3), order=False, width=nbt.Int, element=nbt.Byte):
            start = nbt.Compound({"Children": nbt.List[width](children), "unknown": nbt.List[element]()})
            starts = nbt.Compound({"minecraft:trial_chambers": start})
            references = nbt.Compound({"minecraft:trial_chambers": nbt.LongArray(refs)})
            tags = [("starts", starts), ("References", references)]
            return nbt.Compound(dict(reversed(tags) if order else tags))

        owner = data()
        details = io.StringIO()
        key_order = window.compare_payload((0, 0), "structures", owner, [data(order=True)] * 2, details)
        self.assertEqual(key_order["category"], "stable_equal")
        self.assertEqual(key_order["ordered_category"], "stable_difference")
        self.assertIn("References", json.loads(details.getvalue().splitlines()[0])["owner"])
        for changed in (data(refs=(5, 7, 5)), data(refs=(5, 7)), data(children=(3, 2)),
                        data(width=nbt.Short), data(element=nbt.Long)):
            result = window.compare_payload((0, 0), "structures", owner, [changed, changed])
            self.assertEqual(result["category"], "stable_difference")
            mixed = window.compare_payload((0, 0), "structures", owner, [changed, owner])
            self.assertEqual(mixed["category"], "observed_variant")
            self.assertEqual([r["ordered_equal"] for r in mixed["per_trial"]], [False, True])

    def test_vault_config_is_independent_of_full_entity(self):
        pos = window.VAULT
        chunk = (pos[0] // 16, pos[2] // 16)
        config = nbt.Compound({"loot_table": nbt.String("example:loot")})
        vault = nbt.Compound({k: nbt.Int(v) for k, v in zip("xyz", pos)})
        vault.update(id=nbt.String("minecraft:vault"), config=config)
        packed = nbt.Compound({**vault, "keepPacked": nbt.Byte(0)})
        root = {"structures": nbt.Compound({"References": nbt.Compound(), "starts": nbt.Compound()})}

        def extract(*entities):
            return window.structure_diagnostics(dict(root, block_entities=entities), chunk)

        owner, saved = extract(vault), extract(packed)
        self.assertEqual(window.payload(owner["vault_config"]), window.payload(saved["vault_config"]))
        self.assertNotEqual(window.payload(owner["vault"]), window.payload(saved["vault"]))
        self.assertIsNone(extract()["vault_config"])
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            extract(vault, packed)
        del root["structures"]["References"]
        with self.assertRaisesRegex(ValueError, "compound"):
            extract(vault)


if __name__ == "__main__":
    unittest.main()
