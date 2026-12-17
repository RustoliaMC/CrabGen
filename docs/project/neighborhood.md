# Overlapping decoration neighborhoods

The [feature context](../../versions/java-26-4/src/neighborhood.rs) connects
carved normal Overworld [terrain](terrain-26.4.md) to the [placed feature
chains](decoration.md). It gives successive calls access to the same mutable
block states and heightmaps. The first diagnostic runs only [ores](ores.md).
The second interleaves them with [disks and springs](deposits.md). Both
skip structures and all other feature types. These inputs and resulting
chunks cannot be marked complete or compared directly to a finished save.

## Lifetime and ordering

1. Create `Features::new(&pack, &terrain)` once per seeded normal Overworld.
2. Transfer each fresh carved chunk into `features.prepare(chunk)` exactly
   once. This primes the four live [heightmaps](heightmaps.md) and retains
   the separate world-generation surface and ocean floor snapshots. The
   latter two must survive later changes unchanged.
3. For each center, gather exclusive references to the 3 × 3 neighborhood,
   X increasing fastest from the northwest corner. Select either
   `features.ores_only` or `features.with_deposits` for the whole trial.
   The schedule uses the union of all nine biome palettes. Biome reads clamp
   Y at the build limits, block reads outside build height return void air,
   and missing horizontal inputs are errors. Receivers of cross-chunk writes
   keep the new states for subsequent calls, including before their own turn.
4. A replacement updates only the affected column. Each live height remains
   unchanged when the predicate is unaffected. A new top moves the height
   directly. Removing the top triggers a downward search. The
   [edit tests](../../versions/java-26-4/src/heightmaps/tests.rs) compare
   each transition with priming the full volume again.
5. The [pending lists](../../versions/java-26-4/src/neighborhood/pending.rs)
   start with terrain flags ordered by increasing X, increasing Z and
   descending Y. Preserve repeats from explicit feature requests and
   [region writes](postprocess.md) in submission order. Group them by
   vertical section for persistence. Queue the first fluid tick per position
   and type. No simulation runs here.
6. The caller orders conflicting windows deterministically. Never share
   writable buffers across workers. Reject a failed working set before
   exposing it to another stage. Publication and recovery are separate work.

The selected center order below is explicit test input. It does not establish
that vanilla server scheduling always produces that order. Keep the surrounding
rows when moving to the next group of centers. Lighting requires another
one-chunk halo of **finished** neighbors.

## Differential test

[NeighborhoodVectors.java](../../test/vanilla/NeighborhoodVectors.java)
constructs real carved terrain through the stock generator and feeds native
protochunks to the stock feature placer. A minimal world adapter supplies
reads from those chunks. Each 4 × 4 input includes a 2 × 2 square of centers
and a one-chunk halo on all sides. Process centers west to east, then north
to south. All placements share the same sixteen chunks within one case.

| Seed | Northwest center chunk | Ore slots | Successful slots | Random draws |
|---:|---|---:|---:|---:|
| 12345 | (1023, 1023) | 120 | 73 | 16,903 |
| 0 | (−1, −1) | 100 | 75 | 18,852 |
| 12345 | (4449, 7185) | 120 | 74 | 17,797 |
| −1 | (0, −1) | 100 | 72 | 15,821 |

The [Rust replay](../../versions/java-26-4/src/neighborhood/tests.rs)
matched all 440 slot indices, success flags and draw counts. All 6,291,456
state IDs and 98,304 heights across the six maps agreed, including outside
the center square. The first two cases cross four region boundaries.
Comparison uses exact values and checks for trailing bytes.

The second run started again from carved terrain. All 520 slots and the
same number of states and heights matched in this mode. The comparison
also matched every packed postprocessing position in section order, plus
tick type, position, delay and priority. All three ticks had zero delay and
normal priority. Two independent stock runs produced identical bytes.

| Seed | Northwest center | Slots | Successes | Draws | Marks | Fluid ticks |
|---:|---|---:|---:|---:|---:|---|
| 12345 | (1023, 1023) | 140 | 81 | 17,658 | 486 | 1 water |
| 0 | (−1, −1) | 120 | 81 | 19,599 | 745 | 1 water |
| 12345 | (4449, 7185) | 140 | 74 | 18,550 | 464 | None |
| −1 | (0, −1) | 120 | 74 | 16,581 | 472 | 1 lava |

## Reproduction

Use the [verified cache with reports](version-data.md) and the local
[frozen pilot](testing.md) with JDK 25. From PowerShell 7 in the repository
root run

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/neighborhood-dev/$(New-Guid)"
$probes = @("test/vanilla/NeighborhoodVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors ore.bin
    if ($LASTEXITCODE) { throw "Stock ore placement failed" }
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" NeighborhoodVectors deposits.bin --deposits
    if ($LASTEXITCODE) { throw "Stock deposit placement failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_NEIGHBORHOODS = Join-Path $run.FullName ore.bin
$env:CRABGEN_DEPOSIT_NEIGHBORHOODS = Join-Path $run.FullName deposits.bin
cargo test -p crabgen-java-26-4 --locked --release --lib neighborhood:: -- --include-ignored --nocapture
```

The binary transcript uses Java big-endian values. Each case starts with the
64-bit seed and two 32-bit chunk coordinates. The four center streams encode
step (byte), index (short), success (boolean) and draw count (int) with
0xff as a step terminator. Each of the sixteen chunks then supplies 98,304
unsigned state shorts in X, Z, Y order followed by six arrays of 256 signed
height shorts. Both horizontal traversals use X fastest.
With `--deposits`, each chunk continues with 24 lists from bottom to top.
Each list has an int count followed by packed position shorts (local X, Y,
Z in the low, middle and high nibbles). An int fluid count precedes the
tick records, each a lava flag and five ints for X, Y, Z, delay and priority.
