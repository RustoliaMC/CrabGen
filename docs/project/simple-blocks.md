# Simple block placement in Java Edition 26.4

[SimpleBlocks](../../versions/java-26-4/src/simple_blocks.rs) handles all
62 `minecraft:simple_block` terminals in the normal Overworld. This includes
29 inline definitions found through the [nested feature graph](branches.md).
A single call can write both halves of a plant or several states of a
pale moss carpet.

## Integration

Construct `SimpleBlocks::load(&data, &blocks, &branches)` once for the
same verified cache, registry and graph. At the terminal callback,
check `simple.supports(leaf.id)` and call
`simple.place(world, leaf.id, at, random)`. Pass absolute block X, Y, Z
and the current counted feature stream.

Implement `SimpleWorld` on top of [OreWorld](ores.md). It adds two methods.

- `schedule_block_tick(at, state, delay)` records a normal-priority block
  update. The state ID identifies the current block's default state.
  Both closed eyeblossom entries request a delay of one game tick.
  Leave the update pending for Minecraft.
- `region_bool()` draws the next boolean from the decoration region's
  mutable random stream. Initialize this once with
  `region_random(seed, [chunk_x, chunk_z])` at the start of the pass.
  Keep the stream for the center chunk when writing across borders.

The caller supplies live reads, including void air outside build height.
Neighbor queries can reach one horizontal block, one block down or two
blocks up. Route writes and pending ticks to their owning chunks. On
failure, discard partially updated buffers and restore both streams if
retrying.

## Selection and survival

| Provider in the pinned graph | Terminals | Selection |
| --- | ---: | --- |
| Constant | 43 | Resolve a specific state, including the two tick requests |
| Weighted | 10 | Bounded integer draw over cumulative weights |
| Random block | 1 | Select a coral in declaration order, expanding the nested tag in place |
| Rotated random block | 4 | Select a wall coral and apply the configured horizontal facing |
| Randomized integer | 1 | Choose one to four sea pickles |
| Noise | 1 | Map the flower forest noise into a fixed palette |
| Dual noise | 1 | Select a meadow palette entry using two frequencies |
| Noise threshold | 1 | Choose a plains flower using noise, chance and a bounded draw |

The [state provider](../../versions/java-26-4/src/simple_blocks/provider.rs)
runs before survival checks. Each flower noise field uses a fixed legacy
seed of 2345. The meadow slow sampler narrows block coordinates to float
before multiplying by scale. Only the selected palette entry needs a
second slow sample. The omitted entries have no RNG or world effects.

[Survival checks](../../versions/java-26-4/src/simple_blocks/target.rs)
use state flags, block tags, fluid types and precise support faces.
A mushroom checks center support. A snow layer checks collision shape
and tag overrides. A sea pickle accepts partial top collision. Horizontal
support for wall coral and attachment for pale moss differ on leaves
and chorus flowers.

Two-block plants require air above or a replaceable block with matching
fluid. The lower half is written first. Small dripleaf copies waterlogging
from the destination at each write. For pale moss, the game writes the
base before choosing topper sides. It draws booleans on the region stream
in north, east, south, west order for eligible sides. When a new topper
is written, a second base write extends the matching sides.

## Reproduce the comparison

Use PowerShell 7, JDK 25 and the [cache with reports](version-data.md#prepare-a-cache).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and keep the session with `$run` and `$cp`. From the workspace root,
use a fresh output name under the ignored run folder.

```powershell
$graph = (Resolve-Path test/vanilla/BranchVectors.java).Path
$probe = (Resolve-Path test/vanilla/SimpleBlockVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -d . -cp $cp $graph $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes SimpleBlockVectors simple.txt
    if ($LASTEXITCODE -ne 0) { throw "Simple block probe failed" }
    $hash = (Get-FileHash -LiteralPath simple.txt -Algorithm SHA256).Hash
    if ($hash -ne '19e52837959750c9e3145e38b47693fe39c4d3fbfab587d53c09010b15efb1fd') {
        throw "Unexpected simple block transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_SIMPLE_BLOCKS = Join-Path $run.FullName simple.txt
cargo test --locked --release -p crabgen-java-26-4 --lib simple_blocks:: -- --include-ignored
```

[SimpleBlockVectors.java](../../test/vanilla/SimpleBlockVectors.java)
uses the original configured terminals collected by
[BranchVectors.java](../../test/vanilla/BranchVectors.java). It first
records support flags for all 37,840 stationary states in a uniform
view without block entities. The twelve bits record center support up
and down, sea pickle and snow survival, four horizontal sturdy faces
and the corresponding four attachment flags.

Each terminal gets 288 direct trials across 24 profiles with Y values
−64, −63, 64, 318 and 319. Both near-origin positions and distant
coordinates approaching the world border are represented. The probe
records the exact feature seed and position on each `attempt` row.
The region stream uses world seed 42 and the chunk containing each
origin. Each trial resets the mutable overlay. No game ticks run.

On Windows x86-64 with OpenJDK 25.0.1, the
[Rust replay](../../versions/java-26-4/src/simple_blocks/tests.rs) matched
all support flags and all 17,856 attempts. There were 9,058 successes,
9,824 ordered writes and 154 scheduled block tick requests. Each terminal
succeeded at least once. The replay checks each state ID, position and
delay, the return value, feature draw count and next signed long from
each stream. These controlled trials leave whole-world interactions,
chunk write policies and save serialization for separate validation.
