# Overworld ore veins in Java 26.4

[`OreVeins`](../../crates/crabgen-worldgen/src/veins.rs) evaluates the copper
and iron vein rules for the default Overworld. At a position selected
for solid terrain, vanilla tries the bedrock floor first, then copper
and iron, followed by surface and underground rules. A returned
`Some(material)` ends this sequence. Use `material.id()` for the
namespaced block ID. `None` leaves the choice to later rules.

These are material rules. Later features can place ordinary ore deposits
or modify the selected blocks. The checks below isolate material selection.

## Inputs and draw order

Construct `OreVeins::new(seed)` once per world from the signed world seed.
Both rules use the `minecraft:ore` positional factory. Every evaluation
starts a separate stream at absolute block coordinates `[x, y, z]`, so
neither traversal order nor thread assignment affects the draws.

Use a [volume sampler](density-26.4.md) for the named density functions
under `minecraft:overworld/ore_vein/`. The registered 26.4 graphs already
include the toggle, mask, edge falloff and height tests.

| Block Y inclusive | Density | Ore | Raw block | Filler |
| --- | --- | --- | --- | --- |
| −60 through −9 | `iron_density` | Deepslate iron ore | Raw iron | Tuff |
| 0 through 49 | `copper_density` | Copper ore | Raw copper | Granite |

Outside these intervals neither vein applies. Pass the selected density
and the shared `richness` and `gap` values directly to
`material(at, density, richness, gap)`. The alternate
`material_with(at, density, || (richness, gap))` defers both shared inputs
until a candidate passes its first random check.

1. A nonpositive density skips the rule. The first random float must be
   less than or equal to the density.
2. The second draw must be strictly below richness and the gap must be
   strictly negative. Otherwise the rule returns filler.
3. A third draw strictly below 0.02 selects a raw block. Otherwise the
   rule returns ore.

## Verification

Run `cargo test --locked -p crabgen-worldgen --lib veins` without Java
for boundary, laziness, positional independence and raw-block tests.

The [optional probe](../../test/vanilla/VeinVectors.java) loads the two
registered rules from the pinned vanilla bundle. It compiles them with a
16 × 384 × 16 material context. Vanilla prefills the density and richness
volumes and evaluates the gap at individual blocks. The probe evaluates
both rules in order at each block from Y −61 through 50 regardless of
terrain solidity. Two chunks from the [pilot](vanilla-26.4.md) exercise
raw ore blocks. Four more cover the origin, negative coordinates, world
edges and extreme seeds. Separate constant-density probes test equality
and adjacent binary32 values.

On Windows x86-64 with JDK 25.0.1, the Rust release build matched all
516,096 input float bit patterns and all 172,032 material decisions.
There were 1,737 overrides, including seven raw copper and nine raw
iron blocks. All 192 synthetic boundary checks also matched.

Prepare the [local cache](version-data.md#prepare-a-cache) and use
PowerShell 7 from the workspace root. The output stays under the
ignored trial directory. No running Minecraft server is required.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/VeinVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/veins-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe veins.txt
    if ($LASTEXITCODE -ne 0) { throw "Vein probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_VEINS = Join-Path $run.FullName veins.txt
cargo test --locked -p crabgen-worldgen --release --lib veins -- --include-ignored
```
