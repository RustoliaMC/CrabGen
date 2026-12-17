# Normal Overworld aquifers in Java Edition 26.4

The [Rust implementation](../../crates/crabgen-worldgen/src/aquifer.rs) turns
final volume densities into prepared columns. A position is air, water,
lava or a placeholder for solid material. A separate flag marks a fluid
for postprocessing. This stage runs without server ticks. A solid result
does not yet identify a block state or imply a particular stone type.

## Sampling contract

Build a [volume sampler](density-26.4.md) from the pinned Overworld data.
Use the same seed for `Aquifer::new` and the router. The constructor takes
X and Z chunk coordinates. For each absolute block position, pass
`sampler.density(at)` into `aquifer.sample(at, density)`. A chunk spans
16 × 384 × 16 positions, including Y from −64 through 319. Reject invalid
coordinates and non-finite density. Reuse the same aquifer for the chunk.

Each worker owns its caches. A chunk may sample preliminary surface heights
outside its boundaries. Those reads depend only on the seed, position and
density graph, so the worker does not wait for neighboring chunk writes.
The [level logic](../../crates/crabgen-worldgen/src/aquifer/level.rs) uses the
six fields in the `aquifers` section of the normal Overworld settings.

| Input | Use |
| --- | --- |
| Surface level | Floor the preliminary surface height on a four-block grid. The separately upscaled chunk surface estimate belongs to a later pass. |
| Exclusion | Positive values suppress local fluid levels using erosion and depth. |
| Floodedness | Choose global fluid, a local reservoir or a dry cell. |
| Spread | Offset local levels in multiples of three on a 16 × 40 × 16 grid. |
| Lava | Test deep local reservoirs on a 64 × 40 × 64 grid. |
| Barrier | Adjust pressure where neighboring reservoir levels differ. |

The normal Overworld fluid picker places lava below −54 and uses a water
level of 63 elsewhere. Levels are exclusive. Positive density produces a
solid. For nonpositive density a pressure barrier can still produce a solid.
The positional key `minecraft:aquifer` supplies one jittered center per
16 × 12 × 16 cell. Each chunk keeps 315 center records and a bounded
27 × 19 cache of surface heights. Twelve neighboring centers compete by
squared distance. Equal distances favor the later center in X, Y, Z loop
order. The nearest three affect pressure and a fourth can affect the
update flag. The flag is retained only on fluid positions.

## Where the probe stops

The stock 26.4 `NoiseBasedChunkGenerator.buildTerrain` creates a
`NoiseChunk`, builds a carving mask and passes both to
`ChunkTerrainBuilder.fillChunk`. The [Java probe](../../test/vanilla/AquiferVectors.java)
calls the generator's private `createNoiseChunk` factory with an empty
context. Reflection reads the density buffer used by that object.
The probe consumes each mutable `prepareColumn` result before moving to
the next column. It supplies a fixed biome to satisfy the constructor.
This stage does not consult the biome source.

Each input row contains a signed seed and two chunk coordinates X and Z.
Blank lines and comments beginning with `#` are ignored. Each output row
contains the seed, block X, Y, Z, raw binary32 density in hexadecimal,
substance and a 0 or 1 update flag. The order runs X outermost, Z next,
then Y ascending. Files use UTF-8 and output rows use LF. Supply a new
output path on each run. Optional `--compare` appends three fields for the
uncached scalar density, the single-column substance and its update flag.
The scalar comparison is much slower.

## Evidence and reproduction

Follow [the eight-chunk volume check](density-26.4.md#volume-checks) first.
Keep that PowerShell session and the pinned [data cache](version-data.md).
The following commands add adjacent chunks around the origin and verify
both the output file and the Rust implementation.

```powershell
Push-Location $run.FullName
try {
    $chunks = foreach ($seed in 12345, 0, -1, 42, -43219876, 987654321) {
        foreach ($x in -2..1) {
            foreach ($z in -1..0) { "$seed $x $z" }
        }
    }
    $chunks | Set-Content -Encoding utf8NoBOM boundary.txt
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $volume boundary.txt boundary-out.txt
    if ($LASTEXITCODE -ne 0) { throw 'Aquifer probe failed' }
    $hash = (Get-FileHash -Algorithm SHA256 boundary-out.txt).Hash
    if ($hash -ne '8d32c05958b5d16063f54516057b291ef32debab2d222fb1cc7a7f0b48956e58') {
        throw "Unexpected aquifer transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_VOLUME = Join-Path $run.FullName boundary-out.txt
cargo test --locked --release -p crabgen-java-26-4 --test volume -- --ignored --nocapture
cargo test --locked --release -p crabgen-worldgen --lib aquifer -- --include-ignored
```

The [Rust comparison](../../versions/java-26-4/tests/volume.rs) matched
every density bit pattern, substance and flag in both sets on Windows
x86-64 in release mode. Three chunks occur in both sets, giving 53 distinct
seed and chunk combinations and 5,210,112 distinct block positions.

| Set | Blocks | Air | Solid | Water | Lava | Updates | Solids at nonpositive density |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Eight chunks | 786,432 | 517,153 | 247,064 | 22,111 | 104 | 120 | 272 |
| Boundary | 4,718,592 | 3,184,379 | 1,416,395 | 115,663 | 2,155 | 3,641 | 4,527 |

Every update observed here was for water. In the eight-chunk set, the
additional Java comparison found 66,066 scalar density differences,
zero sign changes and zero substance or update differences against
`getBaseColumn`. The volume calculation remains the reference for chunks.

The next stage needs the biome at the top of each column, local surface
gradients and the material rules. Eroded badlands extensions precede
column filling and frozen ocean extensions follow it. Material evaluation
walks down each column. It handles bedrock, ore veins, surface layers,
underground layers and the remaining solid material. A carving mask can
trigger new zero-density aquifer queries there. The results above exclude
those later decisions, structures, old terrain blending, decorations,
ticks and save serialization.
