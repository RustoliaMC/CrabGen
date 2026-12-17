# Preparing vanilla 26.4 generation data

The [preparation script](../../test/vanilla/prepare_data.py) builds a local
development cache from the pinned Minecraft Java Edition 26.4 server bundle.
It reads the nested server archive and preserves selected data files byte
for byte. It never starts a Minecraft server or downloads game content.

## Prepare a cache

Use Python 3.10 and place the [pilot JAR](testing.md#run-fresh-trials) at
`test/vanilla/vanilla26.4server.jar`, or supply its path with `--jar`.
Run the following from the repository root for embedded data only. This
path uses the Python standard library and works without Java.

```sh
python test/vanilla/prepare_data.py --out test/runs/data-dev/26.4-raw
python test/vanilla/prepare_data.py --verify --out test/runs/data-dev/26.4-raw
```

For block states, registry IDs and climate tables, run the commands below.
The first command also runs the bundled `net.minecraft.data.Main --reports`
with Java 25 in a disposable directory, allowing two processors and a 1 GiB
heap. It uses `JAVA_HOME` or the Java executable on PATH. Use `--java` with
an absolute path to select another Java 25 installation. Verification needs
neither the JAR nor Java.

```sh
python test/vanilla/prepare_data.py --reports
python test/vanilla/prepare_data.py --verify
```

The default output is `test/runs/data-dev/26.4`. Preparation refuses an
existing destination. Use a new name under `test/runs/data-dev/` for another
build. The tool prints a JSON summary on success and exits nonzero on errors.
Keep all extracted and generated content in this ignored directory. Exclude
it from source control, packages, test fixtures and release artifacts.

## What the pinned JAR provides

Paths below are relative to the cache. These counts describe the inspected
26.4 bundle, DataVersion 5136. Presence in the cache says nothing about which
features the Rust generator has implemented.

| Location | Files | Use |
|---|---:|---|
| `data/minecraft/worldgen/` | 1,195 | Generation registries, including the subsets described below |
| `data/minecraft/dimension_type/` | 4 | Dimension properties |
| `data/minecraft/structure/` | 1,511 | Binary NBT structure templates |
| `data/minecraft/tags/` | 508 | Block, fluid, entity type and worldgen tags |
| `data/minecraft/{context_int_provider,context_float_provider,block_transformer}/` | 34 | Additional providers and transformations |

Start at `worldgen/world_preset/normal.json` under `data/minecraft/`.
Resolve the dimension's generator settings in `worldgen/noise_settings/`.
The raw registry path for a named density such as `minecraft:overworld/depth`
is `data/minecraft/worldgen/density_function/overworld/depth.json`. Preserve
subdirectories when resolving IDs.

- The 65 `noise` entries have `base_octave` and `base_amplitude`. Only 34
  specify `octave_count`, 21 specify `amplitude_modifiers` and 20 specify
  both. Verify default behavior against the version before sampling.
- The 55 `density_function` entries supply named expressions. The seven
  `noise_settings` entries contain the routers, including inline expressions.
  Parse references and inline nodes separately. Validate all referenced IDs
  and reject cycles or unknown operators before scheduling.
- Other registries include 68 `biome` entries, seven `world_preset` entries,
  261 `feature` entries and 299 `placed_feature` entries. In this version the
  feature directory is named `feature`. Biome parameter lists in the archive
  identify presets. Their expanded tables come from the optional reports.

| Optional report | Observed contents |
|---|---|
| `reports/blocks.json` | 1,311 blocks and 37,840 states, with IDs and properties |
| `reports/registries.json` | 97 static registries. Dynamic biome entries are separate. |
| `reports/biome_parameters/minecraft/overworld.json` | 7,595 biome parameter entries |
| `reports/biome_parameters/minecraft/nether.json` | Five biome parameter entries |

## Verifying identity

The tool checks the outer and inner SHA-256 hashes before extraction.
`manifest.json` schema 1 records the version, DataVersion, both archive
hashes, whether reports were generated and each relative file path with its
SHA-256 hash. Schema 1 fixes the extractor's selection rules. The data
fingerprint covers every file except the manifest itself. Sort paths in
ascending order, use forward slashes, then concatenate the lowercase hex
digest, two ASCII spaces, relative path and LF for each file. Hash the
resulting UTF-8 bytes with SHA-256.

| Input | SHA-256 |
|---|---|
| Server bundle | `1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d` |
| `META-INF/versions/26.4/server-26.4.jar` | `1f599a361965ad5026d7398d4109713217d0507e1b7b13acb8192a0a860279c7` |
| Embedded data, 3,252 files | `f67eb09003086a3424afbd8d3b81ad59ee421ed75966bb5dc490f6eb9fb452d2` |
| Data with reports, 3,256 files | `a41299878a6af2d6d317f3e60d7745614c1e01392598f35b8310f079abdaaf9f` |

Verification recomputes the fingerprint against independent constants and
compares the manifest with the expected data. Investigate any disagreement
before using the cache. Reproduce a run with the tool's Git revision, cache
fingerprint and, for reports, Java runtime version.

## Production boundary

The [Rust reader](../../crates/crabgen-data/README.md) accepts both cache
profiles. It checks the exact bytes of the pinned manifest, the sorted
index fingerprint and each file digest before returning an immutable snapshot.
Share one verified snapshot between workers. Local tests read every JSON
file and checked the gzip signature of each template. These checks do not
validate the meaning of every registry entry.

The [version provider](version-support.md#game-implementation-contract)
should read validated local inputs offline and bind immutable data once per
profile. No JVM, Python process or network access belongs in a generation
job. The development cache demonstrates access to the inputs. A release still
needs a verified provisioning path for local assets including the report-only
tables, a clean offline installation test and an explicit distribution review.
Future versions need their own artifact pins, extraction rules and tests.
