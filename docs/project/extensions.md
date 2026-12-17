# Java 26.4 surface extensions

The [extension module](../../crates/crabgen-worldgen/src/extensions.rs) operates
on a single normal Overworld column. Construct one `Extensions` per world
using the same seed, router, cache and registry as the surface material
rules. All sampling uses absolute block X and Z. Column indices run from
0 at Y = −64 to 383 at Y = 319.

## Generation order

1. Read the biome one block above the highest non-air substance in the
   original noise column. Keep that biome for both decisions below.
2. In eroded badlands, apply `eroded_badlands` to the `Substance` column
   before filling materials. A pillar fills only contiguous air above the
   original column. Water above the first solid block prevents the fill,
   even if lava covers it.
3. Apply ordinary material rules, including the terracotta bands where
   selected. The lower surface cutoff is the floor of the preliminary
   surface sample at (X, 0, Z) plus `Surface::depth` minus eight.
4. In frozen ocean and deep frozen ocean, call `melts` and pass the result,
   cutoff and filled `StateId` column to `frozen_ocean`. The extension
   replaces eligible air and water with packed ice or snow blocks. Position
   determines the random stream. A skipped block must consume no draw.

The [temperature sampler](../../crates/crabgen-worldgen/src/extensions/temperature.rs)
uses fixed legacy simplex permutations for the biome's frozen modifier and
altitude adjustment. Its inputs are the biome's configured temperature and
modifier. At sea level a temperature above 0.1 reduces the iceberg relief by
two blocks. The deep variant always meets this condition. Above Y = 80,
`Temperature::at` also applies the altitude adjustment used in snow checks.

## Scope of verification

[ExtensionVectors.java](../../test/vanilla/ExtensionVectors.java) calls the
stock 26.4 extension methods on deterministic synthetic columns, without
launching a server. The [Rust tests](../../crates/crabgen-worldgen/src/extensions/tests.rs)
reconstruct the same inputs and compare every output cell. The probe uses
2,048 coordinates per seed for 0, 12345, −1 and both signed 64-bit extremes,
including negative positions and coordinates near the world bounds.

| Compared with Java | Samples | Differences |
|---|---:|---:|
| Badlands column cells | 3,932,160 | 0 |
| Frozen ocean column cells | 3,932,160 | 0 |
| Raw frozen temperature noise bits | 10,240 | 0 |
| Melt decisions at sea level | 10,240 | 0 |
| Snow temperature decisions at sampled heights | 10,240 | 0 |

The probe exercised 2,731 raised badlands columns, 1,626 containing packed
ice and 81 containing snow blocks. Debug and release builds matched. These
are isolated checks with supplied biome and surface inputs. Full chunk
verification still needs biome selection, material integration, protection
of carved cells during ice placement and separately placed iceberg features.

## Reproduce

Prepare the [verified cache with reports](version-data.md) and use the
pinned server bundle with JDK 25. Run from the repository root in
PowerShell 7. Keep extracted content and probe output in ignored
`test/runs`. The helper writes to a new file and the Rust test reads
the path from `CRABGEN_EXTENSIONS`.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$sha256 = '1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d'
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA256).Hash -ne $sha256) {
    throw 'Expected the pinned vanilla Java Edition 26.4 server'
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$probe = (Resolve-Path test/vanilla/ExtensionVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/extensions-dev/$(New-Guid)"
$env:CRABGEN_EXTENSIONS = Join-Path $run.FullName 'extensions.txt'
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw 'JAR extraction failed' }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $probe $env:CRABGEN_EXTENSIONS
    if ($LASTEXITCODE -ne 0) { throw 'Extension probe failed' }
} finally {
    Pop-Location
}
cargo test --locked -p crabgen-worldgen --lib extensions -- --include-ignored
cargo test --locked --release -p crabgen-worldgen --lib extensions -- --include-ignored
```

OpenJDK 25.0.1 produced 10,245 LF-terminated lines including five seed
headers, with SHA-256
`31426720b28e5a2e3d90b1157b646958d4b32186d306c0ec81c08d8703d8d8d5`.
