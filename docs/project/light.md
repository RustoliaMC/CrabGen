# Java 26.4 lighting

[The light worker](../../versions/java-26-4/src/light.rs) computes initial
skylight and block light from the final decorated block states for a fresh
save. It matches the tested stock 26.4 relights when both engines start with the same
states and no stored light. Some stopped pilot chunks retain different
skylight from their generation history. The worker does not replay
gameplay, queued shape updates or incremental light changes.

## Inputs and storage

1. Load `light::Rules::load(&pack, &registry)` once from a verified
   [cache with reports](version-data.md) and its block registry. Share the
   immutable rules among workers. The Rust implementation needs no extra
   Java-generated tables or server at runtime.
2. Call `rules.worker()` for each concurrent worker. Provide the 3×3
   neighborhood to `worker.compute(chunks)` as nine borrowed slices, X
   varying fastest from northwest through southeast. The center is slot
   four. Each slice contains 98,304 state IDs in X, Z, Y order, X fastest
   and Y increasing from −64 to 319. Finish all neighbor writes before
   lighting. The routine rejects missing cells and unknown state IDs.
3. Retain the center's 26 returned sections, Y = −5 through 20. Each
   `Section` has optional `sky` and `block` arrays for the `SkyLight`
   and `BlockLight` byte arrays in section NBT. Each array contains 2,048
   bytes. Position `x + 16*z + 256*y` uses local coordinates. The even
   position goes in the low nibble and the odd position in the high nibble.

At initial lighting a center section has storage when any non-air section
exists within one section on all three axes, including diagonals. Omit
unstored or entirely dark layers. A uniformly bright stored sky layer is
2,048 bytes of `0xff`. Skipped sections above the highest stored sky layer
have implicit direct sky. Only emit a boundary section at −5 or 20 if it
has light data. It contains its signed byte `Y` and the applicable light
fields without a block or biome palette. The worker does no file I/O and
does not set `isLightOn` or generation status.

## Direct requests and edges

For a [direct FULL request](chunk-dependencies.md), pass the nine
generation roles alongside the states to `overworld_at`, `nether_at` or
`end_at`. The convenience calls `compute`, `nether` and `end` remain
available for relighting a fully lit neighborhood.

| Role | Contributes occupied sections | Seeds light | Saves light |
| --- | --- | --- | --- |
| `Full` | Yes | Yes | Finished layers and `isLightOn` |
| `InitializeLight` | Yes | No | Spill layers without `isLightOn` |
| `Terrain` | No | No | None |

In the stock 26.4 server, `ThreadedLevelLightEngine.initializeLight`
registers occupied sections. A separate `lightChunk` task propagates
sources. A lamp in an initialized neighbor stays dark unless reached by
light from a target. That neighbor's sky source map still determines
which faces are eligible for the first sideways step. A direct sky
source can enter the adjoining column where the cell is below that
column's direct sky. Subsequent steps can reach open air above it.
Seeding level 15 throughout an initialized neighbor would add light to
the target and could even create an extra saved boundary section.

