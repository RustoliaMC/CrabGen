# Java 26.4 Overworld carving masks

[`Carvers`](../../crates/crabgen-worldgen/src/carvers.rs) computes the positions
marked by vanilla caves and canyons in a fresh normal Overworld chunk.
Build one immutable instance per world with `Carvers::new(seed, &data)`.
Call `mask([chunk_x, chunk_z])` independently on each worker. The mask's
`contains([x, y, z])` method takes absolute block coordinates and returns
false outside that chunk. `is_empty()` detects a chunk with no carved
positions. The backing bits occupy 12 KiB per active target.

The mask records where a carver reached the chunk. Material and
[aquifer decisions](aquifers.md) determine the resulting block.
Legacy chunk upgrades and filters at old terrain borders are outside
this implementation.

## Generation order

The stock generator checks starts in a 17 × 17 square centered on the
target chunk. At each start it consults the noise biome at the chunk's
minimum X and Z and Y zero. All 57 biomes reachable from the normal
Overworld preset have the same ordered carvers. The Java probe verifies
this property. Rust reads the list once from the plains definition,
avoiding 289 biome lookups per target.

The [provider reader](../../crates/crabgen-worldgen/src/carvers/config.rs)
uses the local 26.4 definitions for cave, extra underground cave and
canyon. Each start uses the legacy large-feature seed recipe, adding
the carver index to the signed world seed with Java wrapping. A
successful start continues the same stream for its initial parameters.
[Individual tunnels, branches and canyons](../../crates/crabgen-worldgen/src/carvers/paths.rs)
advance their own legacy streams.

[Geometry](../../crates/crabgen-worldgen/src/carvers/geometry.rs) uses
single-precision headings and double-precision block positions. Java's
sine table quantizes angles to 65,536 entries and corrects the four
cardinal values. The table is computed once and shared across workers.
A block's horizontal test uses X and Z plus one half. The vertical test
uses Y minus one half. Fresh-chunk clipping can mark Y −62 through 312
inclusive.

## Verification

The [ordinary tests](../../crates/crabgen-worldgen/src/carvers/tests.rs) check
the complete sine table fingerprint, chunk and height clipping, the
vertical half-block convention and synthetic forced starts for both
carver types. Those cases run without Java or local game data.

```powershell
cargo test --locked -p crabgen-worldgen --lib carvers::tests
```

The [optional Java probe](../../test/vanilla/CarverVectors.java) calls
the pinned stock generator's `generateCarvingMask` method on fresh
in-memory chunks. It uses empty blending and a constant biome resolver
after checking ordered carver equality. It records only nonzero 64-bit
words per chunk. An empty row after the seed and coordinates represents
an empty mask. The Rust check reconstructs all words including zeroes.

On Windows x86-64 with JDK 25.0.1, the release build matched all
110,100,480 mask bits across 1,120 chunks. These include the 1,024
chunks of the [512 × 512 pilot](vanilla-26.4.md) plus 96 cases at the
origin and world edges across six other seeds. The masks contained
1,420,379 marked positions and 46 chunks had empty masks. This checks
raw masks before fluid handling, structure effects and decoration.

To reproduce, prepare the [local cache](version-data.md#prepare-a-cache)
and run from the workspace root in PowerShell 7. Keep the extracted
JARs and masks under the ignored trial directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/CarverVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/carvers-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe masks.txt
    if ($LASTEXITCODE -ne 0) { throw "Carving probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_CARVERS = Join-Path $run.FullName masks.txt
cargo test --locked -p crabgen-worldgen --release --lib carvers::tests -- --include-ignored
```
