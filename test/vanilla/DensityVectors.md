# Density values from vanilla Java Edition 26.4

[DensityVectors.java](DensityVectors.java) samples the stock game's density
functions at explicit **block** coordinates. This is a development probe.
It runs the official classes locally without starting a server, loading a
save or running any ticks. Keep the extracted libraries and output under
the ignored `test/runs` directory.

## Reproduce the probe

Start in the repository root with PowerShell 7 and `JAVA_HOME` pointing to
JDK 25. The reference used OpenJDK 25.0.1 and an unmodified 26.4 server
bundle at `test/vanilla/vanilla26.4server.jar`. The commands verify its
SHA-256, make a fresh directory and run the helper in Java source-file mode.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$sha256 = '1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d'
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA256).Hash -ne $sha256) {
    throw 'Expected the pinned vanilla Java Edition 26.4 server'
}
$probe = (Resolve-Path test/vanilla/DensityVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/density-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw 'JAR extraction failed' }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    @(
        '12345 16128 -64 16128'
        '12345 16639 319 16639'
        '0 0 0 0'
        '-1 -1 89 99'
    ) | Set-Content -Encoding utf8NoBOM points.txt
    $extra = 'overworld/base_3d_noise', 'overworld/sloped_cheese', 'overworld/offset'
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $probe points.txt values.txt overworld @extra
    if ($LASTEXITCODE -ne 0) { throw 'Density probe failed' }
    Get-Content -LiteralPath values.txt
} finally {
    Pop-Location
}
```

The first output row for that command is

```text
12345 16128 -64 16128 bf0da471 3e37838e bdc6a303 bd17db48 3f8156e4 bec2fb2e 3d19872a 42600000 be4f9f06 418c9764 befaa470
```

The input and output paths are required. The optional third argument selects
a built-in noise settings key and defaults to `overworld`. Further arguments
select named density function keys in output order. An omitted namespace
defaults to `minecraft`. Input is UTF-8 without a byte-order mark. Each row
contains a signed 64-bit decimal seed and three signed 32-bit decimal
coordinates X, Y and Z separated by whitespace. Empty lines and lines whose
first non-space character is `#` are ignored. Group points by seed to reuse
the current random state.

The output path must be new. Each line repeats the four input numbers,
then stores raw IEEE 754 binary32 values as eight hexadecimal digits each.
Compare them to Rust's `f32::to_bits()` without decimal rounding.

| Columns | Values |
| --- | --- |
| 1–4 | Seed, block X, block Y, block Z |
| 5–10 | Temperature, vegetation (humidity), continents (continentalness), erosion, depth, ridges (weirdness) |
| 11–12 | Final density, chunk surface level |
| 13 onward | Optional named density functions |

Java may emit warnings about a bundled library. Read the data file only
after a zero exit status. A failed run can leave a partial output file.

## Reproduce the 512 × 512 pilot points

To sample every chunk in the seed 12345 test square, run the following
after the first example in the same PowerShell session with Python 3
available. This creates two points per chunk, one on the quart grid and
one at an arbitrary block. Z increases in the outer loop. Both X and Z
range from 16128 through 16639, and Y ranges from -64 through 319.
The resulting 2,048 rows use the default eight fields. The checksum
uses UTF-8 text with one LF after each row to compare across platforms.

```powershell
Push-Location $run.FullName
try {
    @'
import random
r = random.Random(12345)
with open("pilot.txt", "x", encoding="utf-8") as out:
    for z in range(32):
        for x in range(32):
            px, pz = 16128 + x * 16, 16128 + z * 16
            print(12345, px + 4 * r.randrange(4), 4 * r.randrange(-16, 80),
                  pz + 4 * r.randrange(4), file=out)
            print(12345, px + r.randrange(16), r.randrange(-64, 320),
                  pz + r.randrange(16), file=out)
'@ | python -
    if ($LASTEXITCODE -ne 0) { throw 'Point generation failed' }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $probe pilot.txt pilot-out.txt
    if ($LASTEXITCODE -ne 0) { throw 'Pilot probe failed' }
    $rows = Get-Content -LiteralPath pilot-out.txt
    if ($rows.Count -ne 2048) { throw 'Missing samples' }
    $bytes = [Text.Encoding]::UTF8.GetBytes(($rows -join "`n") + "`n")
    $actual = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
    $expected = '0D75C468CA9F0F13F4CD26DC22904F1D7511CC73BD201E0546B6F4176A1DF0A6'
    if ($actual -ne $expected) { throw "Unexpected pilot transcript $actual" }
} finally {
    Pop-Location
}
```

## Check scalar and volume upscaling

The [upscaling probe](../../crates/crabgen-worldgen/tests/reference/UpscaleVectors.java)
applies vanilla's linear upscaler to `overworld/base_3d_noise` for seed
12345. The [Rust test](../../crates/crabgen-worldgen/tests/upscale.rs)
compares the [90 reference values](../../crates/crabgen-worldgen/tests/reference/upscale-26.4.txt)
to its own upscaled blended noise. Each row gives block X, Y and Z followed
by three raw scalar float values and then three volume values as hexadecimal
bits. Each group uses the same grid order. The 4 × 8 × 4 and 16 × 1 × 16
grids are used in the normal Overworld. A third 3 × 7 × 11 grid checks
rounding when division does not give an exact binary fraction.

For each block, the probe also extracts the corresponding element of a
full 16 × 384 × 16 chunk buffer. Nine of the 45 scalar values differ
from their volume counterparts. Vanilla's volume path rounds the Y step
before multiplying by the row offset. With unit Y spacing that step
optimization applies to Z. Use `Grid::sample` for scalar probes and
`Grid::sample_in_volume` for contiguous 3D buffers.

To verify the transcript, run this after the first example in the same
PowerShell session. The Rust test runs independently without Java.

```powershell
$reference = (Resolve-Path crates/crabgen-worldgen/tests/reference).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp "$reference/UpscaleVectors.java" upscale.txt
    if ($LASTEXITCODE -ne 0) { throw 'Upscale probe failed' }
    $actual = Get-Content -LiteralPath upscale.txt
    $expected = Get-Content -LiteralPath "$reference/upscale-26.4.txt"
    if (($actual -join "`n") -cne ($expected -join "`n")) { throw 'Upscale mismatch' }
} finally {
    Pop-Location
}
cargo test --locked -p crabgen-worldgen --test upscale
```

## Scope of the evidence

The helper loads the built-in registries and uses
`RandomState.createForTesting` with `sampleBlockValueUncached`. At every
point divisible by four in all three axes it independently checks the
six quantized climate inputs against the game's climate sampler at the
corresponding quart coordinates. Other positions are scalar block samples.

The empty context omits structure effects and blending with old chunks.
Final density alone cannot establish the saved block, fluid, biome or
heightmap at that position. Use the [black-box reference runner](../../docs/project/testing.md)
for end-to-end save comparisons.
