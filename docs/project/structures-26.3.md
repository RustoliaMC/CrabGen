# Java 26.3 structure inputs to terrain

[LiveStructures](../../test/vanilla/LiveStructures.java) exercises the normal
Overworld before decoration. It uses the stock generator, registry and
templates from the pinned 26.3 server bundle. No server starts. A temporary
storage access gives the template manager an empty local search path.
The helper does not install a world, place structure blocks or tick entities.

## Reproduce the controls

Prepare the [26.3 cache and Python environment](reference-26.3.md) and
use a fresh directory under `test/runs/live263`.

```powershell
.venv/Scripts/python.exe test/vanilla/live263_structures.py --out test/runs/live263/structures --cases pilot negative trial --data test/runs/data-dev/26.3
.venv/Scripts/python.exe test/vanilla/live263_structures.py --out test/runs/live263/structures --verify --data test/runs/data-dev/26.3
```

The launcher verifies the outer and inner JAR digests, compiles locally,
and runs each case in its own JVM with two active processors and a 2 GiB
heap ceiling. The second command reads the results without Java. The pilot
uses seed 12345 at chunk (1024, 1024). The negative control uses seed 0 at
(−1, −1). Omitting `--cases` runs these two controls. The opt-in `trial`
case uses seed 12345 at (1022, 1029) and (1022, 1030). To isolate structure
effects, capture the same coordinates separately with `live263.py --cases
trial` and its own output directory. Keep generated files in the ignored
test directory.

## Isolation and stage order

For a single target, the generator needs the biome chunk at the target
and the eight surrounding biome chunks. Each needs structure references
from a radius of eight chunks. The probe therefore creates 361 fresh
protochunks for the 19 × 19 dependency area.

1. A normal structure state and stock `ChunkGenerator.createStructures`
   select candidate sets, run weighted retries and assemble complete pieces
   on each owner. The placement origin is chunk (0, 0).
2. Stock `createReferences` runs for each of the nine biome chunks. A small
   read-only `WorldGenLevel` adapter provides registry access and only those
   protochunks already present. It fails on an unexpected call, missing
   neighbor or unmet explicit status.
3. The probe calls the stock serializer's `packStructureData` to obtain
   the actual `starts` and `References` compounds. It also records the
   structure manager's traversal before any sorting by resource name.
4. [LiveStructureDensity](../../test/vanilla/LiveStructureDensity.java)
   reads the stock beardifier's selected rigid pieces and junctions in
   order. For targets with inputs it compares every raw floating-point
   result of volume sampling with the corresponding scalar sample.
5. The shared [terrain capture](reference-26.3.md) runs `createBiomes`
   and `buildTerrain` with the same structure manager. Its block states,
   two biome grids, six heightmaps, flags and ordered postprocessing lists
   use the same binary layout as the structure-free controls.

The structure placement scan in 26.3 goes through `ChunkGenerator`.
The 26.4 helper on `StructureSet` is unavailable. A structure's own start
and the references from a target have separate lifetimes. Reading only
the target's local start misses neighboring terrain influences.

## Additional fixtures

Each case adds two files alongside the [terrain layers](reference-26.3.md).

- `CASE.structures.nbt` is an uncompressed big-endian NBT compound with
  `DataVersion`, `seed`, `owners` and `targets`. Each owner has chunk
  coordinates `x` and `z`, stock `structures` and a `bounds` compound
  keyed by structure ID. A 26.3 start stores its own namespaced `id` in
  addition to the parent key. Bounds are inclusive block coordinates in
  minimum X/Y/Z then maximum X/Y/Z order. Chunks that reached the reference
  stage also have `traversal`, a list of structure IDs and owner X/Z coordinates.
  Each target has coordinates, ordered `rigid` entries with `box`,
  `adjustment` and `delta`, ordered `junctions` with `source` X/ground-Y/Z,
  and a `nonzero` sample count.
- `CASE.beard.bin` contains one record per target with a nonempty piece
  or junction list, in request order. Each is big-endian i64 seed, i32
  chunk X and Z, then 98,304 binary32 samples with X fastest, Z next,
  Y from −64 through 319. The file is empty when no targets have inputs.

