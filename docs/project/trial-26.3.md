# Fresh Java 26.3 trial chamber starts

[TrialChambers](../../versions/java-26-3/src/trial.rs) implements one
structure family for the normal Overworld. It generates the owners, the
references that link target chunks to those owners and the pieces and
junctions used to adjust terrain density. The stage ends before placing
template blocks. A trial-only result cannot complete either structure
status because vanilla also evaluates the other Overworld sets.

## Provider boundary

Construct `TrialChambers::new(&data, &terrain)` once for a 26.3 terrain
source. The constructor checks the release, DataVersion 5023 and block
registry fingerprint. It indexes the 47 trial pools, the empty fallback
and 191 template resources from that pack. It resolves the 55 allowed
biomes through the 26.3 biome table. The 26.4 tag also lists ice caves.

1. Call `in_chunk([x, z])` for each owner. The sole structure in the set
   uses a linear random spread grid with spacing 34, separation 12 and
   salt 94251327. A singleton set consumes no weighted-choice draw.
2. For each grid candidate the [shared layout](../../crates/crabgen-worldgen/src/jigsaw/layout.rs)
   starts a fresh large-feature legacy stream. The base Y is uniform from
   −40 to −20 inclusive. Aliases use a separate stream keyed by the
   unrotated base position. The generation point is checked at its
   floor-aligned noise quart. All trial pools are rigid. A projected
   surface request is an error for this provider.
3. The layout uses depth 20, distance 116 and dimension padding 10.
   Save each accepted `Start` once. Its inclusive union box is inflated
   by 12 blocks on every side for referencing. The child boxes retain
   their original coordinates.
4. Give `linked(target, &owners)` every accepted trial start within
   eight chunks of the target, including diagonal neighbors. It selects
   intersecting bounds and visits [packed references](../../crates/crabgen-worldgen/src/placement.rs)
   in stock order. Each child contributes its ordered rigid box and
   junctions through [Inputs](../../crates/crabgen-worldgen/src/beardifier/inputs.rs)
   using the encapsulate adjustment.
5. For a target with no other terrain influence, pass the result of
   `linked.inputs.finish()` to `Worker::with_updates`. For a mixed
   neighborhood the caller must instead accumulate the linked starts of
   all families in structure-manager order. `Start::contribute` appends
   one trial start to a shared collector.

The geometry stays in memory throughout. `Start::tag()` explicitly
materializes the 26.3 child compounds and structure ID when a host or
test requires them. The 26.4 [provider](jigsaw.md) retains its existing
structure-set selection and saved tag format.

## Reproduction

Capture the three [stock controls](structures-26.3.md) with their 26.3
block and biome dictionaries. Use the directory containing the resulting
`pilot`, `negative` and `trial` records.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_STRUCTURES_263 = (Resolve-Path test/runs/live263/structures).Path
cargo test --locked --release -p crabgen-java-26-3 --test trial -- --ignored --nocapture
```

The [fresh comparison](../../versions/java-26-3/tests/trial.rs) builds
all starts before opening the fixture. For each target it uses the
nine-chunk owner radius needed to cover the 3 × 3 biome neighborhood
and the eight-chunk reference search around each biome chunk.
The [shared checks](../../test/vanilla/live263_compare.rs) compare the
typed density inputs, the raw bits of each sample and the resulting
carved terrain with the independent JVM records.

## Measured results

The release test matched the trial chamber entries for all three cases.
The two positive cases overlap and cover the same natural structure at
chunk (1022, 1029). Its entire start tag, all 256 ordered children, 510
junctions and adjusted bounds matched. The minimum block corner was
(16277, −66, 16376) and the maximum was (16412, 18, 16528).

| Case | Owner chunks checked | Reference queries | Trial links | Selected boxes | Selected junctions |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pilot | 361 | 9 | 9 | 0 | 0 |
| Negative | 361 | 9 | 0 | 0 | 0 |
| Trial | 380 | 12 | 12 | 99 | 158 |

The pilot has a reference even though the target has no pieces or
junctions inside the density window. The negative control has no starts.
For both cases the entire target density contribution was zero. Both
affected chunks matched all 196,608 raw stock sample words, including
24,107 nonzero values. Across all four chunks the 393,216 block states,
zoomed biome IDs and update flags, 6,144 quart biomes, six heightmaps per
chunk and 50 ordered postprocessing offsets matched exactly.

These captures exercise one distinct accepted start and no cross-family
density interactions. They do not establish coverage of all trial chamber
alias choices, all seed and biome combinations, mixed structure order or
a full live structure stage.
