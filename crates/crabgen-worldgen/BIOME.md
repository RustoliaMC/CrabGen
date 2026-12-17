# Java 26.4 saved biome selection

[`BiomeZoom`](src/biome.rs) expands prepared quart biomes into the 4,096
biome IDs stored in a chunk section. All positions use X, Y, Z order. A
quart spans four blocks per axis.

## Preparing and reading the grid

1. Resolve the [climate](CLIMATE.md) grid before zooming. For fresh chunks,
   `NoiseBiomeChunk.fillSections` visits sections from bottom to top.
   `PalettedContainer.fromInitializer` then visits local quart X, Y, Z in
   ascending order with Z varying fastest. Preserve this traversal for
   climate ties. Store the resulting biome IDs.
2. Construct `BiomeZoom::new(world_seed)` once. Pass the signed seed directly.
   Java hashes its eight little-endian bytes with SHA-256 and reads the
   first eight digest bytes as a little-endian integer.
3. Call `zoom.section([chunk_x, section_y, chunk_z], read_quart)`. The callback
   reads absolute quart coordinates from a 6³ neighborhood around the
   section's 4³ samples. One quart of padding on each face requires access
   to the surrounding eight chunks. For new Overworld chunks,
   `NoiseBiomeChunk.getNoiseBiome` clamps the lookup Y to `-16..=79`.
   The original Y still drives jitter. The callback reads cached IDs and
   must avoid advancing the climate cursor.
4. Store the results in palette order, X fastest, then Z, then Y. For a
   single absolute block, `zoom.source([x, y, z])` gives the winning quart
   coordinate before the lookup Y clamp.

For an existing neighbor without a noise grid, 26.4's
`ChunkStatusTasks.makeNoiseBiomeResolver` can read the saved block biome at
four times each quart coordinate. The caller chooses that lookup policy.
The checks here cover fresh generation.

## Why saved sections need a separate test

`ChunkGenerator.createBiomes` uses `CachedChunkBiomeResolver`. Each block
shifts by minus two on all axes, then selects the closest of eight jittered
quart corners. The cached resolver sums squared distances X first, then Y,
then Z, retaining the first candidate on a tie. Direct
`BiomeManager.getBiome` sums in reverse order. With seed zero at block
`[172568, 52, 292]`, the saved section selects quart `[43142, 12, 73]`
while direct lookup selects `[43141, 13, 73]`.

[The stock JVM probe](tests/reference/BiomeVectors.java) assigns a distinct
synthetic biome to each of 216 quart positions. It fills real `ProtoChunk`
sections, checks every ID against the cached point lookup and records the
SHA-256 of the resulting 4,096 one-byte IDs in palette order. The
[fixture](tests/reference/Biome-26.4.txt) records seed, chunk X, section Y,
chunk Z and digest. [Rust tests](tests/biome.rs) check all 32,768 selections
in eight sections, including the rounding case above and an exact tie at
`[162633, 53, 25]` for seed zero.

```powershell
cargo test -p crabgen-worldgen --locked --test biome
```

To regenerate privately, run from the workspace root with PowerShell 7,
JDK 25 and the local 26.4 server bundle.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$reference = (Resolve-Path crates/crabgen-worldgen/tests/reference).Path
$run = New-Item -ItemType Directory -Path "test/runs/biome-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx1g -cp $cp "$reference/BiomeVectors.java" probe.txt
    if ($LASTEXITCODE -ne 0) { throw "Biome probe failed" }
    $expected = Get-Content -LiteralPath "$reference/Biome-26.4.txt"
    if (((Get-Content probe.txt) -join "`n") -cne ($expected -join "`n")) { throw "Vector mismatch" }
} finally {
    Pop-Location
}
```

## Pilot consistency

For the [512 × 512 pilot](../../docs/project/vanilla-26.4.md), the second
trial's 100,663,296 saved Overworld biome IDs grouped into 1,600,687
distinct source quarts. Every repeated selection of a quart agreed on
its biome across all 1,024 chunks. This checks the geometry. It cannot
establish that the climate sampler independently produces the correct
labels.

With the pilot available and the vanilla test Python dependencies
installed, run from the workspace root.

```powershell
$run = New-Item -ItemType Directory -Path "test/runs/biome-dev/$(New-Guid)"
$env:CRABGEN_PILOT_BIOMES = Join-Path $run.FullName 'biomes.bin'
@'
from pathlib import Path
import os, sys
sys.path.insert(0, "test/vanilla")
from compare import read, unpack
region = Path("test/runs/pilot/02-frozen/world/dimensions/minecraft/overworld/region")
ids = {}
with open(os.environ["CRABGEN_PILOT_BIOMES"], "xb") as out:
    for z in range(1008, 1040):
        for x in range(1008, 1040):
            chunk = read(region, x, z)
            assert chunk["status"] == "minecraft:full"
            assert (chunk["xPos"], chunk["zPos"]) == (x, z)
            sections = {int(s["Y"]): s for s in chunk["sections"]}
            for y in range(-4, 20):
                values = unpack(sections[y]["biomes"], 1, ids)
                assert len(ids) <= 256
                out.write(values.astype("uint8").tobytes())
'@ | python -
if ($LASTEXITCODE -ne 0) { throw "Pilot conversion failed" }
cargo test -p crabgen-worldgen --release --locked --test biome -- --include-ignored
```
