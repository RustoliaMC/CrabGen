# Preparing vanilla 26.3 and 26.4 generation data

Use [prepare_data.py](../../test/vanilla/prepare_data.py) to build a local
cache from the stock server bundle for the exact Java Edition release
you need. The script preserves the selected embedded files byte for byte.
It never downloads assets or starts a server. Each release has independent
JAR and cache pins. An existing 26.4 cache cannot supply a 26.3 provider.

## Prepare a cache

Use Python 3.10 or newer. Put your own stock bundles in
`test/vanilla/vanilla26.3server.jar` and `test/vanilla/vanilla26.4server.jar`,
or specify a bundle with `--jar PATH`. Run from the repository root.

For a 26.3 terrain comparison, include the block, registry and climate
reports. The bundled `net.minecraft.data.Main --reports` tool runs once in
a disposable directory with Java 25, two processors and a 1 GiB heap. Set
`JAVA_HOME`, put Java 25 on PATH or specify `--java PATH` with `--reports`.
Verification needs only Python and the prepared cache.

```sh
python test/vanilla/prepare_data.py --version 26.3 --reports
python test/vanilla/prepare_data.py --version 26.3 --verify
```

For the existing 26.4 workflow, `--version 26.4` remains the default.
The standalone CLI and egui application continue to use 26.4. Selecting
a release here changes only the development cache. Use these commands for
the 26.4 reports and the two embedded-only profiles. Those embedded profiles
require no Java runtime to prepare.

```sh
python test/vanilla/prepare_data.py --reports
python test/vanilla/prepare_data.py --verify
python test/vanilla/prepare_data.py --version 26.3 --out test/runs/data-dev/26.3-raw
python test/vanilla/prepare_data.py --version 26.3 --verify --out test/runs/data-dev/26.3-raw
python test/vanilla/prepare_data.py --out test/runs/data-dev/26.4-raw
python test/vanilla/prepare_data.py --verify --out test/runs/data-dev/26.4-raw
```

The default output is `test/runs/data-dev/<version>`. Preparation refuses an
existing destination. Use a fresh `--out PATH` under `test/runs/data-dev/` for
another build. A successful run prints a JSON summary. Unsupported releases,
a mismatched archive, modified files or noncanonical manifest bytes produce a
nonzero exit status. Keep all extracted and generated content in the ignored
directory. Exclude it from source control, packages and release artifacts.

## What the pinned JAR provides

These counts describe the local, verified stock inputs. Generation parity,
integration with Rustolia and live persistence each require separate tests.

| Data under `data/minecraft/` | Java 26.3 | Java 26.4 |
|---|---:|---:|
| `worldgen/` files | 1,144 | 1,195 |
| `dimension_type/` files | 4 | 4 |
| `structure/` binary templates | 1,511 | 1,511 |
| Selected block, fluid, entity type and worldgen tags | 482 | 508 |
| Context integer and float providers and block transformers | 33 | 34 |
| Named noise entries | 64 | 65 |
| Named density functions | 55 | 55 |
| Noise settings | 7 | 7 |
| Biomes | 67 | 68 |
| World presets | 7 | 7 |
| Features | 240 | 261 |
| Placed features | 273 | 299 |

Start at `worldgen/world_preset/normal.json` under `data/minecraft/`.
Resolve the dimension's settings in `worldgen/noise_settings/`. Preserve
nested resource IDs such as `minecraft:overworld/depth` in the
`worldgen/density_function/` directory. Both releases supply inline and
named density expressions. Validate all references and reject cycles or
unknown operators before running generation.

The 64 shared noise files match byte for byte. Java 26.4 adds
`ice_cave_gradient`. In 26.3, 33 entries specify `octave_count`, 20 specify
`amplitude_modifiers` and 19 specify both. In 26.4 the counts are 34, 21 and
20. Every noise entry includes `base_amplitude` and `base_octave`.
Nine named density files differ, including `overworld/final_density`,
`overworld/caves/noodle` and `overworld/chunk_surface_level`. All seven
noise settings files differ. Byte differences alone do not establish a
difference in the sampled output.

