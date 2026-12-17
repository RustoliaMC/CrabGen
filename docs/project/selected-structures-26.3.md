# Java 26.3 selected structure starts

The [normal Overworld provider](../../versions/java-26-3/src/structures.rs)
combines the sets listed in `SUPPORTED_SETS`. These are the independently
tested families. Live status advancement also requires every other
applicable vanilla structure set, plus its placement and eligibility checks.

## Queries

Bind `Structures::new(&data, &terrain)` to a verified 26.3 pack and a
matching terrain instance. Call `in_chunk([cx, cz])` once per owner
and retain each returned `Start`. A given chunk may own several starts.
For each target, `linked(target, &starts)` needs the complete square of
owners within eight chunks. It accepts a larger tile and rejects mixed
seeds or duplicate starts. Each nonempty reference array is ordered by
the vanilla long set for that structure ID. The map's key order does
not define cross-family density ordering.

Only [trial chambers](trial-26.3.md) supply terrain density among these
families. Their rigid boxes and junctions pass directly to the terrain
worker through `linked.inputs.finish()`. The owner exposes its full NBT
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

Run the additional natural mine cases in a separate capture directory.

```powershell
.venv/Scripts/python.exe test/vanilla/live263_structures.py --out test/runs/live263/mines-ocean --cases mine mesa rejected --data test/runs/data-dev/26.3
$env:CRABGEN_EXTRA_STRUCTURES_263 = (Resolve-Path test/runs/live263/mines-ocean).Path
cargo test --locked --release -p crabgen-java-26-3 --test structures extended_halos -- --ignored --nocapture
```

The extra searches matched both normal starts in the mine halo and the
normal and mesa starts in the mesa halo. The four networks contained
690 children. The mesa owner at (1695175, −480231) had 265 pieces.
At seed 0, (−480707, −146474) passed the frequency gate and both biome
checks rejected the start. All three cases matched their mineshaft
references, including 18 nonempty links in the two positive neighborhoods.
The extended test checks the supported families' owner NBT, adjusted
bounds and reference order independently of unrelated structures.
