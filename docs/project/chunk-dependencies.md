# Java Edition 26.4 chunk dependencies

A direct request for one fresh `FULL` chunk reached 529 saved chunks.
A single `forceload add` reached 729. The difference matters for
[offline generation](generation-pipeline.md), profiling and resuming work
next to completed chunks.

## Fresh requests

Distances below are Chebyshev distances in chunks, the maximum of
absolute X and Z offsets. The direct request calls
`ServerLevel.getChunk(x, z, ChunkStatus.FULL, true)` on an unticked test
level. Forced loading uses a dedicated vanilla server. In 26.4 the
forced ticket requests entity ticking at level 31. Its block-ticking
neighbors have level 32 and the next ring has level 33. All three levels
require full chunks. Freezing gameplay leaves these dependencies intact.

| Last saved status | Direct radius | Direct count | Forced radius | Forced count |
| --- | ---: | ---: | ---: | ---: |
| `full` | 0 | 1 | 0–2 | 25 |
| `initialize_light` | 1 | 8 | 3 | 24 |
| `terrain` | 2 | 16 | 4 | 32 |
| `noise_biomes` | 3 | 24 | 5 | 40 |
| `structure_starts` | 4–11 | 480 | 6–13 | 608 |

For an axis-aligned rectangle of W by H fresh full targets, the direct
footprint at distance d is (W + 2d) × (H + 2d). Deduplicate overlapping
dependencies. The strongest requested status wins at each position.
For nonrectangular selections, use the union of the squares around the
selected chunks. Record the area separately from its support. The
[Nether trials](nether-features.md#neighbor-order-and-overlap) forced
8 by 8 chunks in a single batch. Each saved 1,156 chunks, with 144
full chunks and 196 centers that reached features.

## Scheduling

The [status probe](../../test/vanilla/ChunkStatusVectors.java) reads the
stock `ChunkPyramid` and `ChunkLevel` tables. Java Flight Recorder (JFR)
provides independent evidence of the stages executed. The following are
counts of generation events per status. Multiple statuses on one chunk
produce separate events.

| Stages | Direct radius | Direct events per stage | Forced radius | Forced events per stage |
| --- | ---: | ---: | ---: | ---: |
| Structure starts | 11 | 529 | 13 | 729 |
| Structure references, noise biomes | 3 | 49 | 5 | 121 |
| Biomes, terrain | 2 | 25 | 4 | 81 |
| Features, initialize light | 1 | 9 | 3 | 49 |
| Light, spawn, full | 0 | 1 | 2 | 25 |

The direct runs recorded 698 events each. A single forced Nether target
recorded 1,306. These counts exclude the initial empty chunk lookup and
Overworld spawn preparation outside the trial area.

- Structure references need starts within eight chunks. Zoomed biomes
  need a one-chunk ring of noise biomes. Together those dependencies
  require starts through distance eleven.
- Terrain may write only its center. Features can write one chunk away.
  Light requires initialized neighbors. Spawn also needs neighboring
  features. The target and its four live heightmaps must reflect all
  nearby writes before the final save.
- A fresh `ChunkGenerationTask` schedules one layer at a time, with X
  in the outer loop and Z in the inner loop. A single forced target
  first recorded a 3 by 3 feature square in that order. Several
  overlapping full tasks can interleave even with gameplay frozen.
  JFR records stage execution. It does not count every queued request,
  cache hit or cancellation.
- A fully saved chunk can follow the separate loading pyramid. Its
  outer dependency is initialized light at radius one. Missing or
  insufficiently advanced neighbors can require generation. Check the
  actual saved status of each neighbor before planning new work.

## Saved fields

The following observations come from three independent full requests on
seed 12345 with structures enabled, one per dimension. The Overworld
target is (1004, 1045), the Nether target is (−97, 5) and the End target
is (−120, −78). A snowy village, bastion and End city respectively
begin three chunks east of those targets. The control requests only
`TERRAIN` in a fresh 5 by 5 square per dimension, in increasing X then
increasing Z order. Both runs used Java 25 on Windows x86-64, two active
processors and no gameplay ticks.

### Structure starts and noise biomes

For each earlier status the root has integer `DataVersion` (5136),
`xPos`, `yPos`, `zPos`, a namespaced `status`, and long `LastUpdate`
and `InhabitedTime` (both zero in these probes). It also has these fields.

- `sections` is a list of compounds in ascending section Y. The Overworld
  has 24 starting at −4. The Nether and End have 16 starting at 0.
  Root `yPos` equals this minimum. Each section contains a signed byte
  `Y` and the `block_states` and `biomes` compounds. Their single string
  palettes are `minecraft:air` and `minecraft:plains` respectively, even
  in the Nether and End. They have no `data` arrays.
- Only the `noise_biomes` stage also includes a `noise_biomes` compound
  per section at these two stages. It has 64 quart cells in X, Z, Y
  order with X fastest. Store the palette in order of first use. Omit
  `data` for singleton palettes. Two entries used one packed long and
  three entries used two. Final block-resolution biomes come later.
- `structures` always contains the compounds `starts` and `References`.
  Keep starts owned here, including any later changes to piece flags.
  At `structure_starts`, references are empty even if a nearby structure
  crosses this chunk. At `noise_biomes`, include ordered references
  from all owners within eight chunks, including the local owner where
  its bounds intersect. The samples contained 33 starts across the
  outer rings and 8 in the noise-biome rings.
- `Heightmaps` is an empty compound. `PostProcessing` is a list of one
  empty list per section. `entities`, `block_entities`, `block_ticks`
  and `fluid_ticks` are empty lists. Use the end element type for empty
  lists. Light arrays and `isLightOn` are absent.

All 72 noise-biome and 1,440 start records matched their terrain-only
controls as decoded NBT, including structure payloads. These samples
cannot establish that a distant start will always stay unchanged when
one of its pieces places blocks closer to the target.

### Terrain and later neighbors

The terrain ring contains real block states, block-resolution biomes,
the pre-zoom noise palettes and six heightmaps of 37 longs apiece.
Keep the two generation snapshots and update the four live maps as
neighboring features write. Preserve marks, pending work, residents
and block entities at the chunk's actual stage. At initialized light
the pre-zoom palettes are absent. Neighbor sections can already contain
light arrays even without `isLightOn`. Unpromoted residents remain
inside the terrain record.

| Terrain ring | Changed chunks out of 16 | Changed blocks | Other changed fields |
| --- | ---: | ---: | --- |
| Overworld | 15 | 4,401 | Postprocessing in 9 chunks, live world surface in 1 |
| Nether | 13 | 533 | None |
| End | 0 | 0 | None |

The two generation heightmaps remained unchanged in all 48 terrain
neighbors. Replacing their current blocks with freshly generated
terrain would discard writes.

## Reproduce the direct comparison

Start at the repository root in PowerShell 7 with the [stock classpath](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Use a new output directory. The game test runtime saves both worlds on
shutdown. Each server also creates its own distant Overworld spawn area.

```powershell
$files = (Resolve-Path test/vanilla/TerrainVectors.java, test/vanilla/NetherFeatureVectors.java, test/vanilla/ChunkStatusVectors.java).Path
$config = (Resolve-Path test/vanilla/ChunkGeneration.jfc).Path
$trial = New-Item -ItemType Directory -Path "test/runs/dependencies-$(New-Guid)"
Push-Location $trial.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=2 -J-Xmx1g -cp $cp -d . @files
    if ($LASTEXITCODE -ne 0) { throw "Compilation failed" }
    $classes = '.' + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -Xmx2400m -XX:ActiveProcessorCount=2 "-XX:StartFlightRecording=settings=$config,filename=full.jfr,dumponexit=true" -cp $classes ChunkStatusVectors full
    if ($LASTEXITCODE -ne 0) { throw "Direct FULL failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx2400m -XX:ActiveProcessorCount=2 "-XX:StartFlightRecording=settings=$config,filename=terrain.jfr,dumponexit=true" -cp $classes ChunkStatusVectors terrain --terrain
    if ($LASTEXITCODE -ne 0) { throw "Terrain control failed" }
    & "$env:JAVA_HOME/bin/jfr" print --json --events minecraft.ChunkGeneration full.jfr > full.json
} finally {
    Pop-Location
}
```

Read each dimension under `full/probe/dimensions/minecraft` and compare
with `terrain/probe/dimensions/minecraft`. Limit each comparison to the
23 by 23 chunk square around the target. Sort the recorded events by
`startTime`. Use `level`, `chunkPosX`, `chunkPosZ` and `status` to group
them.

### Compare Rust early records

The [early record encoders](../../crates/crabgen-app/src/save/proto/early.rs) take a
dimension, position and prepared `structures` compound. Pass
`StructurePass::saved_starts` for Overworld start-only dependencies. It
finds the owner group by binary search and applies the same saved piece
changes as the complete tag. Pass `StructurePass::saved_tag` for
noise-biome dependencies so they also receive the surrounding references.
The Nether and End can supply the corresponding subsets of their prepared
starts. The noise-biome encoder also takes one array of 64 quart IDs per
section and a name lookup.

Keep the direct run's `$trial` variable and use the prepared data cache.
The [comparison](../../crates/crabgen-app/src/save/proto/early/tests/stock.rs) independently
generates the structures and biome cells, reads the stopped game's Anvil
files and checks each complete decoded NBT document. All 1,512 records
matched, including starts and ordered references.

```powershell
$env:CRABGEN_DIRECT_FULL = Join-Path $trial.FullName 'full/probe'
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --release --locked -p crabgen-app --lib -j2 -- save::proto::early:: --include-ignored --test-threads=2
```

## Record forced loads

Use the [controller prerequisites](testing.md#run-fresh-trials). Run
these commands only after accepting the Minecraft EULA. This example
requests a single Nether chunk and two independent Nether squares for
the [order replay](nether-features.md#replay-a-native-feature-sequence).
Each invocation uses a fresh directory. The launcher version check also
starts a JVM. Use the dedicated server's file under `01-frozen`.

```powershell
$controller = (Resolve-Path test/vanilla/vanilla.py).Path
$config = (Resolve-Path test/vanilla/ChunkGeneration.jfc).Path
$recordings = New-Item -ItemType Directory -Path "test/runs/recordings-$(New-Guid)"
$previous = $env:JDK_JAVA_OPTIONS
try {
    foreach ($case in @(@('single', 16, 8, 8), @('bastion', 128, -1536, 96), @('origin', 128, 0, 0))) {
        $folder = New-Item -ItemType Directory -Path (Join-Path $recordings.FullName $case[0])
        Push-Location $folder.FullName
        try {
            $env:JDK_JAVA_OPTIONS = "-XX:ActiveProcessorCount=2 -XX:StartFlightRecording=settings=$config,filename=events.jfr,dumponexit=true"
            python $controller --out nether --seed 12345 --dimension nether --side $case[1] --center $case[2] $case[3] --modes frozen --processors 2 --accept-eula
            if ($LASTEXITCODE -ne 0) { throw "Vanilla recording failed" }
        } finally {
            Pop-Location
        }
    }
} finally {
    $env:JDK_JAVA_OPTIONS = $previous
}
$bastion = Join-Path $recordings.FullName 'bastion/nether/01-frozen/events.jfr'
$origin = Join-Path $recordings.FullName 'origin/nether/01-frozen/events.jfr'
```

## Direct save comparison

The native [planner](../../crates/crabgen-app/src/decorated/footprint.rs) expands the target
row masks by one chunk per step. It emits the strongest required stage for
each neighbor once. Only the targets and the first ring place features.
Run the following with a new output directory and the direct probe above.

```powershell
crabgen create test/runs/decorated-dev/cli-15-single 16 16072 16728 --seed 12345 --spawn 16072 74 16728 --nether 16 -1544 88 --end 16 -1912 -1240 --threads 2 --data test/runs/data-dev/26.4
python test/vanilla/check_dependencies.py test/runs/decorated-dev/cli-15-single "$($trial.FullName)/full/probe"
```

The [checker](../../test/vanilla/check_dependencies.py) requires exactly
529 terrain slots in each generated dimension. It checks the expected
status and compares all stages plus entity and POI stores. Use `--exact`
to require complete agreement. The probe can contain unrelated spawn
records elsewhere. Its generation settings must match.

For seed 12345 on Windows, all three dimensions had the expected footprint.
All 1,512 early records matched. The 75 later records had **zero block or
biome differences**, including all 48 chunks at the terrain stage that
could receive writes across their edges. All [85 light arrays](light.md#direct-requests-and-edges)
matched, as did the boundary sections. Differences remained in the
ordering of two Overworld block entity lists, the Nether target entity
list and two cows' attribute lists. The entries matched by position and
attribute ID except for entity UUIDs and a shulker's yaw. The comparison
includes list order and UUIDs. It does not compare raw
compression, allocation offsets or timestamps. Direct center parity for
three cases cannot predict the order of several overlapping tasks.

On the separate frozen Nether controls, the same sweep reduced block
differences from 580 to 15 across 64 origin targets and from 47 to five
across 64 bastion targets. The forced ticket prepares additional full
chunks and can interleave placement. See the [recorded ordering
experiments](nether-features.md#neighbor-order-and-overlap).

Two normal 512-block Overworld repetitions checked against the original
frozen references also had zero biome differences. With three native workers
the seed 12345 square centered at (16384, 16384) differed at 31,644 of
100,663,296 block cells, previously 46,810. Seed zero at the origin differed
at 226,762, previously 265,149. Both used `--spawn-at-center` and saved
1,024 full and 1,892 partial records. Compare the first trial against
`pilot/02-frozen/world` and the second against `zero-origin/01-frozen/world`
with the corresponding `--offline-plan`. These figures include variation
between vanilla runs as well as generator differences. Concurrent test
builds make the elapsed times unsuitable for a speed comparison.
