# Vanilla 26.4 scalar noise

The [noise module](src/noise.rs) contains the improved Perlin lattice,
the vertically smeared variant used in blended terrain and normal noise
stacks. The 26.4 runtime calls the single lattice `PerlinNoise`. Sampling
uses double precision for the coordinate, octave frequency and offset.
Fractions narrow to float before the dot products and interpolation.
Layer amplitudes and the running total also use float precision.

For standard normal noise, construct `NoiseParameters` from the noise
definition and pass the stream for the complete namespaced key to
`NormalNoise::new`. Each occupied octave contributes two layers with
independently seeded permutations. Their order affects rounding. The
separate `legacy_nether` constructor follows the older sequential draw
order. `parity` accepts the game's older octave and amplitude inputs.

## Reproduce the comparisons

The ordinary [integration tests](tests/noise.rs) compare 600 raw float
values and 60 parent stream positions with the [26.4 transcript](tests/reference/noise-26.4.txt).
The [Java probe](tests/reference/NoiseVectors.java) takes five signed seeds,
twelve configurations and ten positions. They cover negative coordinates,
the pilot area, a wrap threshold and the world border. A row holds the
seed, sampler label, next parent long and the ten hexadecimal float bit
patterns. Run `cargo test -p crabgen-worldgen --locked` without Java to
replay the transcript.

The [stock probe](tests/reference/StockNoise.java) additionally reads all
65 built-in normal noise definitions directly from your local 26.4 game
JAR, including the nested Nether keys. It calls the game's own codec and
sampler for 128 points per key, with seed 12345. The optional
[stock test](tests/stock_noise.rs) compares all 8,320 raw float bit patterns.
It tests each sampler in isolation. It does not establish which sampler the
terrain router uses at a particular coordinate.

To reproduce both checks, use PowerShell 7, the pinned 26.4 JAR and JDK 25
described in the [random vector guide](README.md#evidence-and-reproduction).
Start in the repository root. Keep the stock probe output under the ignored
`test/runs` directory because it includes local game parameters.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$reference = (Resolve-Path crates/crabgen-worldgen/tests/reference).Path
$run = New-Item -ItemType Directory -Path "test/runs/rng-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $classpath = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    $actual = & "$env:JAVA_HOME/bin/java" -Xmx512m -cp $classpath "$reference/NoiseVectors.java"
    if ($LASTEXITCODE -ne 0) { throw "Noise probe failed" }
    $expected = Get-Content -LiteralPath "$reference/noise-26.4.txt"
    if (($actual -join "`n") -cne ($expected -join "`n")) { throw "Vector mismatch" }
    $game = "META-INF/versions/26.4/server-26.4.jar"
    $stock = & "$env:JAVA_HOME/bin/java" -Xmx512m -cp $classpath "$reference/StockNoise.java" $game
    if ($LASTEXITCODE -ne 0) { throw "Stock probe failed" }
    $stock | Set-Content -Encoding utf8 stock-noise.txt
} finally {
    Pop-Location
}
$env:CRABGEN_STOCK_NOISE = Join-Path $run.FullName stock-noise.txt
cargo test -p crabgen-worldgen --locked --test stock_noise -- --ignored
```

JDK 25 may report deprecation warnings for the legacy and smeared variants.
Only standard output supplies the comparison data.

## Blended terrain

`BlendedNoise` implements the `old_blended_noise` density function. For
the normal Overworld it takes a `minecraft:terrain` stream from the world's
xoroshiro positional key. Supply a legacy stream instead when the game uses
legacy random settings. Use the version's `BlendedParameters` and sample the
result at block coordinates. The two 16-layer stacks supply the endpoints.
The eight-layer stack chooses the mixing weight.

The [JVM probe](tests/reference/BlendedVectors.java) compares the game's
scalar and volume sampling paths on a 5 × 49 × 5 grid for each case. The
[Rust tests](tests/blended.rs) check the 15 grid checksums, 150 individual
float values and the next 15 random draws against the
[transcript](tests/reference/blended-26.4.txt). Each row starts with a seed,
profile and parent draw, then ten hexadecimal float bit patterns and a
rolling checksum. The checksum provides regression coverage. Individual
samples give stronger evidence of bitwise equality at their coordinates.

To reproduce these samples, run the following inside the `try` block
above after assigning `$classpath`. The probe initializes vanilla registries
locally. It writes its transcript separately from Java diagnostic output.

```powershell
& "$env:JAVA_HOME/bin/java" -Xmx1g -cp $classpath "$reference/BlendedVectors.java" blended.txt
if ($LASTEXITCODE -ne 0) { throw "Blended probe failed" }
$actual = Get-Content -LiteralPath blended.txt
$expected = Get-Content -LiteralPath "$reference/blended-26.4.txt"
if (($actual -join "`n") -cne ($expected -join "`n")) { throw "Blended mismatch" }
```
