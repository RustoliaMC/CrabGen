# Java 26.4 multiface growth

[Multiface](../../versions/java-26-4/src/multiface.rs) covers both
stock configured growth features, `minecraft:glow_lichen` and
`minecraft:sculk_vein`. Compile once with `Multiface::load(&pack, &blocks)`.
Call `rules.place(world, id, at, random)` from the
[placement traversal](decoration.md) on a live
[DepositWorld](../../versions/java-26-4/src/deposits.rs).

## Sculk patches

Use `rules.patch(world, at, random)` for the generation step common to
the deep dark and ancient city sequences. The later overlays stay in the
placement graph. Ten independent cursors share all writes and one random
stream. Each starts with 32 charge and advances on alternate updates in
the 64 attempts. Movement prefers a reachable vein with substrate access.
Only conversion uses the broader world generation replacement tag.
The growth inhibitor box is 9 × 3 × 9 blocks. No server tick is simulated.

The [controlled probe](../../test/vanilla/SculkVectors.java) checks full
collision across the block registry. Six attachment faces alone would
incorrectly include honey, mud, soul sand and eight-layer snow. The probe
then runs sixteen streams each against a solid volume, empty space, ore,
stone floor, water, a vertical wall, a starting vein, solid sculk, irregular
caves and a broken ledge. Compare 160 return values, 86,591 writes,
34,310 ordered marks, draw counts and the next long for each stream.
These fixtures isolate one patch from surrounding decoration and do not
establish saved-world equality.

## Hanging vines

`Multiface::vine` uses the same precomputed attachment shapes at the
neighboring block. Require air, then check up, north, south, west and
east in order. The first support with a full opposite face supplies a
single attached vine. The operation skips down, consumes no draws and
adds no explicit mark. The unit test exercises all 64 combinations
of solid neighbors. [The composed comparison](neighborhood.md#adding-cave-vegetation-and-speleothems)
runs the complete placement chain on natural terrain.

## Placement order

- Begin only in air or water. Shuffle ceiling, optional floor and walls.
  The wall order before shuffling is north, east, south, west. Only
  sculk vein starts on the floor. Glow lichen can spread onto the floor.
- Check the configured support list in shuffled order. The first matching
  neighbor decides whether the face can be added. An occupied face fails
  this attempt. Other faces on existing growth of the same type survive.
- If the initial attempt fails, try adjacent positions in the same order.
  Each direction shuffles a fresh list excluding its opposite. Despite
  a configured search range of 20, the stock loop always computes its
  offset from the initial origin. Repeating a failed check at that
  position has no effect on the block or random stream. Rust coalesces
  the retries. An adjacent cell may already contain the same growth.
- A successful placement writes with flags 3, then explicitly marks the
  position for postprocessing. Draw one float even for the guaranteed
  sculk spread attempt. Glow lichen attempts to spread with probability
  0.5. Spread shuffles all six directions, skips parallel axes and
  occupied faces, and considers the same block, an adjacent block in
  the plane and a position around the outside corner in that order.
- Spread marks its target **before** the flags 2 write. Preserve duplicate
  marks when the same block gains another face. These features schedule
  no ticks and have no [generic postprocessing target](postprocess.md).
  All reads and writes fit within a one-chunk halo around the center.

Source water makes the output waterlogged. Flowing water can be replaced
by the initial placement and yields dry growth. Spread can use source
water, air or matching growth. A vein can also replace eligible non-fire
blocks with empty fluid or a water source. Its face cannot attach to
sculk, a catalyst or a moving piston. A sturdy face can obstruct the
path around a corner.

## Face support

[Support masks](../../versions/java-26-4/src/multiface/support.rs) use
the direction order down, up, north, south, west, east. Attachment
accepts a full support or collision face on the neighbor toward the
growth. The vein's corner obstruction check uses sturdiness alone.
These masks differ for the 398 leaf and chorus flower states. The test
checks all six directions on every one of the 37,840 states against
the stock empty block view. Moving block entities and gameplay updates
are outside the generation model.

## Stock comparison

[MultifaceVectors.java](../../test/vanilla/MultifaceVectors.java)
records ordered writes and marks, results, counted draws and the next
long. The [Rust replay](../../versions/java-26-4/src/multiface/tests/replay.rs)
checks every event. The 17 controlled scenes include source and flowing
water, full enclosures, occupied and partially covered faces, height
limits, wrapped corners and near and distant supports. Each scene
runs 32 streams per feature.

| Direct calls | Calls | True | Primary writes | Spread writes | Draws |
|---|---:|---:|---:|---:|---:|
| Glow lichen | 544 | 416 | 416 | 194 | 5,916 |
| Sculk vein | 544 | 416 | 416 | 313 | 8,296 |

The placement trial uses two 8 × 8 chunk squares at seed 12345.
Both implementations independently generate [carved terrain](terrain-probe.md)
without structures. A 3 × 3 neighborhood supplies biome selection,
the terrain supplies the initial ocean floor heightmap and the two
features share all live writes within each square. Centers run west
to east and then north to south. The table starts each square at the
given northwest chunk. A selected slot may place multiple blocks.

| Northwest | Feature | Slots | True | Primary writes | Spread writes | Draws |
|---|---|---:|---:|---:|---:|---:|
| (−4, −124) | Sculk vein | 64 | 10 | 16 | 16 | 43,598 |
| (−4, −124) | Glow lichen | 64 | 58 | 183 | 99 | 30,859 |
| (1008, 1008) | Glow lichen | 64 | 48 | 149 | 75 | 31,154 |

All 192 slots, 538 writes and 538 marks matched. The 190 spread writes
comprised 44 additional faces in place, 99 in the same plane and 47
around a corner. The trial isolates these two features. Additional
features or structure blocks can change their inputs in a full save.

## Reproduction

From the repository root use PowerShell 7, JDK 25, the
[pilot](testing.md) libraries and a
[prepared cache](version-data.md) with reports at
`test/runs/data-dev/26.4`. The local reference transcript SHA-256 was
`08e745682ed96976c00b5cde730c75fbc2c456e53e4993476758ac5b0822570d`.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/multiface-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/MultifaceVectors.java", "test/vanilla/SculkVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" MultifaceVectors multiface.txt
    if ($LASTEXITCODE) { throw "Stock multiface placement failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" SculkVectors sculk.txt
    if ($LASTEXITCODE) { throw "Stock sculk placement failed" }
    Get-FileHash multiface.txt,sculk.txt
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_SCULK_VECTORS = Join-Path $run.FullName sculk.txt
$env:CRABGEN_MULTIFACE_VECTORS = Join-Path $run.FullName multiface.txt
cargo test --release --locked -p crabgen-java-26-4 --lib -j 3 --message-format short -- multiface:: --include-ignored --nocapture
```
