# Java 26.3 normal Overworld structure starts

The [normal Overworld provider](../../versions/java-26-3/src/structures.rs)
combines all 18 sets listed in `SUPPORTED_SETS`. The release test
independently enumerates the structure sets with at least one permitted
Overworld biome and checks registration. This API generates unplaced
starts, reference arrays and terrain inputs. A live caller must also supply
complete neighborhoods and resolve mixed traversal order.

## Queries

Bind `Structures::new(&data, &terrain)` once to a verified 26.3 pack and
a matching normal Overworld terrain instance. The constructor rejects
Large Biomes and Amplified inputs even with a matching registry.
The resulting `Structures` owns the loaded
tables and is `Send + Sync + 'static`. A world can hold both objects as
fields and share the prepared structures between workers. Cloning the
immutable [biome handle](../../crates/crabgen-worldgen/src/biomes.rs)
shares its router, resolver and tables by reference count. Samplers and
noise cursors borrow those tables directly. Queries never reopen the
cache and keep their random streams and tie cursors local.

Call `in_chunk([cx, cz])` once per owner
and retain each returned `Start`. A given chunk may own several starts.
For each target, `linked(target, &starts)` needs the complete square of
owners within eight chunks. It accepts a larger tile and rejects mixed
seeds or duplicate starts. Each nonempty reference array is ordered by
the vanilla long set for that structure ID. The map's key order does
not define cross-family density ordering.

The provider can infer the terrain traversal if at most one referenced
structure ID has a terrain adjustment. With two or more, `linked` returns
`Error::AmbiguousOrder`. Use `linked_in_order(target, &starts, &ids)` with
the observed manager traversal for this target. Include each referenced
ID with a terrain adjustment exactly once. The provider rejects duplicate,
missing and extra IDs. It orders owners within each ID independently.

Rigid boxes and junctions pass directly to the terrain worker through
`linked.inputs.finish()`. The owner exposes its full NBT
through `Start::tag()` on demand. Template placement, support blocks,
loot, entity writes and activation happen in later stages.

## Mineshafts

The [26.3 loader](../../versions/java-26-3/src/structures/mineshaft.rs)
validates the one-chunk spacing, zero separation, zero salt and
`legacy_type_3` frequency gate. Every chunk is the candidate of its own
cell. The large-feature legacy stream draws a double and compares it
with 0.004 rounded first to a Java float. The [network builder](../../crates/crabgen-worldgen/src/mineshaft.rs)
starts a fresh large-feature stream, consumes one double, then generates
the unshifted graph. It tries normal and mesa variants in weighted retry
order. Each variant reuses the graph and starts from its final random
state. Mesa vertical adjustment can request the pre-structure surface.

The biome query uses local X 8 and Z 0 at Y 50 plus the vertical shift,
aligned down to the noise quart. Resolving nested biome tags from the
26.3 cache gives 52 normal and three mesa biomes. The 26.4 normal tag
also has ice caves. Room entrances, corridor flags, rail and spider
choices, crossings and stairs remain in expansion order.

## Ocean ruins

The [26.3 selector](../../versions/java-26-3/src/structures/ruins.rs)
loads the linear spacing-20 grid with separation 8 and salt 14357621.
A candidate retries warm and cold variants in weighted order. A single
unzoomed biome cursor checks the center column from quart Y −17 through 79
until a biome matches, then rechecks at the floor quart. The ocean floor
comes from the base column before structures, carving or surface materials.
The cold selector has six biomes and the warm selector has three.

An accepted ruin uses a fresh large-feature stream. The [shared planner](../../crates/crabgen-worldgen/src/ocean_ruin.rs)
places the origin at Y 90 regardless of the floor height sampled for
eligibility. It chooses rotation, size and template, then tries satellites
for a selected large cluster. Collision tests use a 16 × 1 × 16 main
footprint and 6 × 1 × 7 satellite footprints. The saved reference box
uses the union of actual rotated template dimensions. Cold pieces retain
the brick, cracked and mossy overlays in order, each with its own integrity.

## Jigsaw sets

The [selector](../../versions/java-26-3/src/structures/jigsaws.rs) shares
one Overworld connector catalog across all six sets. Each set reads its
own placement grid, weighted choices and biome tags from 26.3. Outposts
require the historical one-in-five frequency test and no village grid
candidate within ten chunks on both horizontal axes, including corners.
The village need not pass its biome checks to exclude an outpost.

