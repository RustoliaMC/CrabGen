# Java Edition 26.3 terrain reference

The [probe](../../test/vanilla/LiveTerrain.java) measures fresh normal Overworld
terrain with structures disabled. The reference is the local stock 26.3 JVM
implementation, DataVersion 5023. This is an isolated stage test. It never
starts a multiplayer server, ticks a world or loads a save.

## Reproduce a capture

Use a JDK compatible with the supplied 26.3 server and the Python test
environment. Place the server bundle in `test/vanilla/vanilla26.3server.jar`.
Run from the checkout root with an unused output directory.

```powershell
.venv/Scripts/python.exe test/vanilla/prepare_data.py --version 26.3 --reports
.venv/Scripts/python.exe test/vanilla/live263.py --out test/runs/live263/terrain --cases pilot negative square zero --data test/runs/data-dev/26.3
.venv/Scripts/python.exe test/vanilla/live263.py --out test/runs/live263/terrain --verify --data test/runs/data-dev/26.3
```

Omit `--cases` for just the two single chunks. Use `--cases trial` to
capture the two [trial chamber controls](structures-26.3.md) with structures
disabled. Use the separate structure probe for the enabled comparison. Allow about 1 GiB for the
four outputs together. Generation refuses existing output directories and
verifies the outer and inner JAR SHA-256 digests. Temporary compiled probes
use only this bundle's server classes and libraries. The launcher sets
three active Java processors and a 3500 MiB heap limit. Keep all local
game files, dictionaries and fixtures out of version control.

Verification reads every fixture, validates framing, coordinate order, ID
bounds, mark projection, heights, counts and hashes without Java. Supplying
`--data` additionally checks the dictionary against all 35,723 state IDs,
block names, sorted properties and 67 biome identifiers from the verified
26.3 cache. The generated `summary.json` records release and fixture hashes.
For individual differences use `live263_check.files(directory, case)`, which
streams one chunk at a time with the request coordinates, arrays and raw
ordered mark bytes per section.

## Stock inputs and boundaries

The probe loads the built-in registries, server tags and normal preset.
It creates nine fresh protochunks, calls `createBiomes` on each, and supplies
their palettes and a seeded `BiomeManager` to the center's `buildTerrain`.
The structure manager supplies no starts, blending is empty, and the absent
world region selects the generator's uncached carver biome lookup. The
result includes noise, fluids, surface materials and carving. The probe
primes the post-terrain heightmaps, sets the terrain status, and rejects
unexpected ticks, entities, block entities, starts or references.

In 26.3, `biomes` stores 64 samples per section at quart resolution.
`BiomeManager` zooms on demand using the seed and neighboring chunks.
Only the quart grid is stored. The optional comparison layer records the
zoomed answer at every block independently. Decoration, structure influence,
lighting, persistence and activation are outside this measurement.

## Stock status graph

[LiveStatus](../../test/vanilla/LiveStatus.java) reads both stock chunk
pyramids and ticket thresholds into `graph.tsv`. Ranges below are inclusive
Chebyshev distances in chunks. A write radius of −1 allows no block-state writes.

| Requested stage | Direct generation prerequisites | Block write radius |
| --- | --- | --- |
| empty | None | −1 |
| structure_starts | empty at 0 | −1 |
| structure_references | structure_starts at 0–8 | −1 |
| biomes | structure_references at 0, structure_starts at 1–8 | −1 |
| terrain | biomes at 0–1, structure_starts at 2–8 | 0 |
| features | terrain at 0–1, structure_starts at 2–8 | 1 |
| initialize_light | features at 0 | −1 |
| light | initialize_light at 0–1 | −1 |
| spawn | light at 0, biomes at 1 | −1 |
| full | spawn at 0 | −1 |

Accumulating prerequisites extends a terrain request to biomes at 0–1
and structure starts at 2–9. A direct full request requires spawn at 0,
initialize_light at 1, terrain at 2, biomes at 3 and structure starts at
4–11. The loading pyramid requires only each previous center status except
for light, which needs initialize_light at 0–1. Its steps have no block
writes. Ticket levels 31–33 give full with entity ticking, block ticking
and full access respectively. Levels 34, 35 and 36 give initialize_light,
terrain and biomes. Levels 37–44 give structure_starts. A forced ticket
at level 31 therefore has a wider footprint than an isolated full request.

