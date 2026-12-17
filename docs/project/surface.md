# Java 26.4 surface inputs and badlands bands

Create one [`Surface`](../../crates/crabgen-worldgen/src/surface.rs) per
Overworld from the same signed seed, [router](density-26.4.md), prepared
data and block registry. Workers can share it. Sampling uses absolute
block coordinates and does not modify shared random state.

## Column inputs

- `surface.depth(x, z)` returns a signed depth in blocks. Vanilla samples
  `minecraft:surface` at Y zero and widens the result to double. It scales
  that value by 2.75, adds 3, then adds one quarter of the first double
  drawn from the world positional factory at `[x, 0, z]`. The conversion
  to an integer truncates toward zero.
- `surface.secondary(x, z)` samples `minecraft:surface_secondary` at Y
  zero, returning the float widened to double.
- The minimum level for preliminary surface checks is the floor of
  `router.volume_sampler().surface([x, 0, z])`, plus the column depth,
  minus eight. Reuse the worker's volume sampler for this calculation.

## Terracotta

`surface.bandlands([x, y, z])` returns the registry state ID selected by
vanilla's `BandlandsRule`. The spelling follows the Java rule. Resolve
biome and terrain conditions before applying the result.

The `minecraft:clay_bands` stream builds 192 layers once per world.
Later stripes can overwrite earlier ones. The horizontal sample of
`minecraft:clay_bands_offset` shifts the table vertically by up to several
blocks. Multiply by four and round to the nearest integer, with ties
toward positive infinity. This matters for negative half-integers.

## Verification

The [ordinary tests](../../crates/crabgen-worldgen/src/surface/tests.rs)
check the unshifted color sequence for seven seeds plus rounding and
integer conversion. Run them without Java or a local data cache.

```powershell
cargo test --locked -p crabgen-worldgen --lib surface::tests
```

The [stock Java probe](../../test/vanilla/SurfaceVectors.java) creates
material contexts for eight full chunks. These cover two corners of the
[pilot](vanilla-26.4.md), the origin, negative coordinates, world edges
and both signed seed limits. For each column, it records surface depth,
the exact double bits of the secondary sample, minimum surface level and
the result of forcing the band rule at every Y from −64 through 319.
The test isolates that rule from the conditions selecting it.

On Windows x86-64 with JDK 25.0.1, all 2,048 columns agreed on the three
column inputs. All 786,432 band state IDs matched the Rust release build.
The full surface material sequence and terrain extensions such as eroded
badlands pillars require separate checks.

To reproduce, prepare the [26.4 cache](version-data.md#prepare-a-cache)
with reports. Run these commands in PowerShell 7 from the workspace root.
Leave the output in the ignored trial directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/SurfaceVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/surface-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe surface.txt
    if ($LASTEXITCODE -ne 0) { throw "Surface probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_SURFACE = Join-Path $run.FullName surface.txt
cargo test --locked -p crabgen-worldgen --release --lib surface::tests -- --include-ignored
```
