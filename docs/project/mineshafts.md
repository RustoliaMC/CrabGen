# Java Edition 26.4 mineshaft starts

[Mineshafts](../../versions/java-26-4/src/mineshaft.rs) selects normal
and mesa starts, builds their networks and produces ordered child NBT
before block placement. It requires the normal Overworld
[cache with reports](version-data.md).

## Provider API

Prepare `Mineshafts::overworld(&data, seed, &biomes, &placements)` using
the same inputs as [start selection](starts.md). Call
`in_chunk([cx, cz])` with absolute chunk coordinates. The result is
`None` for an unselected chunk or a failed biome check. A successful
result already contains the complete [generated start](pieces.md)
including the shifted bounding box and children. Collect it alongside
other structure families and pass the combined eight-chunk halo to
`pieces::structures` to create local starts and references.

The mineshaft set has its own entry point because its generation point
depends on the entire network. Share the seeded provider between workers.
Every query keeps its own random state and intermediate geometry.

## Layout and eligibility

1. Check the [placement](placement.md) grid and frequency. Read the
   two weighted entries and biome tags from the verified cache. The
   weighted retry stream is independent of the piece layout stream.
2. Start a legacy large-feature stream for this chunk. Consume one double
   before generating the room at local X and Z 2, Y 50. Build doorways
   in north, south, west and east order. Finish each recursive branch
   before continuing the current piece.
3. The [network builder](../../crates/crabgen-worldgen/src/mineshaft/network.rs)
   uses three-dimensional inclusive collision checks. It can shorten
   corridors one five-block section at a time. A side branch advances
   an extra depth level. A connection more than 80 blocks from the
   original room minimum on either horizontal axis is rejected. The
   greatest possible child depth is nine.
4. Both variants share the same unshifted layout. Clone the stream's
   final state separately for each attempted height adjustment. Normal
   shafts move below sea level with a ten-block margin. Mesa shafts
   move the network center to sea level or a random height through the
   first free surface Y at the center, inclusive. This uses the
   pre-structure terrain column. A center outside the supported horizontal
   world range returns a terrain error.
5. Check the unzoomed biome at the owning chunk's center X, minimum Z
   and Y 50 plus the vertical adjustment. Retry the other variant if
   the first biome check fails. Retain the successful network's shifted
   boxes, including the room entrance boxes.

[Child tags](../../crates/crabgen-worldgen/src/mineshaft/nbt.rs) preserve
piece order, the mine type, depth, orientation, corridor section counts,
rail and spider flags, two-floor crossings and the initial spawner flag.
An isolated room has an empty `Entrances` list with element type End.
Block excavation, supports, rails, chests, spawners and other
postprocessing remain outside this stage.

## Evidence

The [Java probe](../../test/vanilla/MineshaftVectors.java) calls the
stock placement check, `StructureSet.tryGenerateStartInChunk`,
`Structure.findValidGenerationPoint` and `StructureStart.createTag`.
The first two rows below include the eight-chunk borders of both 512 by
512 block pilots. Additional candidates come from a deterministic search
with regular placement and eligibility checks, plus a known isolated room.

| Sample | Normal | Mesa | Rejected | Children |
| --- | ---: | ---: | ---: | ---: |
| Seed 12345, chunks 1000 through 1047 on both axes | 11 | 0 | 0 | 1,479 |
| Seed 0, chunks −24 through 23 on both axes | 8 | 0 | 0 | 1,083 |
| Additional natural candidates | 1 | 16 | 8 | 2,152 |

The [Rust replay](../../versions/java-26-4/src/mineshaft/tests.rs)
matched all 44 decisions, generation points and complete pre-placement
NBT for all 36 starts, including all 4,714 children. The optional frozen
save comparison reproduced all 642 references across 2,048 target chunks
in serialized order. The two runs used Windows x86-64 and OpenJDK 25.0.1.

A separate comparison of the 2,562 pilot child compounds with frozen
server saves found 26 differences. The server had changed the corridor
`hps` spawner flag during placement in nine pieces for seed 12345 and
17 for seed 0. All other child fields matched. The JVM test above
compares the exact initial value without excluding that field.

## Running the tests

Ordinary tests do not require a local game installation.

```powershell
cargo test -p crabgen-java-26-4 --locked --lib mineshaft::tests
```

For the optional JVM replay, run from the repository root in PowerShell
7 with the local 26.4 server JAR, a prepared cache and JDK 25. Keep all
outputs under the ignored trial directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/MineshaftVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/mineshafts-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe mines.nbt
    if ($LASTEXITCODE -ne 0) { throw "Mineshaft probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_MINESHAFTS = Join-Path $run.FullName mines.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib mineshaft::tests::stock_mineshafts -- --include-ignored
```

For the separate reference test, retain the `$run` directory and
`CRABGEN_DATA` from above. Use the completed, stopped
[frozen pilot worlds](vanilla-26.4.md) and the Python environment from
the [testing guide](testing.md). The following export reads the target
chunks and creates a new local file.

```powershell
$env:CRABGEN_MINE_REFERENCES = Join-Path $run.FullName references.txt
@'
from pathlib import Path
import os
import sys

sys.path.insert(0, "test/vanilla")
from compare import read

trials = [(12345, 1008, "pilot/02-frozen"), (0, -16, "zero-origin/01-frozen")]
with Path(os.environ["CRABGEN_MINE_REFERENCES"]).open("x", encoding="utf8") as out:
    for seed, low, trial in trials:
        folder = Path("test/runs") / trial / "world/dimensions/minecraft/overworld/region"
        for x in range(low, low + 32):
            for z in range(low, low + 32):
                chunk = read(folder, x, z)
                refs = chunk["structures"]["References"]
                assert "minecraft:mineshaft_mesa" not in refs
                links = refs.get("minecraft:mineshaft", [])
                print(seed, x, z, *map(int, links), file=out)
'@ | .venv/Scripts/python.exe -
if ($LASTEXITCODE -ne 0) { throw "Pilot reference extraction failed" }
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib mineshaft::tests::frozen_references -- --include-ignored
```
