# Java 26.4 End cities

Prepare [`Cities::new(&data, &terrain)`](../../versions/java-26-4/src/end_city.rs)
with the same [End source](end.md) as the worker. All public queries
take X and Z in chunks. The table is immutable and placement state is
local to a single owner.

* `candidate(position)` selects the nominated owner of the containing
  random spread cell. The triangular spread uses two draws per axis.
* `locate(&mut worker, position, radius)` returns the first fresh city
  owner encountered in stock square ring order. The radius counts
  placement cells. No discovery counter is incremented.
* `generate(&mut worker, owner)` returns the full start or `None`. Cache
  accepted starts by owner when generating an area.
* `nearby(&mut worker, target)` enumerates accepted starts in the
  eight-chunk halo by visiting intersecting spread cells only.
  Pass the result to [`pieces::structures`](pieces.md) for the exact
  horizontal intersections and serialized reference order.

Only the highlands and midlands are eligible. The world-seeded
large-feature stream selects a rotation first. Evaluate four single
terrain columns around local (7, 7), offset by five blocks along rotated
axes. The lowest occupied Y must be at least 60. The generation point
uses that Y directly.

Each tower or bridge proposes a local group of template pieces.
Accepted groups receive a shared signed random generation depth.
A collision with a different group can cancel an entire proposal
after its random draws. A ship reservation survives a later collision.
Keep this flag local to the start so generation order cannot affect it.

## Reproduction

Use the [prepared stock cache](version-data.md) and a JDK. The
[probe](../../test/vanilla/EndCityVectors.java) loads a game test level
without entering its tick loop. From the checkout root run the commands
below to capture and compare layouts.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/EndCityVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/end-city-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) EndCityVectors layout.nbt
    if ($LASTEXITCODE -ne 0) { throw "End city probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_END_CITIES = Join-Path $run.FullName layout.nbt
cargo test --locked -p crabgen-java-26-4 --lib -j 3 -- end_city:: --include-ignored
```

The four-seed comparison covered 848 spread cells, including negative
positions and near-border queries. All 3392 occupied heights matched.
Stock accepted 81 starts containing 3748 pieces, including 37 ships.
The probe independently repeats the stock assembly after the rotation
draw and checks that its NBT matches the generated start. Rust compares
each piece, the bounding box, the full start tag, the draw count and the
following random word. Individual start intersections covered 1986
target chunks within the reference halo. The reference test uses the
stock box intersection predicate, without simulating loaded worlds.
