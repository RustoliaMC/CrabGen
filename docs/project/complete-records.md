# Java 26.4 full terrain records

[`save::complete::encode`](../../crates/crabgen-app/src/save/complete.rs) builds one in-memory
NBT document for the terrain store of a fresh Overworld. Use it
only after the provider has finished the chunk and resolved every write
from its neighbors. This API has no file, scheduler or publication side
effects. It cannot infer that generation finished from a block volume.
Use [terrain fields](terrain-records.md) or a
[terrain checkpoint](proto.md) while more stages are needed.

The dimension-aware API is `save::complete::encode_dimension`. It uses the
same input fields and registry lookups. The table below describes the
Overworld defaults. For Nether and End, use 65,536 cells per volume,
16 mark lists, Y from 0 to 255, and 18 light sections including the two
boundaries. Use `complete::updates_for` to convert absolute marks.
Reject Nether skylight, marks and block entities outside build height,
incorrect light counts and maps above 256. Scheduled ticks can still
target positions outside build height.

## Inputs at the save point

Supply `complete::Input` and the two registry lookups used by
`terrain::encode_ordered`. Resolve each block ID to a `palette::State`
with canonical palette properties and each biome ID to its registry name.
All fields must describe the same chunk at the same time.

| Input | Required form |
| --- | --- |
| Terrain | Final blocks and biomes, each with 98,304 cells, X fastest then Z then Y. Use `complete::packed_heightmaps` with the four [live maps](heightmaps.md) after the last block changes. |
| Remaining marks | `complete::updates(chunk, marks)` accepts absolute X, Y, Z triples. Duplicates and order within each of the 24 sections are significant. Only include marks still pending at save time. |
| Lighting | All 26 [light sections](light.md) from Y = −5 through 20. The outer two have only a byte Y and the supplied light layers. Omit each outer section when both layers are absent. |
| Structures | The [provider's compound](../../versions/java-26-4/src/pieces/references.rs) with `starts` and `References`. Supply both even when empty. Local starts belong to this chunk. Arrays retain the provider's ordering of unique owners in the eight-chunk radius. |
| Block and fluid ticks | Two ordered slices of `Tick`. Supply namespaced type, absolute X, Y, Z, signed delay relative to the save clock and priority from −3 to 3. Each type and position pair is unique per queue. Tick Y can be outside build height. |
| Block entities | Ordered `Vec<BlockEntity>` with complete NBT payloads including ID and integer coordinates. Supply the packing mode separately. Each position must be unique and in bounds. |
| Clock | Both `LastUpdate` and `InhabitedTime` are signed longs. Inhabited time must be nonnegative. |

The caller resolves [deferred work](../../versions/java-26-4/src/neighborhood/pending.rs)
before encoding. A generation request may have been consumed, changed or
replaced by another request by save time. Keep tick order and block entity
order explicit. Sorting by position can change list equality.

Stock `LevelChunk.getBlockEntityNbtForSaving` writes `keepPacked` as a
byte. Use `Packing::Loaded` for an instantiated entity saved with full
metadata (0) and `Packing::Pending` for a retained NBT payload (1). Only
the latter permits a `DUMMY` placeholder. The encoder rejects a second
packing flag in the payload. It leaves nested metadata intact.

The encoder checks the outer envelope, attaches light and writes
`isLightOn = 1b` and `status = minecraft:full`. It excludes generation-only
heightmaps and noise biomes. Non-block entities and points of interest
have independent stores. The provider remains responsible for registry
membership, structure pieces, entity contents, tick semantics and
generation completeness. Apply `crabgen_nbt::encode` with bounds before
writing to Anvil to check nested payloads and total document limits.

## Stopped-save comparison

The [read-only example](../../examples/check_complete.rs) decodes stock
terrain, expands both palettes into registry IDs, recomputes all four
heightmaps, unpacks marks, parses ticks and separates block entity flags.
It reuses saved light bytes, structure payloads and block entity fields.
Each rebuilt document passes through the binary NBT writer and reader
before comparison. The check reports any differences in palette encoding
separately and fails on any differing cell or other field. Compound key
order, compressed bytes and region headers are outside this check.

With a local [26.4 cache and reports](version-data.md) and stopped runs,
execute from the repository root.

```powershell
cargo test --locked -p crabgen-app --lib -- save::complete::
cargo run --locked --release --example check_complete -- test/runs/data-dev/26.4 test/runs/pilot/02-frozen/world
cargo run --locked --release --example check_complete -- test/runs/data-dev/26.4 test/runs/pilot/03-frozen/world
cargo run --locked --release --example check_complete -- test/runs/data-dev/26.4 test/runs/zero-origin/01-frozen/world --seed 0 --center 0 0
```

All three 512 × 512 squares matched exactly at the decoded NBT level,
including palette representation and list order. Both pilot runs used
seed 12345 and center (16384, 16384). Each comparison used its own
reference. Tick counts differed between the two runs.

| Save | Exact chunks | Sky / block arrays | Marks | Block / fluid ticks | Loaded block entities | Starts / references |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Pilot 02 | 1,024 | 3,917 / 3,631 | 0 | 66,156 / 53,795 | 197 | 8 / 445 |
| Pilot 03 | 1,024 | 3,916 / 3,627 | 0 | 67,180 / 53,792 | 197 | 8 / 445 |
| Zero origin | 1,024 | 3,368 / 3,410 | 16 | 210,097 / 3,330 | 249 | 7 / 394 |

One full zero-origin chunk retained all 16 marks. No sampled chunk had
a light-only boundary or pending block entity. Synthetic tests exercise
both boundaries, both packing modes, repeated marks, invalid ownership,
tick uniqueness and malformed inputs. The comparison establishes
serialization fidelity given completed inputs. Generating those inputs
from a seed requires separate parity checks.

## Nether and End reference saves

The [stock controller](testing.md#run-fresh-trials) runs its load tickets,
readiness checks and removals in the requested dimension. The local
[comparison tool](../../test/vanilla/compare.py) reads its dimension
directory, uses the native section range and reports absolute Y. Never
scale coordinates between dimensions. From a PowerShell session with
the test environment active, an accepted EULA and a prepared 26.4 cache,
use fresh output paths.

```powershell
foreach ($dim in 'end','nether') {
    $root = "test/runs/$dim-origin"
    python test/vanilla/vanilla.py --out $root --dimension $dim --center 0 0 --side 128 --seed 12345 --processors 2 --modes frozen frozen --compare --accept-eula
    if ($LASTEXITCODE) { throw "Reference failed for $dim" }
    foreach ($trial in '01-frozen','02-frozen') {
        crabgen verify "$root/$trial/world" 128 --dimension $dim --seed 12345
        if ($LASTEXITCODE) { throw "Invalid records for $dim" }
    }
    cargo run --release --locked --example check_complete -- test/runs/data-dev/26.4 "$root/01-frozen/world" --dimension $dim --center 0 0 --side 128 --relight
    if ($LASTEXITCODE) { throw "Re-encoding failed for $dim" }
}
```

All four runs had zero generation ticks on Windows x86-64. Within
each pair all 4,194,304 block states and biome names matched. No
compared Nether fields differed. Ten End chunks differed in the raw
entity list, with equality after removing UUIDs. Rust verified 64 full
terrain records per save and ten End entity records per End save.

For each first run the checker resolved blocks and biomes from the
local cache, recomputed all four heightmaps, rebuilt the terrain records
using saved lighting and re-decoded the NBT. All 128 documents matched
exactly, including palette order. The Nether case included 542 pending
fluid ticks, two block ticks, a loaded block entity, one structure start
and two references. The normal Overworld regression used 64 chunks at
(16384, 16384) in the second pilot and matched all 64 documents.
These tests measure encoding from saved input. The separate [lighting
comparison](light.md#nether-and-end) starts with just the final blocks.