The selected [layout](../../crates/crabgen-worldgen/src/jigsaw.rs)
preserves the order of children and each child's junctions. The verified
rule identifies the adaptation for each village, pillager outpost and
abandoned camp (`beard_thin`), ancient city (`beard_box`), trail ruin
(`bury`) and [trial chamber](trial-26.3.md) (`encapsulate`). Each start
expands its aggregate bounds by twelve blocks for reference discovery.
Individual child bounds remain unchanged.

## Strongholds

The [26.3 provider](../../versions/java-26-3/src/structures/strongholds.rs)
loads both biome tags and uses the [shared stronghold generator](../../crates/crabgen-worldgen/src/stronghold.rs).
It draws 128 stock ring positions and forks a separate relocation stream
for each one. The 112-block search can only reach chunks within seven
chunks on both axes. A nearby query resolves that search once and caches
its eligible owner or rejection in the seed's table.

The relocation scans a 57 by 57 grid of unzoomed quart positions at Y 0
and reservoir-samples matches to the preferred biome tag. A fresh cursor
tests the relocated chunk's minimum X and Z at Y 0 for eligibility.
Only a successful owner query generates the layout. Attempts without a
portal room retry at the next seed. All pieces share the final height
offset. The reference box is inflated by twelve blocks. Density uses
the shifted piece boxes with `bury`, no ground delta and no junctions.

## Ocean monuments

The [selector](../../versions/java-26-3/src/structures/monuments.rs)
loads a triangular grid with spacing 32, separation 5 and salt 10387313.
A vertical center-column check must find a deep-ocean biome. The
[neighborhood check](../../crates/crabgen-worldgen/src/monument.rs)
then requires all 3,600 quarts in a radius-29 box centered at local
(9, 63, 9) to be ocean or river. The same unzoomed biome cursor tests
the center at the pre-structure ocean floor.

The unplaced start contains one `minecraft:omb` child. The building
exposes an uninflated 58 by 23 by 58 block box at Y 39 through 61.
It does not change terrain density. The room graph belongs to placement.

## Ruined portals

The [selector](../../versions/java-26-3/src/structures/portals.rs)
uses a linear grid with spacing 40, separation 15 and salt 34222645.
The [shared layout](../../crates/crabgen-worldgen/src/portals.rs)
retries all seven weighted entries, retaining the ineligible Nether
variant in the draw. Each attempted layout has a separate random stream.
The biome column at the chunk minimum can reject variants before
choosing a setup or loading the support columns.

After drawing template, rotation and mirror, the center and four
corners of the transformed template determine height. At least three
corners must have support at the same level before the cutoff. Ocean
floor placement excludes fluid support. The final generation point
determines biome eligibility and temperature. The sole child retains
the transformed bounds, setup and properties. It contributes no density.

## Treasure, scattered buildings and shipwrecks

The [six selectors](../../versions/java-26-3/src/structures/scattered.rs)
test the unzoomed biome column through the center of each eligible
chunk. The treasure grid nominates every chunk and applies a separate
`legacy_type_2` one-percent frequency test using salt 10387320. Both
pyramid types require the base surface at each of the four corners to
reach at least Y 63. The corner offsets use the full unrotated dimensions,
21 by 21 for a desert pyramid and 12 by 15 for a jungle temple.

The final center biome check uses the ocean floor for treasure and
submerged wrecks, and the surface for beached wrecks, igloos, swamp
huts and both pyramids. The [geometry](../../crates/crabgen-worldgen/src/scattered.rs)
starts each accepted layout from a fresh large-feature stream. A buried
treasure child is still a single point at local (9, 90, 9). Igloos and
wrecks also start at Y 90 before placement. The two ship variants retain
separate pools of 20 submerged and 11 beached templates.

## Woodland mansions

The [26.3 selector](../../versions/java-26-3/src/structures/mansions.rs)
uses the triangular grid with spacing 80, separation 20 and salt 10387319.
At local X and Z seven the [shared layout](../../crates/crabgen-worldgen/src/mansions.rs)
draws a rotation and samples four terrain columns five blocks apart.
The lowest surface must reach Y 60 and the final biome must qualify.
The same stream generates corridors and rooms for each floor, then
assembles the exterior and interior templates in order. The transformed
piece boxes determine the reference bounds without terrain adjustment.

## Replay

