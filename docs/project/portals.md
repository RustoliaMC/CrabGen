# Ruined portals in Java Edition 26.4

`portals::Portals::overworld(data, registry, seed, biomes, placements)?` prepares the normal Overworld's portal variants and template dimensions. Use `in_chunk([cx, cz])?` to get the optional [generated start](pieces.md) in absolute chunk coordinates. Add it to the same eight-chunk neighborhood as other structures before generating references.

The provider covers the standard, desert, jungle, swamp, mountain and ocean variants. The Nether entry remains in the weighted draw because removing it early would change retry order. Its biome filter cannot match the Overworld. The portal's reference box equals its single transformed child box. It contributes no terrain density adjustment.

## Selection and height

The [shared portal geometry and setup rules](../../crates/crabgen-worldgen/src/portals.rs)
read the active cache. The 26.4 Nether provider uses the same template
draws with its own base columns and height policy. The [26.3 provider](selected-structures-26.3.md#ruined-portals)
resolves the Overworld set and biome selectors from its own release.

1. Resolve placement and try the weighted entries in the stock retry order. The generation point is always at the owner chunk's minimum X and Z. Precheck the entire vertical quart column there to avoid sampling terrain for a biome set that cannot match.
2. Start each candidate's separate large-feature stream. Only a choice between multiple setups consumes a setup draw. All stock air-pocket probabilities are zero or one. These endpoints consume no draw. Roll for giant size, template number, rotation and mirror.
3. Compute [template bounds](templates.md) using the horizontal pivot at half the template dimensions. Sample the center of those bounds for the highest nonempty terrain block, or the highest solid for an ocean-floor setup. Choose the initial Y using the descriptor's surface, mountain, underground or partly buried rule.
4. At each Y above −49, check the four corner columns from fresh base terrain. Stop when at least three corners support the same level. Ocean-floor placement requires solids. Other placements also count fluids. The sampler evaluates only the needed rows and includes aquifers.
5. Resolve biome eligibility at the resulting generation point. Cold-enabled setups use that biome's temperature and modifier at the actual block height. The child records the transformed box, template origin, rotation, mirror, vertical placement and typed property compound.

The subsequent [portal placement stage](ruined-portal-blocks.md) runs the template processors and places portal blocks, loot, surrounding netherrack and vegetation.

## Local evidence

The stock Java probe scans both pilot squares and their eight-chunk halos, then keeps deterministic additional natural candidates to cover the six variants, thirteen templates, eight rotation/mirror pairs and a rejection. The comparison matched all 46 placements, 45 accepted starts and one rejected start. For each accepted start it checked the selected identifier, generation point, full typed tags and reference box.

All six portal owners in the pilot halos also matched the corresponding frozen save compounds. None of their boxes reached the 2,048 interior chunks, which contained zero portal links. These frozen-world checks used local saves separately from the reproducible probe below.

Use the prepared [data cache](version-data.md), a local unmodified 26.4 server JAR and a reference JDK selected through `JAVA_HOME`. Run in PowerShell from the repository root. Keep extracted files and probe outputs under the ignored runs directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/PortalVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/portals-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe portals.nbt
    if ($LASTEXITCODE -ne 0) { throw "Portal probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_PORTALS = Join-Path $run.FullName portals.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib portals::tests::stock_portals -- --include-ignored
```
