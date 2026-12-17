# Structure density adjustments in Java 26.4

[`Beardifier`](../../crates/crabgen-worldgen/src/beardifier.rs) evaluates the
structure influence at one absolute block coordinate. Supply the result
where the [density graph](density-26.4.md) requests the `beardifier`
node. A default instance contributes zero. Use `Router::volume_with_structures`
for density alone or `Worker::with_structures` for [terrain](terrain-26.4.md)
with carving. A nonempty input owns a fresh sampling context for this
call. Piece selection and structure block placement are separate steps.

## Preparing a chunk

For linked starts, the shared [`Inputs` collector](../../crates/crabgen-worldgen/src/beardifier/inputs.rs)
selects pieces and junctions before building the sampler. Initialize it
with `Inputs::new([chunk_x, chunk_z])`. Call `piece(min, max)` in child
order and skip a child when it returns `None`. On a selected child, call
`rigid(adjustment, delta)` for a rigid box and `junction(source)` for
each connector. Then call `finish()` once for that target chunk. The same
selection runs in the [26.3 captured-owner replay](structures-26.3.md).

Create each `Rigid` with inclusive minimum and maximum block coordinates,
the start's terrain adjustment and the piece's signed ground delta.
Inverted boxes return `InvalidBox`. Pass the pieces and jigsaw source
positions to `Beardifier::new`. Preserve the order and any duplicates
within both lists. Use one immutable instance for the target chunk.

When selecting these inputs, vanilla's `forStructuresInChunk` uses these
rules.

- Consider starts with a terrain adjustment other than `None`. Keep
  pieces close to the target chunk using the game's 12-block margin.
- For pool pieces, include the box only for rigid projection. Collect
  junctions from nearby pool pieces regardless of that projection.
  For other piece types use the bounding box and a ground delta of zero.
- Each junction supplies `[source_x, source_ground_y, source_z]`. On both
  horizontal axes the source must lie strictly above the chunk minimum
  minus 12 and strictly below the chunk maximum plus 12.

The constructor takes the union of the supplied boxes and junction
points, then expands it by 24 blocks in every direction. The returned
density is zero outside that region.

## Arithmetic

Vanilla sums all piece contributions first, then all junction contributions
in binary32. Ground height is the minimum Y plus the ground delta.

| Adjustment | Influence |
| --- | --- |
| `None` | Zero |
| `Bury` | Falloff within six blocks of the ground plane, with vertical distance halved |
| `BeardThin` | Kernel evaluated at the signed height above ground |
| `BeardBox` | Kernel evaluated at distance outside the ground-to-roof interval, weighted by signed height above ground |
| `Encapsulate` | Falloff around the entire box, with distance halved on each axis |

The shared 24³ kernel covers integer offsets −12 through 11. It uses a
half-block vertical offset. Each entry is calculated in double precision
and rounded to float once. The directional weight uses vanilla's
double-precision inverse-square-root estimate with a single refinement
and a float conversion before multiplication. A junction uses its
signed coordinate offsets.

## Verification

The [ordinary tests](../../crates/crabgen-worldgen/src/beardifier/tests.rs)
compare full-volume fingerprints from the stock server. They also
exercise malformed boxes and both asymmetric kernel boundaries. They
require no game data.

```powershell
cargo test --locked -p crabgen-worldgen --lib beardifier::tests
```

The [optional probe](../../test/vanilla/BeardVectors.java) supplies
synthetic boxes and junctions directly to Java's sampler. It checks every
scalar value against the corresponding volume entry before writing the
raw float bits. Eleven 48 × 64 × 48 volumes exercise all five adjustments,
an empty context, a lone junction, clipping, overlapping pieces in two
orders and a case near the world border. On Windows x86-64 and JDK
25.0.1, Rust matched all 1,622,016 values bit for bit. The two overlap
orders produce different fingerprints.

To repeat the full comparison, put the pinned 26.4 bundle at
`test/vanilla/vanilla26.4server.jar`. From the workspace root, use
PowerShell 7 and JDK 25. All generated output stays in the ignored
trial directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/BeardVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/beard-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe beard.txt
    if ($LASTEXITCODE -ne 0) { throw "Beardifier probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_BEARD = Join-Path $run.FullName beard.txt
cargo test --locked -p crabgen-worldgen --release --lib beardifier::tests -- --include-ignored
```