## Files

All numbers are big-endian. Arrays vary X fastest, then Z, then Y.
Chunk requests vary X fastest, then Z. The main `CASE.bin` begins with
eight ASCII bytes `CG263TER`, signed 32-bit DataVersion and signed 32-bit
chunk count. Each record has these consecutive fields.

| Field | Encoding |
| --- | --- |
| Seed, chunk X, chunk Z | i64, i32, i32 |
| Stock block state IDs | 98,304 u16, Y −64 through 319 |
| Biome IDs | 1,536 u16, quart Y −16 through 79 |
| Mark membership | 98,304 bytes, each 0 or 1 |
| Generation heights | 256 i16 each, WORLD_SURFACE_WG then OCEAN_FLOOR_WG |
| Pending postprocessing | Sections −4 through 19, each a u32 count and that many u16 offsets |

An offset packs section-local X in bits 0–3, Y in 4–7 and Z in 8–11.
Keep repeated offsets in their original order. Projection to a membership
flag loses both order and multiplicity. Heights are first-free Y.
Companion files follow the same record sequence without headers.

- `CASE.zoom.bin` contains 98,304 u16 biome lookups per chunk.
- `CASE.live.bin` contains 256 i16 heights each for WORLD_SURFACE,
  OCEAN_FLOOR, MOTION_BLOCKING and MOTION_BLOCKING_NO_LEAVES.
- `CASE.tsv` lists seed, chunk coordinates, total marks and unique marks.
- `blocks.tsv` identifies each numeric state by resource name and properties.
  `biomes.tsv` uses probe-local IDs in sorted resource-name order.

## Repeated capture results

Two fresh captures gave identical main files and both companion layers for
all four cases. In each case, live and generation surface and floor heights
agreed at every column. The larger squares each cover 512 × 512 blocks.

| Case | Seed | Inclusive X and Z chunk bounds | Pending | Unique | SHA-256 of main file |
| --- | ---: | --- | ---: | ---: | --- |
| pilot | 12345 | 1024 | 11 | 11 | `2e8ae8c62c351cc4be5f589ec2dcd4e6dd61e0b9a58764accd89beaf06368d15` |
| negative | 0 | −1 | 14 | 14 | `2e14a85417da2a9806e838f13bf08d38fae65aabb2f14376a92e119c83153111` |
| square | 12345 | 1008–1039 | 80,923 | 77,576 | `85e6a45b007be354d0546dc3f642fa77307dde6104a24d32b0e31af3132c1c1e` |
| zero | 0 | −16–15 | 20,810 | 20,301 | `4f392a63682df025cf3c42910865a5c634b657f994d597668ebd22f970e85435` |

The pilot contains 1,440 deep frozen ocean and 96 frozen ocean quart
samples. On-demand lookup gives 89,602 and 8,702 blocks respectively.
All eleven pilot marks point at water.

## Density rounding

The same capture runs [LiveDensity](../../test/vanilla/LiveDensity.java).
It saves `density.bin` with four complete volumes at chunk (1024, 1024)
and (1018, 1011) for seed 12345 and (−1, −1) and (−8, 7) for seed zero.
For both final density and chunk surface level it checks all 98,304 volume
values per chunk and samples 3,072 scalar positions. Every comparison uses
the raw single-precision bit pattern. Reproducing the measurements takes
a fresh capture with the command above and this [Rust check](../../crates/crabgen-worldgen/tests/live_density.rs).

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_DENSITY_263 = (Resolve-Path test/runs/live263/terrain/density.bin).Path
cargo test --locked --release -p crabgen-worldgen --test live_density -- --ignored
```

Java 26.3's interpolated volumes blend Z before X, then accumulate the
Y step with a float addition per block. Individual scalar queries use
X, Y, Z order. Applying the 26.4 upscaling operation to the same inputs
gave 93,898 differing final volume densities and 1,817 scalar differences.
After selecting the 26.3 operator at graph compilation, all 811,008 values
matched. Two captures produced SHA-256
`633453837331a929fd7897218959559db7960e29263024258ed4b9a3d63ee766`.
See the [terrain comparison](terrain-26.3.md) for effects beyond density.
