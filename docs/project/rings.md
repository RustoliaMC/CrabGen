# Stronghold placement in Java Edition 26.4

[The ring locator](../../versions/java-26-4/src/placement/rings.rs) returns
the 128 normal Overworld stronghold candidate chunks in generation order.
Use it alongside the [random spread placements](placement.md). The locator
requires the climate report as well as the embedded data.

```rust
use crabgen_java_26_4::{biomes::Biomes, placement::Placements};

let placements = Placements::overworld(&data)?;
let biomes = Biomes::overworld(&data, seed)?;
let chunks = placements.strongholds().positions(seed, &biomes)?;
```

Here `data` is the verified `DataPack` with reports and `seed` is an `i64`.
Pass the same seed to both calls. Compute this list once per world and
share it with chunk workers. Each pair is an absolute X and Z chunk
coordinate. A candidate gives no guarantee about structure piece layout,
terrain influence or the contents of a saved start.

## Layout and search

A single legacy stream chooses the initial angle, radial offsets and
rotations between rings. It forks one search stream per position in
layout order. A candidate starts at an integer chunk coordinate, rounding
half-way cases toward the larger integer as in Java.

Search at block Y zero, centered on local block X and Z equal to eight.
The radius is 112 blocks on each axis. With a four-block stride and
inclusive endpoints this yields a 57 × 57 square. Visit X fastest inside
each row of Z. Use the raw climate resolver before biome zoom, with a new
tie cursor for each search. The preferred biome tag has 39 entries.

Reservoir sampling selects among matching positions. The first match
requires no random draw. With no match the original position survives.
A successful match can also land in the original chunk. The Rust locator
runs on the caller's thread with no additional worker pool.

## Reproduce the comparison

Prepare the [cache with reports](version-data.md#prepare-a-cache) and
follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Keep that PowerShell session. From the repository root, run

```powershell
$probe = (Resolve-Path test/vanilla/RingVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe rings.txt
    if ($LASTEXITCODE -ne 0) { throw 'Stronghold probe failed' }
    $hash = (Get-FileHash -LiteralPath rings.txt -Algorithm SHA256).Hash
    if ($hash -ne '5f766d6fb21f89f86602fdaf960e2ffdae8162a0137cdc35285d44bd05b38235') {
        throw "Unexpected stronghold transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_RINGS = Join-Path $run.FullName rings.txt
cargo test --locked --release -p crabgen-java-26-4 --lib placement::rings -- --include-ignored
```

[RingVectors.java](../../test/vanilla/RingVectors.java) calls the stock
`ChunkGeneratorStructureState.getRingPositionsFor` twice per seed. The
first run uses a fixed ocean biome. Ocean is eligible for the structure
set but absent from its relocation preference tag, so this control
exposes the pre-search coordinates. The second run uses the normal
Overworld multinoise preset with real biome tags.

Each space-separated line contains the seed, zero-based position index,
original chunk X and Z, then adjusted chunk X and Z. Output is UTF-8
with LF separators. The file must be new. Keep it under `test/runs`.

## Evidence

On Windows x86-64, [the optimized Rust comparison](../../versions/java-26-4/src/placement/rings/tests.rs)
matched all 640 original and 640 adjusted coordinates. OpenJDK 25.0.1
produced byte-identical transcripts with one and three active processors.

| Seed | Positions | Moved to another chunk |
| ---: | ---: | ---: |
| 12345 | 128 | 120 |
| 0 | 128 | 115 |
| −1 | 128 | 115 |
| −9223372036854775808 | 128 | 113 |
| 9223372036854775807 | 128 | 111 |

This verifies the sampled layout and relocation behavior. The trigonometric
calculations use the platform's double-precision sine and cosine. Rerun the
comparison on Linux x86-64 before extending the platform claim.