The [single-target save comparison](chunk-dependencies.md#direct-save-comparison)
for seed 12345 matched the stock server's 85 stored light arrays byte
for byte. Every omitted layer also agreed, including the absence of a
light-only Y = −1 section at the End target. The table counts arrays,
including those in the eight initialized neighbors taken together. The
16 terrain neighbors per dimension contained no light data.

| Dimension | Target sky | Target block | Neighbor sky | Neighbor block |
| --- | ---: | ---: | ---: | ---: |
| Overworld | 3 | 2 | 16 | 15 |
| Nether | 0 | 8 | 0 | 24 |
| End | 8 | 0 | 9 | 0 |

For the Rust Nether and End regressions, set `CRABGEN_DATA` to the
verified 26.4 cache and `CRABGEN_DIRECT_FULL` to the direct probe's
`full/probe` directory. Run
`cargo test --locked -p crabgen-app --lib decorated::secondary::tests -- --ignored --test-threads=1`.
These tests compare section coordinates and light arrays at each
coordinate. The three-dimension checker also reports remaining nonlight
differences in block entity order and resident data.

## Propagation

[State rules](../../versions/java-26-4/src/light/rules.rs) combine block
properties with the [heightmap tags](heightmaps.md). Dampening takes
values 0, 1 and 15. Emission takes values 0 through 15. Six directional
[face masks](../../versions/java-26-4/src/light/faces.rs) capture partial
geometry, including stairs, snow layers, piston heads and shelves.
Relevant boundaries fall on a sixteenth. Opposing faces use the same world
axes. Their union blocks light if all 256 pixels are covered. The worker
uses a precomputed table of these decisions.

Direct sky remains at level 15 down a column until a positive dampening
value or a closed face pair stops it. Propagation starts at the bottom
of each direct column and along exposed sides. The block pass starts at
each emitting state. Both passes process brighter levels first. Crossing
one open face into a traversable cell costs one level. A source can
therefore affect positions up to 14 horizontal steps away. One full
neighbor in each direction covers that distance.

The padded workspace has 50 × 418 × 50 cells. The reusable state and
intensity buffers together occupy 3,135,000 bytes, independent of world
size. Each pass uses temporary queues indexed by brightness. Each cell
can enter once as a source and once at a brighter level. These queues,
the caller's input chunks and the packed output are additional memory.
Only one light channel propagates at a time.

## Independent checks

[LightVectors.java](../../test/vanilla/LightVectors.java) has two modes.
With one output path, it records dampening, emission and the air flag as
three bytes per registry state followed by six 16×16 masks. The direction
order is down, up, north, south, west, east. Each row is a big-endian
16-bit word, with the first pixel at bit zero. The probe checks the union
rule against stock `Shapes.faceShapeOccludes` on every distinct opposing
pair. Rust matched all 37,840 states and 227,040 faces. The Java check
covered 4,216 ordered pairs.

With a stopped world and an output path, the probe reads only inline zlib
slots from the 34×34 area including a full one-chunk halo. The game codec
decodes the saved states into new in-memory chunks. The unmodified
`LevelLightEngine` receives the occupied sections and fresh light sources.
It computes both channels without reading saved light into the engine.
The binary stream covers the center 32×32 chunks in increasing row Z,
then X, then section Y from −5 through 20. Each sky layer then block layer
has a one-byte presence flag followed by 2,048 bytes only when present.

The [Rust checker](../../examples/check_light.rs) reads three rows of
stopped chunks at a time. With `--fresh` it requires identical arrays and
presence flags against the stock relight and reports saved differences
separately. Without `--fresh` any saved difference fails the check.

| Frozen pilot | Fresh sky arrays | Fresh block arrays | Rust vs stock relight | Sky differences vs stored data |
| --- | ---: | ---: | --- | --- |
| 02 | 3,917 | 3,631 | Exact | 679 nibbles in 23 sections of 16 chunks |
| 03 | 3,916 | 3,627 | Exact | 1,104 nibbles in 18 sections of 9 chunks |

Both fresh engines agreed on all 106,496 presence decisions and
61,812,736 stored light levels. The stopped saves also matched every
block-light level and all presence decisions. The remaining skylight
differences occur even with a clean stock relight of the same states.
These comparisons cannot identify the responsible update or timing.
Different seeds, unusual vertical gaps and edited worlds need separate
coverage.

## Reproduction

Use the two [frozen pilot worlds](testing.md), the cache and JDK 25.
Run from the repository root with PowerShell 7. Only use the local pinned
JAR. The probe does not start a server or open a world for writing.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$sha256 = '1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d'
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA256).Hash -ne $sha256) {
    throw 'Expected the pinned vanilla Java Edition 26.4 server'
}
$probe = (Resolve-Path test/vanilla/LightVectors.java).Path
$pilot = (Resolve-Path test/runs/pilot).Path
$run = New-Item -ItemType Directory -Path "test/runs/light-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw 'JAR extraction failed' }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe optics.bin
    if ($LASTEXITCODE -ne 0) { throw 'Optics probe failed' }
    foreach ($trial in '02', '03') {
        $world = Join-Path $pilot "$trial-frozen/world"
        & "$env:JAVA_HOME/bin/java" -Xmx3g -XX:ActiveProcessorCount=3 -cp $cp $probe $world "fresh$trial.bin"
        if ($LASTEXITCODE -ne 0) { throw 'Relight failed' }
    }
    Get-FileHash *.bin
} finally {
    Pop-Location
}
$env:CRABGEN_LIGHT_VECTORS = Join-Path $run.FullName optics.bin
cargo test --locked -p crabgen-java-26-4 --lib light::tests -- --include-ignored
foreach ($trial in '02', '03') {
    $world = Join-Path $pilot "$trial-frozen/world"
    $fresh = Join-Path $run.FullName "fresh$trial.bin"
    cargo run --release --locked -p crabgen --example check_light -- test/runs/data-dev/26.4 $world --fresh $fresh
    if ($LASTEXITCODE -ne 0) { throw 'Light comparison failed' }
}
```

The Windows x86-64 runs with OpenJDK 25.0.1 produced these SHA-256 hashes.
The relight hashes depend on the exact local stopped worlds.

| File | SHA-256 |
| --- | --- |
| `optics.bin` | `d5f016dfee70f316f230b76f328c3c8a0f5181e3594418028f422f63203fffa3` |
| `fresh02.bin` | `07883dbcd9d0149b2bdd8fcadd8ee90e7948da0f1f253966c1cd3845827239c7` |
| `fresh03.bin` | `5f23d7562488edac4e32a7c841f2b261a0f4bff5f1a59ce6ce36945ba575ca77` |

For the [synthetic tests](../../versions/java-26-4/src/light/tests.rs),
run `cargo test --locked -p crabgen-java-26-4 --lib light::tests` without
the opt-in flag. They exercise diagonal neighbors, attenuation, competing
sources, closed vertical faces, light-only sections, reuse and malformed
inputs.

## Nether and End

Call `worker.nether` or `worker.end` with nine 65,536-cell slices in
the same order, Y 0 to 255. Both return sections −1 through 16. The
Nether has no skylight. The End still stores skylight even though the
stock presentation uses a zero sky light factor. Workers can switch
profiles and restore the upper opaque boundary before processing.
The game saves only nonempty light layers.

The [rebuild checker](complete-records.md#nether-and-end-reference-saves)
accepts `--relight` for up to 1,024 chunks and compares only interior
centers with nine saved neighbors. It reports array differences separately
from the round-trip result. The 36 Nether centers matched all layers,
as did 36 centers in the Overworld regression. All block light arrays
matched in the End, with two differing sky arrays across 36 centers.
The following independent checks distinguish fresh lighting from saved
lighting for those two arrays.

### End spike timing experiment

The two [frozen End worlds](complete-records.md#nether-and-end-reference-saves)
each contain 64 full chunks, seed 12345, centered at (0, 0). For each,
`LightVectors WORLD OUTPUT --end` reads the 8×8 square and supplies the
same final states to a new stock light engine. Its output covers the 6×6
interior in the same stream format as the Overworld test, with section
Y from −1 through 16. Both Java outputs were identical. The Rust worker
agreed on all 1,296 presence flags, 156 sky arrays, 76 block arrays and
950,272 light levels per save.

The fresh results differ from both stored saves in 54 skylight values in
chunk (1, −2), sections 4 and 5. All are inside the obsidian shaft of an
[End spike](end-features.md) owned by the adjoining chunk (2, −2).
At X = 31, Z = −26 through −24 and Y = 64 through 81 the stored values
are 15. Both fresh engines return zero. Presence flags and block light
match the recorded values throughout the interior.

[LightHistory.java](../../test/vanilla/LightHistory.java) tests a possible
order of events in the stock implementation. The light initialization task
populates the sky source map before completing its asynchronous step.
`ProtoChunk.setBlockState` updates that map for light changes once the
chunk has reached `INITIALIZE_LIGHT`. At `FEATURES`, writes can still
change the blocks without changing a previously initialized map.

1. Regenerate the bare terrain in (1, −2) through vanilla's End generator
   and initialize its light sources. The three affected columns initially
   admit direct sky down to Y = 64.
2. While the chunk status is still `FEATURES`, replay all 266 block
   differences between that terrain and the saved blocks. They consist
   of obsidian and iron bars from the adjacent spike. Advance the status to
   `INITIALIZE_LIGHT` and run the same stock light propagation.
3. Compare both channels with the stored arrays, including absent layers.
   Both pilots match exactly with this ordering. The control computes
   fresh source maps after every feature write and has the differences
   described above.

This demonstrates a sufficient event order. The actual task interleaving
is absent from the saves. For deterministic pre-tick output, finish
neighboring writes before initializing light, then emit the fresh levels.
The measured stored differences remain visible in the checker. The
timing experiment is a diagnostic for these two specific saves, outside
the generator and the fresh reference.

Run these commands from the checkout root after preparing `$cp` and
`$run` in the [reproduction steps](#reproduction). Use the existing
extracted libraries with absolute paths. The outputs must be new files.

```powershell
$classes = New-Item -ItemType Directory -Path (Join-Path $run.FullName "end-$(New-Guid)")
$probe = (Resolve-Path test/vanilla).Path
Push-Location $classes.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -proc:none -cp $cp -d . "$probe/LightVectors.java" "$probe/LightHistory.java" "$probe/TerrainVectors.java"
    if ($LASTEXITCODE) { throw 'Light probe compilation failed' }
    $java = @('-Xmx1800m', '-XX:ActiveProcessorCount=3', '-cp', ('.' + [IO.Path]::PathSeparator + $cp))
    foreach ($trial in '01','02') {
        $world = (Resolve-Path "$probe/../runs/end-origin/$trial-frozen/world").Path
        & "$env:JAVA_HOME/bin/java" @java LightVectors $world "end$trial.bin" --end
        if ($LASTEXITCODE) { throw 'Fresh End relight failed' }
        & "$env:JAVA_HOME/bin/java" @java LightHistory $world "delayed$trial.bin"
        if ($LASTEXITCODE) { throw 'End spike timing comparison failed' }
    }
    Get-FileHash *.bin
} finally {
    Pop-Location
}
foreach ($trial in '01','02') {
    $world = "test/runs/end-origin/$trial-frozen/world"
    $fresh = Join-Path $classes.FullName "end$trial.bin"
    cargo run --release --locked -p crabgen --example check_light -- test/runs/data-dev/26.4 $world --end --fresh $fresh
    if ($LASTEXITCODE) { throw 'End light comparison failed' }
}
```

| Local files | SHA-256 |
| --- | --- |
| `end01.bin`, `end02.bin` | `5d5a0d7f98cf452f19d47d51c851ca5052d25e0287307d879f936c4f79065ce7` |
| `delayed01.bin`, `delayed02.bin` | `1f7243b10ab13ae228a251f52c5104bf3e92082a58c631e0bdda40d05de025e0` |
