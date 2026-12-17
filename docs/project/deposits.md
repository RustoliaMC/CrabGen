# Disks and springs in Java Edition 26.4

[Deposits](../../versions/java-26-4/src/deposits.rs) handles the normal
Overworld's five configured disks and three fluid springs. They use live
block states and request postprocessing or pending fluid updates. The
offline engine records those requests without running gameplay ticks.

| Placed ID | Configured ID | Output |
| --- | --- | --- |
| `disk_clay` | `disk_clay` | Clay, including replacements of existing clay |
| `disk_grass` | `disk_grass` | Grass or dirt depending on the block above |
| `disk_gravel` | `disk_gravel` | Gravel |
| `disk_sand` | `disk_sand` | Sand or sandstone depending on the block below |
| `ice_patch` | `ice_patch` | Packed ice |
| `spring_lava` | `spring_lava_overworld` | Lava on ordinary terrain |
| `spring_lava_frozen` | `spring_lava_frozen` | Lava on frozen terrain |
| `spring_water` | `spring_water` | Water on either terrain |

The table omits the `minecraft:` namespace for readability. The API
expects namespaced IDs. The separate `rooted_sulfur_spring` entry uses
a root system and nested features outside this module.

## Integration

Load `Deposits::load(&data, &blocks)` and
`Modifiers::with_blocks(&data, &blocks)` once using the same verified
[cache and block registry](version-data.md). Check the configured ID
returned by `modifiers.configured_id(entry.id)` with `deposits.supports(id)`.
Call `deposits.place(world, id, at, random)` from the
[modifier traversal](decoration.md#traversing-placement-modifiers)
callback, passing the same mutable world and the same counted stream.

Implement `DepositWorld` on top of [`OreWorld`](ores.md), which supplies
the block writer and live placement reads. The additional callbacks are
`mark_postprocessing(at)` for a block position and
`schedule_fluid_tick(at, fluid, delay)` for a water or lava update.
All coordinates are absolute block X, Y, Z. The caller must route each
request to the owning chunk, including across negative chunk borders.
Store these effects in the same pending neighborhood as the block writes.
Abort on the first error and discard or roll back the affected buffer
before retrying.

## Ordering and data dependencies

The [configuration loader](../../versions/java-26-4/src/deposits/config.rs)
resolves matching block names and output states from the pinned data.
The block predicates use the [verified placement state flags](decoration.md#modifier-replay).

Each disk draws a uniform radius once. Its circular footprint extends
up to six blocks per horizontal axis. The scan varies X fastest, then Z,
visiting each column from the top down. The stock half-heights are one
or two blocks. Within a vertical run of matching states only the first
replacement requests postprocessing. It marks up to two consecutive
non-air blocks directly above it, stopping at the first air block.
A gap resets the run. Grass uses dirt beneath a solid or source-water
state. Sandstone requires the ordinary air block directly underneath.
Cave air also stops postprocessing, but does not trigger sandstone.

The three springs require valid blocks above and below the candidate.
The center may be air or a valid host. Exactly four of the horizontal
neighbors plus the floor must qualify as hosts, and exactly one must
be air. A successful attempt writes the source block, then requests a
normal-priority fluid tick with delay zero. The configured spring
consumes no additional random draws.

## Reproduce the comparison

Use PowerShell 7 with JDK 25 and the [cache with reports](version-data.md#prepare-a-cache).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and keep the session with `$run` and `$cp`. From the workspace root,
use a fresh output name under the ignored run folder.

```powershell
$probe = (Resolve-Path test/vanilla/DepositVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe deposits.txt
    if ($LASTEXITCODE -ne 0) { throw "Deposit probe failed" }
    $hash = (Get-FileHash -LiteralPath deposits.txt -Algorithm SHA256).Hash
    if ($hash -ne '8380138c06ab10e26c47f75a924d6e12c36fcd4ceb2e62e6aeafba10f764c6e1') {
        throw "Unexpected deposit transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_DEPOSITS = Join-Path $run.FullName deposits.txt
cargo test --locked --release -p crabgen-java-26-4 --lib deposits:: -- --include-ignored
```

[DepositVectors.java](../../test/vanilla/DepositVectors.java) calls the
stock configured features and `FeaturePlacer` with a controlled live block
view. The [Rust replay](../../versions/java-26-4/src/deposits/tests.rs)
matched every ordered callback, return value, draw count and subsequent
signed long on Windows x86-64 with OpenJDK 25.0.1.

| Trial | Calls | True results | Writes | Marks | Tick requests |
| --- | ---: | ---: | ---: | ---: | ---: |
| Direct configured calls | 576 | 185 | 18,443 | 9,804 | 39 |
| Modifier chains | 256 | 147 | 5,631 | 2,979 | 249 |

Each direct call resets the overlay. The eight IDs run on nine material
profiles at Y −64, −63, −1, 0, 63, 64, 318 and 319. These include
mixed ground, wet mud, interrupted columns, stone and frozen cavities.
Each `attempt` line records ID, profile, seed and position.

The integrated checks use 32 chunks from (−16, 15) through (15, −16).
Each `chunk` line records the seed and coordinates. Each `slot` names
the placed feature and a compatible real biome. The controlled biome
alternates between that biome and the void biome. Columns have height
64, with pools and surface hosts above a layer of stone or packed ice
interrupted by air channels. The overlay persists across all eight
slots. All eight produced successful outcomes in both trial modes.

The transcript records `write` rows with position and state ID, `mark`
rows with position and `tick` rows with position, fluid ID and delay.
An `end` row records the return value, draw count and next long. These
are callback counts before any downstream deduplication. Final save
serialization and natural terrain interactions need separate comparisons.
