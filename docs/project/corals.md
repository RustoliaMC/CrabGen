# Warm ocean coral in Java Edition 26.4

The normal Overworld uses the `minecraft:warm_ocean_vegetation` placed
slot and a configured selector with the same ID. Its fifteen choices
cover tube, brain, bubble, fire and horn coral. Each type can use the
tree shape, the claw shape or a shell of filtered cuboid positions.

## Integration

Construct [Corals](../../versions/java-26-4/src/corals.rs) once with
`Corals::load(&branches)`. Use the same graph, modifiers and block
registry for all child calls.

1. Call [`Branches::visit`](branches.md) for the root selector.
2. Send each supported tree or claw terminal to `Corals::place` with the
   live world, terminal ID, absolute position and current feature stream.
   Its callback must call `Branches::visit_placed` for the child ID it
   receives. Continue the same random stream throughout.
3. The child checks water and existing coral, then places an overlay.
   The [simple block engine](simple-blocks.md) handles coral blocks,
   fans, sea pickles and wall decorations. The weighted decoration
   above a block can also select a `minecraft:no_op` terminal. Return
   true for that child without draws or writes. The cuboid path reaches
   the same overlays through its own modifiers.
4. Return each complete child result to the shape algorithm. Discard
   the partial neighborhood if a world operation fails.

A tree stops successfully when its first trunk position fails the
placement checks. A claw returns false on a failed first position.
Each tree branch takes an initial sideways step, then requires two
vertical moves before another sideways draw. The claw backs up one
step after trying the first part of each arm, even if it placed no
blocks there. Later attempts can see all earlier writes.

## Stock comparison

[CoralVectors.java](../../test/vanilla/CoralVectors.java) runs original
configured features and complete placed slots against a mutable level.
Eight controlled layouts cover open water, shallow water, existing coral,
a blocked floor, side and ceiling obstacles, one-block water, sea pickles
and a partial layer of coral blocks. The chunk trials use an ocean floor
height of 48. They cover chunk pairs (−128, 127) through (127, −128)
with seed 12345 for negative X and seed 0 for nonnegative X.

| Trial | Calls | True | Writes | Counted draws |
| --- | ---: | ---: | ---: | ---: |
| Five tree terminals | 800 | 800 | 9,187 | 32,296 |
| Five claw terminals | 800 | 600 | 8,713 | 35,432 |
| Root selector | 640 | 556 | 11,238 | 52,025 |
| Complete slot | 256 | 118 | 11,699 | 56,534 |

The [replay tests](../../versions/java-26-4/src/corals/tests.rs) compare
each ordered block position and absolute state ID, the return value,
counted draws and the next signed long from both the feature and
region streams. The probe checks that each write uses flags 2. These
tests use controlled terrain and leave saved-world comparisons to
the full [neighborhood pass](neighborhood.md).

## Reproduce

Use PowerShell 7, JDK 25 and the [verified data cache](version-data.md).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
for a fresh directory. Keep `$run` and `$cp` and start in the repository root.

```powershell
$graph = (Resolve-Path test/vanilla/BranchVectors.java).Path
$probe = (Resolve-Path test/vanilla/CoralVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -d . -cp $cp $graph $probe
    if ($LASTEXITCODE -ne 0) { throw "Coral probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes CoralVectors coral.txt
    if ($LASTEXITCODE -ne 0) { throw "Coral probe failed" }
    Get-FileHash -LiteralPath coral.txt -Algorithm SHA256
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_CORALS = Join-Path $run.FullName coral.txt
cargo test --release --locked -p crabgen-java-26-4 --lib corals:: -- --include-ignored
```

On Windows x86-64 with OpenJDK 25.0.1, the transcript SHA-256 was
`ef5bee97dd0f9a7e9075b77683306dae0c6a615cabd78325317904341f381389`.