The [auditor](../../test/vanilla/live263_structures_check.py) checks the
owner halo and target sequence, reconstructed bounding boxes, reference
intersection tests and packed long array order. Java scans owners with X
outermost, then Z. The set of packed links for one type uses fastutil
iteration order. Cross-type traversal comes from the runtime's map and is
captured directly. The auditor independently follows the serialized
children and ordered links, selects rigid projections, clips junctions
and checks the resulting inputs against the stock beardifier. It validates
sample coordinates, counts, finiteness and complete stream consumption.
`summary.json` records counts and digests for subsequent verification.

## Observed controls

Two independent JVM captures gave identical bytes for all three cases
including structure NBT, ordered inputs, raw samples, terrain layers and
mark diagnostics. Both single-chunk terrain outputs were identical to
the earlier structure-free captures. The negative control had no starts.
The pilot had one mineshaft, one cold ocean ruin and a trial chamber in
its dependency area. All nine biome chunks referenced the trial chamber
at (1022, 1029). At the target the horizontal filters selected no pieces
or junctions. A reference alone does not imply a density change.

The two trial targets shared 380 owners. Their one trial chamber start
contained 256 pieces. All 12 biome chunks referenced that start. Both
targets had nonzero density, and the volume samples agreed bit for bit
with the scalar implementation at all 196,608 cells.

| Trial chunk | Rigid pieces | Junctions | Nonzero density samples | Changed blocks |
| --- | ---: | ---: | ---: | ---: |
| (1022, 1029) | 58 | 78 | 11,819 | 723 |
| (1022, 1030) | 41 | 80 | 12,288 | 31 |

All 754 changes relative to the structure-free square were air becoming
deepslate. Both biome layers, all six heights, update flags and ordered
postprocessing lists stayed unchanged. The raw trial density file had
SHA-256 `af94dbfda7944deb9dd373a17f49b0c7e8fbece191012f8aa9e0643a29425cec`.
The trial structure NBT had SHA-256
`b4ed607f2baee37cc07f8656a527d7688b15965235d4cd68df44a0808552a3be`.
These controls exercised a single influencing structure type per target.
They leave cross-type order and later block placement unverified.

## Release isolation

The two pinned caches have byte-identical definitions for all 52 structures,
21 sets, 245 template pools and 40 processor lists. The biome tags differ
for mineshaft, standard ruined portal, trial chamber and stronghold placement.
Java 26.3 has no ice caves biome. Among 1,511 templates, 16 differ even
after removing the version field. Fifteen are abandoned camp templates.
The snowy shepherd's house uses a different jigsaw connector spelling.
Always load the original 26.3 templates with DataVersion 5023 and resolve
states with the matching block registry.

## Replaying captured geometry in Rust

Run the [comparison](../../crates/crabgen-worldgen/tests/live_terrain/structures.rs)
against a directory containing all three cases.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_STRUCTURES_263 = (Resolve-Path test/runs/live263/structures).Path
cargo test --release --locked -p crabgen-worldgen --test live_terrain structures:: -- --ignored --nocapture
```

The test follows the recorded structure traversal and checks the owner
coordinates against each packed reference array. For each linked start,
it reads the terrain adjustment from the verified 26.3 structure definition.
The shared [geometric filter](../../crates/crabgen-worldgen/src/beardifier/inputs.rs)
selects the ordered boxes and junctions from the original child tags.
The independently captured `rigid` and `junctions` fields serve as expected
outputs. The test compares the selection, the raw bits of the resulting
density field and the complete terrain produced by `Worker::with_updates`.

The release replay matched every ordered piece and junction, all 196,608
raw sample words from the two trial chunks, and zero influence at all
196,608 cells of the two controls without inputs. Across all four chunks
the 393,216 block states, zoomed biomes and update flags, 6,144 quart
samples, six heightmaps per chunk and 50 ordered requests also matched.

This test replays the saved inputs. A [second comparison](trial-26.3.md)
generates trial chamber starts and references directly from the seed
and verified 26.3 data before checking the same terrain outputs.