Capture the three [original controls](structures-26.3.md) first.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_STRUCTURES_263 = (Resolve-Path test/runs/live263/structures).Path
cargo test --locked --release -p crabgen-java-26-3 --test structures fresh_structure_halos_and_terrain -- --ignored --nocapture
```

The [replay](../../versions/java-26-3/tests/structures.rs) generates
all owners before opening the JVM fixture. It checks every supported
start and adjusted bound in the radius-nine halo, every corresponding
reference and manager traversal in the radius-one biome halo, and the
[typed density and complete terrain](../../test/vanilla/live263_compare.rs)
for each target. Seed 12345 at chunk (1024, 1024) exercises the normal
mineshaft at (1029, 1017). The complete start and 133 child tags matched
the stock pre-placement NBT. Its bounds spanned blocks (16406, 3, 16208)
through (16520, 26, 16345). The seed-zero control at (−1, −1) had no starts.

Run the six additional natural cases in a separate capture directory.
Each comparison uses the same release and seed as its corresponding JVM control.

```powershell
.venv/Scripts/python.exe test/vanilla/live263_structures.py --out test/runs/live263/mines-ocean --cases mine mesa rejected cold warm cluster --data test/runs/data-dev/26.3
$env:CRABGEN_EXTRA_STRUCTURES_263 = (Resolve-Path test/runs/live263/mines-ocean).Path
cargo test --locked --release -p crabgen-java-26-3 --test structures extended_halos -- --ignored --nocapture
```

The extra searches matched both normal starts in the mine halo and the
normal and mesa starts in the mesa halo. The four networks contained
690 children. The mesa owner at (1695175, −480231) had 265 pieces.
At seed 0, (−480707, −146474) passed the frequency gate and both biome
checks rejected the start. All three cases matched their mineshaft
references, including 18 nonempty links in the two positive neighborhoods.
The extended test also compares the cold ruin at (1021, 1020), the warm
ruin at (−797358, 645129) and the seven-piece warm cluster at
(−142893, −646675). The cold start uses three overlays. The isolated
warm start uses one template. The extended halos include unrelated
monuments and ruined portals, which have no terrain adjustment.
The comparison also checks their tags, bounds and references.

| Cases | Owner positions | Reference queries | Links | Terrain chunks | Ordered marks |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pilot, negative and trial | 1,102 | 30 | 21 | 4 | 50 |
| Mine, mesa and rejected | 1,083 | 27 | 18 | 3 | 91 |
| Cold, warm and cluster | 1,083 | 27 | 19 | 3 | 201 |

Counts include repeated coordinates across captures. The release replay
matched every start and link in all three original owner halos. All ten
targets matched the selected density inputs and per-block density bits,
983,040 block states, zoomed biome IDs and update flags, 15,360 quart
biomes, six heightmaps per chunk and 342 ordered marks. Nine of the 84
marks on the mine target repeated earlier offsets.

### Family controls

Capture the twenty additional family targets together. A fresh JVM
produces each target. The preconditions for collecting them are the same
as for the [original capture](structures-26.3.md).

```powershell
.venv/Scripts/python.exe test/vanilla/live263_structures.py --out test/runs/live263/families --cases snowy plains taiga savanna desert city trail outpost forest_camp savanna_camp stronghold stronghold_zero monument monument_south portal ocean_portal mountain_portal jungle_portal swamp_portal desert_portal --data test/runs/data-dev/26.3
$env:CRABGEN_FAMILIES_263 = (Resolve-Path test/runs/live263/families).Path
cargo test --locked --release -p crabgen-java-26-3 --test structures jigsaw_halos -- --ignored --nocapture
```

The first ten halos contain all five village variants, the forest
and savanna variants of eighteen abandoned camp types, an ancient
city, a trail ruin and an outpost. Including
nearby chambers and a second snowy village, all 16 jigsaw starts and
2,001 ordered children matched. The nine queries per case returned 84
jigsaw links in total. Across these ten chunks the comparison matched
983,040 terrain cells, 76,231 nonzero structure density samples and
155 ordered marks.

The stronghold controls in the same capture use both world seeds.

```powershell
cargo test --locked --release -p crabgen-java-26-3 --test structures stronghold_halos -- --ignored --nocapture
```

At seed 12345 the owner (−105, 124) had 115 pieces. At seed 0 the
owner (−13, −106) had 226. All 341 children, both reference boxes and
18 stronghold links matched. The two targets selected 28 and 35 rigid
pieces respectively. Both matched all density samples, terrain fields
and the 26 pending marks.

Replay the two monument targets from the family capture.

```powershell
cargo test --locked --release -p crabgen-java-26-3 --test structures monument_halos -- --ignored --nocapture
```

At seed 12345, chunks (1037, 1014) and (1036, 1037) saved orientations
3 and 1 respectively. Both starts, all 18 monument links, every terrain
field and 124 pending marks matched.

Replay the six portal variants from the same family capture.

```powershell
cargo test --locked --release -p crabgen-java-26-3 --test structures portal_halos -- --ignored --nocapture
```

The standard portal selected an underground setup at Y −4. Both swamp
and ocean variants chose the ocean floor. The mountain and jungle
portals chose the land surface and the desert variant was partly buried.
The six starts, nine portal links, terrain fields and 289 marks matched.

### Mixed adjustments

```powershell
.venv/Scripts/python.exe test/vanilla/live263_structures.py --out test/runs/live263/mixed-both --cases mixed_pieces mixed --data test/runs/data-dev/26.3
$env:CRABGEN_MIXED_263 = (Resolve-Path test/runs/live263/mixed-both).Path
cargo test --locked --release -p crabgen-java-26-3 --test structures mixed_adjustments_require_observed_order -- --ignored --nocapture
```

Repeat the capture in fresh directories to study JVM traversal order.
At seed 12345, chunk (1004, 1041) linked a snowy village and trial
chambers in all nine queries. Three independent stock processes visited
the village first and two visited the chambers first. Reversing the
traversal list at each query made the decoded NBT equal. At this target,
all ten selected rigid boxes belonged to the chambers and all five
structure density grids matched bit for bit. The observed orders disprove
a fixed alphabetical order between these two IDs.

At the second target (−158061, −136669), both linked families contributed
rigid boxes. Each of two fresh stock processes visited seven trail ruin
pieces followed by two trial chamber pieces. The test checks that changing
the order changes the selected piece sequence while preserving the
reference arrays. It uses the observed ID order for the density and terrain
comparison. Neither experiment establishes a general rule for guessing
future mixed traversals. The [engine check](engine.md#structure-stage-checks)
can now admit both columns without a recorded order by verifying that
every possible traversal gives the same density bits. An order-dependent
column still needs a recorded traversal.

### Scattered structures and woodland controls

```powershell
.venv/Scripts/python.exe -B test/vanilla/live263_structures.py --out test/runs/live263/remaining --cases treasure temple jungle igloo hut ship beached mansion mansion_alt mansion_rejected --data test/runs/data-dev/26.3
$env:CRABGEN_REMAINING_263 = (Resolve-Path test/runs/live263/remaining).Path
cargo test --locked --release -p crabgen-java-26-3 --test structures scattered_halos -- --ignored --nocapture
cargo test --locked --release -p crabgen-java-26-3 --test structures mansion_halos -- --ignored --nocapture
```

The seven scattered targets cover treasure, both pyramid types, a
single-piece igloo, a swamp hut and both shipwreck types. All 29 starts,
2,540 children and 79 links across the seven owner halos matched. The
igloo selected a top without a basement. The ship and beach targets
exercise six links per ship type. These targets also match all density,
terrain and biome fields and 284 marks.

The mansion starts at (390679, −1089234) and (1314733, 1010426) had
565 and 415 children respectively. Seed 12345 also nominated
(273080, −377790), which produced no mansion. All three controls matched
their owner halos, 18 mansion links, terrain fields and 424 marks.

### Combined result

With the five capture directories set above, run all thirteen checks together.

```powershell
cargo test --locked --release -p crabgen-java-26-3 --test structures -- --include-ignored --nocapture
```

Across 42 target chunks, the comparison covered 14,820 owner positions
and 372 reference queries, including repeated coordinates. It matched
all 134 starts with 13,881 children, 422 links, all 4,128,768 structure
density samples and all 4,128,768 terrain cells. There were 142,275
nonzero structure density samples and 1,659 marks on 1,649 distinct cells
counted per target. The test compares the complete stock owner and
reference maps. All 18 normal Overworld sets appear in the captures.
The sampled variants do not exhaust the registry. Later block placement
and live status advancement require separate comparisons.

The ownership tests check the thread-safety bounds and exercise concurrent
readers after dropping both the cache and terrain bindings. The readers
start with a shared ring search and then query a village, trial chambers
and mineshaft in opposite order. They must produce identical owner tags.
