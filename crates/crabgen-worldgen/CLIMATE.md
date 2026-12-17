# Java 26.4 multi-noise biome lookup

The [climate module](src/climate.rs) returns the original parameter row index
for six climate samples. Keep each biome ID paired with the matching row of the
[prepared parameter report](../../docs/project/version-data.md). Preserve row
order and repeat scalar endpoints. The six axes, in order, are temperature,
humidity, continentalness, erosion, depth and weirdness. The seventh axis
uses the row's offset and a sample value of zero.

## Deterministic lookup

Stock 26.4 multiplies each float by 10,000 in binary32 and truncates toward
zero. The distance contribution for a sample at or above the upper endpoint
is `sample - max + 1`, even for a scalar at its exact value. Below the lower
endpoint it is `min - sample`, otherwise zero. The search minimizes the sum
of squared contributions across the seven axes.

The [index](src/climate/tree.rs) uses stable sorting and a maximum of 19
children per node. When splitting, the cheapest axis minimizes summed
bounding-box widths. Ordering matters because a candidate replaces the
incumbent only on a strictly smaller distance.

- Use `resolver.sample(values)` for an independent query. The first minimum
  in tree order wins.
- Keep a `resolver.cursor()` for an ordered sequence. Java retains the
  previous leaf on an equal distance. A cursor carries that state explicitly.
  Associate it with the logical traversal. Never let worker assignment select
  the previous leaf. Call `reset()` for a fresh search.

The [tie probe](tests/reference/ClimateVectors.java) finds rows 0, 1, 1, 0,
0 as the input moves from a tie to the right, back to a tie, to the left,
then back again. In a separate 20-row table where every distance is equal,
Java selects row 10.

## Evidence

The [ordinary tests](tests/climate.rs) replay [synthetic JVM results](tests/reference/Climate-26.4.txt)
for 1,280 queries across ten sizes, seven equal-distance tables and five
ordered tie queries. Sizes include the splits at 19, 361 and 6,859 rows.
Run `cargo test -p crabgen-worldgen --locked --test climate`.

The optional local test uses the native `knownPresets()` entries in Java,
indexing each row by its original position. Rust independently constructs
its tree from the two prepared JSON reports. On Windows x86-64 with the
pinned server bundle and JDK 25.0.1, all 32,768 query results per table
matched for both the Overworld (7,595 rows) and Nether (five rows). The
queries alternate random floats and points on a 0.05 grid. These results
cover row selection only. Sampling the six density functions, choosing their
traversal order in world generation and expanding biomes into saved sections
require separate comparisons.

### Reproduce with the stock JAR

Prepare the [local 26.4 reports](../../docs/project/version-data.md#prepare-a-cache).
Run the following from the workspace root in PowerShell 7 with JDK 25 and
Python 3.10. Keep generated data inside the ignored trial directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$reference = (Resolve-Path crates/crabgen-worldgen/tests/reference).Path
$run = New-Item -ItemType Directory -Path "test/runs/climate-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $classpath = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    $actual = & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx1g -cp $classpath "$reference/ClimateVectors.java"
    if ($LASTEXITCODE -ne 0) { throw "Synthetic probe failed" }
    $expected = Get-Content -LiteralPath "$reference/Climate-26.4.txt"
    if (($actual -join "`n") -cne ($expected -join "`n")) { throw "Vector mismatch" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx1g -cp $classpath "$reference/ClimateVectors.java" .
    if ($LASTEXITCODE -ne 0) { throw "Preset probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_CLIMATE = $run.FullName
@'
from pathlib import Path
import json, os
root = Path("test/runs/data-dev/26.4/reports/biome_parameters/minecraft")
axes = ("temperature", "humidity", "continentalness", "erosion", "depth", "weirdness")
for name in ("overworld", "nether"):
    rows = json.loads((root / (name + ".json")).read_text(encoding="utf-8"))["biomes"]
    with (Path(os.environ["CRABGEN_CLIMATE"]) / (name + ".rows")).open("x") as out:
        for row in rows:
            p = row["parameters"]
            endpoints = []
            for axis in axes:
                v = p[axis]
                endpoints.extend(v if isinstance(v, list) else [v, v])
            print(*endpoints, p["offset"], file=out)
'@ | python -
if ($LASTEXITCODE -ne 0) { throw "Report conversion failed" }
cargo test -p crabgen-worldgen --release --locked --test climate -- --include-ignored
```
