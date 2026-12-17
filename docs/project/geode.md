# Java 26.4 amethyst geodes

[Geode::load](../../versions/java-26-4/src/geode.rs) accepts the verified
cache, block registry and world seed. Reuse the result throughout that
world. Dispatch `minecraft:amethyst_geode` from the normal Overworld
[modifier traversal](decoration.md) to `geode.place(world, at, random)`.
The caller supplies a live `DepositWorld`, absolute block coordinates
and the current counted stream. Keep all writes visible until nearby
features finish.

## Shape and draw order

The [configuration loader](../../versions/java-26-4/src/geode/config.rs)
resolves the six material providers, four crystal sizes, two block tags,
wall distances, invalid threshold and configured chances. The fixed
26.4 codec defaults below are checked by the stock probe.

1. Draw three or four distribution points. Let `s` be the count divided
   by the maximum wall distance, six. Draw a double for the crack size
   `2 + draw / 2`, adding `s` for four points, then one float for the
   0.95 crack chance.
2. For each point draw X, Y and Z offsets independently in 4 through 6.
   Check that block. Air and members of `geode_invalid_blocks` count
   against the allowance of one. Reject immediately on the second
   invalid point. Otherwise draw its squared-distance offset, 1 or 2.
3. If a crack was selected, draw one of four horizontal corners using
   zero and `2 * count + 1`. The crack has three points at Y offsets
   7, 5 and 1 with squared-distance offset 2.
4. Scan the inclusive cube from −16 to +16 on each axis, X fastest,
   Y next, Z slowest. [The field](../../versions/java-26-4/src/geode/shape.rs)
   sums `1 / sqrt(distance² + offset) + perturbation` per point in
   generation order. Perturbation is the sample of a single octave at
   −4, amplitude 1, with parity normalization, scaled by 0.05. Vanilla
   uses a separate world-seeded legacy stream for this field.
5. The thresholds are reciprocal square roots of 1.7 for filling,
   `2.2 + s` for inner material, `3.2 + s` for calcite and `4.2 + s`
   for smooth basalt. Skip positions below the outer threshold. Fill
   the center with air. Elsewhere, the separate crack field can replace
   a shell position with air if it reaches the reciprocal square root
   of the crack size.

Inner positions draw a float for budding amethyst with probability
0.083. Only alternate selections draw again for a potential crystal
site with probability 0.35. Retain site order even when protection
blocked the write. After finishing the shell, each site consumes one
bounded draw for size. Try down, up, north, south, west and east. The
first air or full water target sets the facing. Source water sets
`waterlogged=true`. Falling water can be full while lacking the source
flag. The size draw is consumed even if all six directions fail.

## Effects

Respect `features_cannot_replace` on each write. All writes use flags 2.
The states written have no [generic post-processing marks](postprocess.md).
After an attempted crack write, test the six adjacent cells in the same
direction order. Request a normal priority zero-delay fluid tick for
each nonempty fluid state, even if the crack write was blocked. Stock
26.4 returns the water or lava fluid type for both source and flowing
states. The pending queue retains the first request for each type and
position. Preserve first-request order in each owning chunk.

## Stock comparison

[GeodeVectors.java](../../test/vanilla/GeodeVectors.java) checks the
codec defaults and every registry state's invalidity, protection,
fluid type and growth eligibility. All 37,840 rows agreed with Rust.
The [Rust replay](../../versions/java-26-4/src/geode/tests/replay.rs)
compares every write and tick request, retained ticks, success flags,
draw counts and the next Java long.

| Cases | Calls | True | Writes | Tick requests | Retained ticks | Counted draws |
|---|---:|---:|---:|---:|---:|---:|
| Controlled | 90 | 55 | 77,622 | 7,989 | 4,225 | 26,840 |
| Carved terrain | 20 | 20 | 45,248 | 206 | 107 | 10,519 |

Controlled inputs use seeds 0, −1 and 12345 with stone, wet, cave air,
invalid, mixed bedrock and protected substrates. The placed cases
select seed 12345 candidates passing the rarity draw and restart the
stock modifier chain at the slot seed. Both sides independently generate
a 3×3 [carved neighborhood](terrain-probe.md) without structures or
preceding decoration. For example, chunk (4, 13) requested 62 water
ticks and retained 28. Chunk (−353, −336) requested 141 and retained
76. These fixtures test this feature in isolation. The observed crystal
writes were dry. A synthetic test separately exercises source and
falling water orientation choices.

## Reproduction

Use PowerShell 7 from the checkout with JDK 25, [pilot](testing.md)
libraries and the [verified cache with reports](version-data.md) at
`test/runs/data-dev/26.4`. The reference transcript had SHA-256
`464ed6edf24e4d9969dbcc35fbd2f9395eacf65ccf5acc97aadf455c765285ef`.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/geode-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/GeodeVectors.java", "test/vanilla/TerrainVectors.java", "test/vanilla/DecorationVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" GeodeVectors geode.txt
    if ($LASTEXITCODE) { throw "Stock geode placement failed" }
    Get-FileHash geode.txt
} finally {
    Pop-Location
}
$env:CRABGEN_GEODE_VECTORS = Join-Path $run.FullName geode.txt
cargo test --locked -p crabgen-java-26-4 --release --lib -j 3 --message-format short -- geode:: --include-ignored --nocapture
```
