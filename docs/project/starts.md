# Overworld structure starts in Java Edition 26.4

[Starts](../../versions/java-26-4/src/starts.rs) checks which structure
wins at a [placement candidate](placement.md) and returns the generation
point used for its final biome check. This module covers
eight sets with ten structure variants in the normal Overworld.

Ocean monument eligibility uses the [shared quart neighborhood and
building geometry](../../crates/crabgen-worldgen/src/monument.rs).
The [26.3 provider](selected-structures-26.3.md#ocean-monuments)
supplies its own biome tags and placement grid.

## Provider API

Build `Placements::overworld(&data)` and `Biomes::overworld(&data, seed)`
from the same [verified cache with reports](version-data.md). Then call
`Starts::overworld(&data, seed, &biomes, &placements)`. The resulting
read-only rules can be shared by workers. Every query uses local state.

`in_chunk([cx, cz])` accepts absolute chunk coordinates and returns
successful decisions in `SUPPORTED_SETS` order. Each `Start` has namespaced
`set` and `structure` identifiers and a `position` in absolute X, Y, Z
blocks. Piece origins may differ from this point.

| Structure set | Center height | Additional condition |
| --- | --- | --- |
| Buried treasures | Ocean floor | |
| Desert pyramids | World surface | All four corners at or above Y 63, offsets 21 × 21 |
| Igloos | World surface | |
| Jungle temples | World surface | All four corners at or above Y 63, offsets 12 × 15 |
| Ocean monuments | Ocean floor | All surrounding quarts carry the required biome tag |
| Ocean ruins | Ocean floor | Warm and cold variants have separate biome tags |
| Shipwrecks | Ocean floor or world surface | Beached variant uses world surface |
| Swamp huts | World surface | |

An empty result only describes these sets. The [piece generator](pieces.md)
computes pre-placement bounding boxes, references and structure NBT. Other
starts, [density influences](beardifier.md) and block placement are separate.

## Decision order

1. Apply each supported set's placement test to the exact query chunk.
2. Try a singleton directly. For multiple entries, seed a legacy
   `WorldgenRandom` with the large feature seed for this world and chunk.
   [Weighted choice](../../crates/crabgen-worldgen/src/starts/choice.rs)
   draws below the remaining total and walks entries in descriptor order.
   Remove a rejected entry, preserving the order of the others, and draw
   again. This stream is independent of each structure's generation stream.
3. Use the unzoomed noise biome at the chunk center, offset 8 on both
   axes. Search vertical quarts −17 through 79, covering the layer below
   minimum build height through the top of the Overworld. Reject an entry
   if the column never contains one of its allowed biomes. A climate cursor
   retains tie state across retries within a set.
4. For a temple, check surface heights at the chunk minimum and at each
   combination of full width and depth offsets. Some checks reach the next
   chunk. The current aquifer rejects samples outside the horizontal world
   limit, including any such corner beyond that limit.
5. For a monument, sample the unzoomed biomes in the closed box of
   radius 29 around local X and Z 9 at sea level. Floor each endpoint
   to a quart, then iterate Z, X and Y in increasing order. Every one of
   the 3,600 samples must be in `required_ocean_monument_surrounding`.
6. Compute the [center height](../../crates/crabgen-worldgen/src/starts.rs)
   from base density and aquifers without
   structures, carvers or material placement. World surface includes
   liquids. Ocean floor requires a solid. Both use the occupied block Y,
   falling back to −65 when empty. Convert the point to quart coordinates
   with floor division and check the unzoomed biome again.

## Vanilla evidence

[StartVectors.java](../../test/vanilla/StartVectors.java) loads stock
registries, biome tags and templates. It calls the game's placement and
`StructureSet.tryGenerateStartInChunk` methods for all applicable sets.
It uses fresh temporary level storage for template access. No server
process, game ticks or pre-generated structures are required.

Both 512 × 512 block samples include an eight-chunk border on every side
to cover the search radius used by `ChunkGenerator.createReferences`.
The chunk ranges below are inclusive on both axes.

| Seed | Chunks per axis | All candidates | All vanilla starts | Supported candidates | Supported starts |
| --- | --- | ---: | ---: | ---: | ---: |
| 12345 | 1000 through 1047 | 77 | 24 | 48 | 7 |
| 0 | −24 through 23 | 63 | 19 | 38 | 3 |

The probe matched the two frozen server saves across all 4,608 chunks by
chunk X and Z, start key and number of child pieces. The comparison used
`structures.starts` in the Overworld region files from
`pilot/02-frozen` and `zero-origin/01-frozen` with the
[vanilla comparison reader](../../test/vanilla/compare.py). This tests the
probe against actual saves. The separate [piece replay](pieces.md) checks
Rust child counts and NBT for the supported structure sets.

With `--coverage`, 14 additional positions contribute 15 supported
candidates and ten successes. They include warm ocean ruins, offshore
shipwrecks, swamp huts, both temples and four temple rejections with an
eligible center biome. [Rust replay](../../versions/java-26-4/src/starts/tests.rs)
matched all 101 supported candidates' center height pairs and decisions,
including all 20 accepted generation points, and found no unexpected
starts in 4,622 chunk queries. Eight synthetic five-entry sets with
unequal weights and deliberately failing entries also matched the game's
full retry sequences. These samples do not establish parity at every seed
or resolve possible climate ties across different worker schedules.

## Reproducing the checks

Ordinary tests run without game data.

```powershell
cargo test --locked -p crabgen-java-26-4 --lib starts::tests
```

For the full replay use a local vanilla 26.4 server JAR, a prepared cache
with reports and JDK 25. From the repository root in PowerShell 7, run
the following commands. The probe refuses to replace an existing output.
Keep trial files under the ignored `test/runs` tree.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/StartVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/starts-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe starts.txt --coverage
    if ($LASTEXITCODE -ne 0) { throw "Structure start probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_STARTS = Join-Path $run.FullName starts.txt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib starts::tests -- --include-ignored
```

Omit `--coverage` for just the original two squares. The ignored Rust test
requires coverage mode. Each placement row contains the seed, chunk X and
Z, set ID, winning ID or `-`, and piece count. Supported sets append
surface and floor heights. Supported winners also include the generation
point X, Y and Z. Coverage mode adds `order` rows with seed, chunk X and
Z, then the zero-based entry indices in retry order.
