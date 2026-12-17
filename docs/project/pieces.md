# Structure pieces and references for Java Edition 26.4

[Pieces](../../versions/java-26-4/src/pieces.rs) generates pre-placement
geometry and structure NBT for the eight sets supported by
[start selection](starts.md). This is an intermediate stage. Later block
placement can move pieces, populate containers and update saved fields.

The [shared reference primitives](../../crates/crabgen-worldgen/src/placement.rs)
test the horizontal intersection, limit owners to the eight-chunk halo,
deduplicate and reproduce Java's per-type long set order. The 26.4
provider still owns the start and reference NBT. Grouping by structure
key does not establish the traversal order between structure types.

## Provider API

Build `Pieces::overworld(&data, &registry, seed)` once for a world with
the same cache, block registry and seed used for generation. The provider
validates 71 [templates](templates.md) for igloos, ships and underwater
ruins and retains only their dimensions. It also loads the warm and cold
ruin probabilities. Workers can share this immutable provider.

1. Call `generate(&start)` for each result of `Starts::in_chunk`. Use
   absolute chunk coordinates throughout. The generation point identifies
   its owning chunk. Its Y was used for biome eligibility.
2. Keep each `Generated` until all dependent targets are complete. Its
   `chunk()` owns the start, `structure()` names the registry key and
   `bounds()` gives the inclusive union of the ordered `children()` boxes.
   `tag()` returns the complete start compound in its initial state.
3. Wait for the target and its eight-chunk square halo. Call
   `pieces::structures([cx, cz], &neighboring)` with the starts from this
   world. Input order can vary. A missing neighbor cannot be distinguished
   from one with no starts. At selection edges include starts from the
   surrounding dependency area.

The resulting compound has `starts` and `References` fields. The former
contains local starts keyed by structure identifier. Each has `ChunkX`,
`ChunkZ`, `references` and an ordered `Children` list. The lowercase
counter starts at zero and tracks exploration. The capitalized field
contains arrays of packed source chunk positions for structures that
overlap the target. A local start can have no self-reference.

## Layout decisions

Each structure gets a fresh legacy large-feature stream for its seed and
owning chunk. Placement draws and earlier failed choices cannot advance
that stream. The child tags retain exact NBT types, including byte flags,
integer boxes and single-precision ruin integrity.

| Structure | Initial layout |
| --- | --- |
| Buried treasure | A point at local X and Z 9, Y 90 |
| Desert pyramid | 21 × 15 × 21 at Y 64, four unset chest flags |
| Jungle pyramid | 12 × 10 × 15 at Y 64, unset trap and chest flags |
| Swamp hut | 7 × 7 × 9 at Y 64, witch and cat flags unset |
| Igloo | One rotation for the stack, optional laboratory and ladder pieces, then the top |
| Shipwreck | A rotated template from 20 ocean or 11 beached choices |
| Ocean monument | A single 58 × 23 × 58 building starting at chunk minimum minus 29 on X and Z, Y 39. Interior rooms are reconstructed during placement. |
| Ocean ruin | Warm template or cold brick, cracked and mossy overlays, with possible satellites around large ruins |

[Scattered pieces](../../crates/crabgen-worldgen/src/scattered/layout.rs) retain
their original width, height and depth when their bounding boxes turn.
[Ocean ruin clusters](../../crates/crabgen-worldgen/src/ocean_ruin.rs)
draw all eight candidate positions before choosing four through eight
attempts without replacement. Each candidate gets a rotation before the
overlap check against the main footprint. Only accepted candidates draw
a template.

[Reference collection](../../versions/java-26-4/src/pieces/references.rs)
checks the start box against the target's inclusive X and Z ranges.
Within eight chunks on both axes, it reproduces vanilla's X-major scan,
then the long-set iteration order used by the chunk serializer. A packed
position has signed X in the low 32 bits and signed Z in the high 32.
Zero comes first if present. This distinction matters for a later pass
that revisits overlapping starts.

## JVM comparison

[PieceVectors.java](../../test/vanilla/PieceVectors.java) reads the stock
[coverage probe](../../test/vanilla/StartVectors.java) results and runs
the selected starts through the stock structure set again. Separate
controlled trials call the nine non-monument generators across a six-by-six
grid. Those trials bypass set selection and accept all biomes, retaining
terrain gates and the stock random streams. This deliberately produces
overlapping starts for reference tests.

For each group the probe uses actual `ProtoChunk` objects. A level proxy
supplies those chunks to `ChunkGenerator.createReferences`. The probe
uses the game's own `StructureStart.createTag` and invokes
`SerializableChunkData.packStructureData` reflectively for the target
compound. The [Rust replay](../../versions/java-26-4/src/pieces/tests/vectors.rs)
checks every field, piece order, start bounds, target compound and
reference array after reversing input order.

| Seed | Trial | Starts | Children | Target chunks | Packed references |
| --- | --- | ---: | ---: | ---: | ---: |
| 12345 | Selected | 17 | 69 | 425 | 83 |
| 0 | Selected | 3 | 3 | 75 | 8 |
| 12345 | Controlled | 252 | 634 | 100 | 686 |
| 0 | Controlled | 272 | 682 | 100 | 733 |

All rows matched on Windows x86-64 with OpenJDK 25.0.1. A separate
artificial 289-source halo matched the stock reference array through
collisions and resizes. Comparisons concern the supplied groups of starts
before postprocessing. Other structure families, actual structure blocks,
loot contents, entities and post-placement NBT are outside this check.

Ordinary tests use small synthetic inputs.

```powershell
cargo test --locked -p crabgen-java-26-4 --lib pieces::tests
```

For full replay, prepare the [local cache with reports](version-data.md).
From the repository root in PowerShell 7, use JDK 25 and the local 26.4
server JAR. Both probes require new output files. Keep their results
under the ignored trial directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$starts = (Resolve-Path test/vanilla/StartVectors.java).Path
$probe = (Resolve-Path test/vanilla/PieceVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/pieces-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $starts starts.txt --coverage
    if ($LASTEXITCODE -ne 0) { throw "Structure start probe failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe starts.txt pieces.nbt
    if ($LASTEXITCODE -ne 0) { throw "Piece probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_PIECES = Join-Path $run.FullName pieces.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib pieces::tests -- --include-ignored
```
