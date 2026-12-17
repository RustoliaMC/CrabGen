# Java 26.3 terrain comparison

The shared Rust terrain worker matched the [stock 26.3 reference](reference-26.3.md)
for the four cases below. This comparison covers fresh, normal Overworld chunks
through `minecraft:terrain`, with structures disabled, no blending and no
game ticks. It exercises the library in memory on Windows x86-64. A live
Rustolia request, host-owned neighbor data, decoration, lighting, activation,
save and reload require separate verification.

## Results

Each square covers 512 × 512 blocks. Each single-chunk control repeats one
coordinate from its corresponding square. There are 2,050 comparisons over
2,048 distinct seed and chunk combinations.

| Case | Seed | Inclusive chunk X and Z | Chunks | Ordered marks | Distinct marked cells | Sections with marks | Differences |
|---|---:|---|---:|---:|---:|---:|---:|
| pilot | 12345 | 1024 | 1 | 11 | 11 | 1 | 0 |
| negative | 0 | −1 | 1 | 14 | 14 | 2 | 0 |
| square | 12345 | 1008–1039 | 1,024 | 80,923 | 77,576 | 1,569 | 0 |
| zero | 0 | −16–15 | 1,024 | 20,810 | 20,301 | 633 | 0 |

The [Rust test](../../crates/crabgen-worldgen/tests/live_terrain.rs) opens
the pinned 26.3 cache with reports, checks DataVersion 5023 and compares
all 35,723 block state names and properties with the JVM dictionary. It
resolves the probe's 67 biome IDs by name. Local biome IDs depend on the
provider's climate table and must never cross the boundary as raw indices.

Each case uses one seeded terrain worker and a separate quart sampler.
The [streaming reader](../../crates/crabgen-worldgen/tests/live_terrain/stock.rs)
checks the header, count, seeds, positions and end of each file. It only
holds one expected chunk at a time. Across the four cases the test compares
all of the following with exact equality.

- 201,523,200 block states, the same number of block-resolution biome
  lookups and one pending fluid flag per block.
- 3,148,800 quart biome entries from sections −4 through 19.
- 3,148,800 absolute first-free heights across all six stock maps. Both
  generation and live surface and floor results are checked separately
  against the corresponding Rust predicate. Motion blocking is checked
  with and without leaves.
- 49,200 ordered section lists including empty lists. The 101,758 entries
  refer to 97,902 distinct marked cells across the comparisons. An unordered
  set would lose 3,856 repeated entries. The test projects the stock offsets
  back to flags and checks that projection before comparing either field.

## Divergences found during migration

The first replay with the original shared rules had 993 differing block
states in `square` and 1,352 in `zero`. The single negative chunk also
exposed one of those errors. At block (−5, −10, −16) the Rust carver removed
deepslate present in stock. Using the 26.3 trigonometric table lookup in
carvers restored this witness.

The initial climate lookup disagreed at 566 quarts and 34,804 zoomed blocks
in `square`, and at 1,135 quarts and 73,630 zoomed blocks in `zero`. The
26.3 `Climate.Parameter.distance` interval includes its upper endpoint.
The 26.4 distance adds one at the upper endpoint. The
[resolver](../../crates/crabgen-worldgen/src/climate.rs) selects the rule
once per query from the bound release and applies it consistently to the
previous row, tree bounds and leaf rows. The original row order, tie cursor
and reported interval bounds used to construct the tree stay intact.

After the climate and carver corrections, flags, biomes and heights agreed
but 192 blocks in `square` and 14 in `zero` still differed. For example, at
(16296, 28, 16181), stock had water where Rust had packed ice. Java 26.3
fills terrain, builds the surface, then carves. Replaying these phases in
that order through [`Worker::with_updates`](../../crates/crabgen-worldgen/src/terrain/updates.rs)
resolved the packed ice, soil and gravel differences and reproduced all
ordered marks. It required no special-case material or coordinate override.

## Biome zoom reference

The stock 26.3 `BiomeManager` sums the squared Z, Y and X distances in that
order. The cached 26.4 resolver sums X, Y and Z. The difference can change
the winning quart after floating-point rounding. At seed 0 and block
(172568, 52, 292), direct stock 26.3 selected (43141, 13, 73). The cached
26.4 path selects (43142, 13, 73). Use `BiomeZoom::java_26_3(seed)` for
the direct path. `BiomeZoom::new(seed)` retains the cached 26.4 behavior.
`Biomes::with_preset` chooses the correct implementation from the verified
release.

The small, always-on test in `live_terrain.rs` checks scalar and section
queries against four 26.3 JVM vectors. To reproduce the hashes with the
stock classes, construct a `BiomeManager` with `BiomeManager.obfuscateSeed(seed)`
and a source callback that records each selected quart triple before clamping.
Visit every block in the section containing the sample, X fastest, Z next
and Y last. For each `getBiome(x,y,z)` call, feed the selected signed quart
X, Y and Z as three big-endian 32-bit integers to SHA-256. The four sections
include a negative origin, the bottom and top build sections and the
minimum signed 64-bit seed.

## Run the tests

Follow the [capture instructions](reference-26.3.md#reproduce-a-capture)
for all four cases. Use the Python verifier on the local files first. Keep
JARs, caches, dictionaries and vectors under their ignored development paths.
From the repository root in PowerShell, run the following commands.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_TERRAIN_263 = (Resolve-Path test/runs/live263/terrain).Path
cargo test --locked -p crabgen-worldgen --release --test live_terrain
cargo test --locked -p crabgen-worldgen --release --test live_terrain -- --ignored --test-threads=1
```

Append `--nocapture` to show each case's counts. A failure reports mismatch
totals and the first witness for each field. The stock probes use a fixed
neighborhood and a fresh generator. Keep release and input hashes with the
results when comparing a future provider or a live Rustolia capture.