| Report | Java 26.3 | Java 26.4 |
|---|---:|---:|
| Blocks in `reports/blocks.json` | 1,286 | 1,311 |
| States in `reports/blocks.json` | 35,723 | 37,840 |
| Static registries in `reports/registries.json` | 95 | 97 |
| `reports/biome_parameters/minecraft/overworld.json` entries | 7,594 | 7,595 |
| `reports/biome_parameters/minecraft/nether.json` entries | 5 | 5 |

For example, the default `minecraft:deepslate` state ID is 33,774 in 26.3
and 35,891 in 26.4. Bind each registry to its matching release before
exchanging state IDs with a live host.

## Verifying identity

The 26.3 bundle matched the launcher SHA-1
`33680f5f2ac32864d6d7cf5e56a705fdb3e05f4c`. Its embedded `version.json`
reports DataVersion 5023 and protocol 777. The 26.4 DataVersion is 5136.
The extractor pins SHA-256 for both the outer bundle and
`META-INF/versions/<release>/server-<release>.jar` before extracting data
or invoking any Java code. It verifies both release and DataVersion.

| Java release | Input | SHA-256 |
|---|---|---|
| 26.3 | Server bundle | `d052f14d7a173734fba553711e5b570162e2f2a313267ee31a21b975a679be64` |
| 26.3 | Inner JAR | `a362163eec5d1612d520772bc16e5b39c09e3b234fdc045f56bf544284ee8ae6` |
| 26.3 | Embedded data, 3,174 files | `3f88efe775328609e86d50c5cd2c840653e7293434dfa394dc963a6ae0eb345f` |
| 26.3 | With reports, 3,178 files | `22e75a6a22bf1361e3cc95e813f28e01bdf563c9f36aacd90eabc5899f42ef8b` |
| 26.4 | Server bundle | `1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d` |
| 26.4 | Inner JAR | `1f599a361965ad5026d7398d4109713217d0507e1b7b13acb8192a0a860279c7` |
| 26.4 | Embedded data, 3,252 files | `f67eb09003086a3424afbd8d3b81ad59ee421ed75966bb5dc490f6eb9fb452d2` |
| 26.4 | With reports, 3,256 files | `a41299878a6af2d6d317f3e60d7745614c1e01392598f35b8310f079abdaaf9f` |

`manifest.json` schema 1 records the release, DataVersion, archive hashes,
report mode and SHA-256 of every cache member. The fingerprint covers every
member except the manifest. Sort the relative paths in ascending order using
forward slashes. Each line consists of the file's lowercase hexadecimal
digest, two ASCII spaces, relative path and LF. Hash the concatenated UTF-8
bytes with SHA-256. Record the extractor revision, fingerprint and Java
runtime version for reproducibility. Two local Java 25 report runs produced
identical report digests for 26.3.

## Production boundary

Use [crabgen-data](../../crates/crabgen-data/README.md) to open a complete
cache once and share the immutable snapshot. `DataPack::open_for(path, "26.3")`
selects only 26.3. `DataPack::open(path)` selects only 26.4. The reader checks
the canonical manifest bytes against pinned digests before it trusts the file
index. It verifies every member and rejects mismatched releases. Use
`version()`, `data_version()`, `fingerprint()` and `BlockRegistry::is_for`
when binding a provider to a host. Also check host-side registry identity
and layout before changing any chunk.

After preparing the four caches, run the opt-in stock tests.

```sh
cargo test --locked --release -p crabgen-data -- --include-ignored
```

The tests parse all JSON documents, check template gzip signatures, compare
every numeric block state ID with its named properties and reject mixed
releases. The [version provider](version-support.md#game-implementation-contract)
still owns semantic validation of the worldgen inputs. A release needs an
offline provisioning and distribution review. No JVM, Python process or
network access belongs in a generation job.
