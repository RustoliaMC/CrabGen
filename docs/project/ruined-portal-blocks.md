# Ruined portal placement in Java Edition 26.4

[RuinedPortalBlocks](../../versions/java-26-4/src/ruined_portal_blocks.rs) places [generated portal starts](portals.md) for the six stock Overworld variants. Use `RuinedPortalBlocks::overworld(data, registry)` once per registry. Call `place_with(world, target, start, random, sink)` in reference order at the matching decoration slot. The `place` convenience method collects effects. The owner start stays unchanged.

## Ordering and neighborhood

Only the target containing the transformed template center runs placement. Other linked targets return without drawing. The center target places the entire template, extending beyond its own chunk where necessary. Keep live blocks writable in a centered **3×3 neighborhood** and supply the frozen first-free `OceanFloorWg` layer for ocean floor setups or `WorldSurfaceWg` for the other setups.

1. Use the saved translation, mirror, rotation and half-width and half-length pivot. Preserve template air only when the air pocket property is enabled.
2. Apply ordered gold, lava and netherrack rules. Aging uses an independent legacy stream at the same absolute position. A full stone replacement draws orientations for both stair candidates before choosing a group and a member. The resulting state is subject to the live protected-block tag and submerged-lava check. The Nether-only blackstone processor is rejected.
3. Apply the [shared template](template-blocks.md), including water restoration, wall and iron bar connections, shape updates and chest loot. A submerged chest that becomes lava has no block entity and consumes no loot seed. Jigsaw block entities are temporary. The provider verifies their marker data and resolves the final air or netherrack immediately after template processing. Neither case sends a persistent payload to the caller.
4. Use the continuing counted decoration stream for spread. Visit candidate columns in X then Z order. The Manhattan-distance test uses a double draw against a float threshold. Surface setups follow the top block while buried setups cap placement at the piece bottom. Reject drops or rises exceeding three blocks, ordinary air, lava, obsidian and protected blocks. Cave air is distinct here. A successful column can grow leaves and a downward drip. Make a second drip pass inside the bottom perimeter.
5. For setups with growth, traverse the template box with X changing fastest, then Y, then Z. Attempt a vine on a random horizontal face before the optional leaves check. Re-read the live world so earlier writes affect later attempts.

## Local validation

Use a local Java 26.4 server JAR, JDK and prepared cache from the repository root. The [probe](../../test/vanilla/RuinedPortalBlockVectors.java) reuses the placement selector and block entity recorder. The isolated game test runtime initializes entity classes without entering a server tick loop. Leave the extracted files and probe output local.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/RuinedPortalBlockVectors.java).Path
$starts = (Resolve-Path test/vanilla/PortalVectors.java).Path
$recorder = (Resolve-Path test/vanilla/TrialBlockVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/portal-blocks-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $recorder $starts $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) RuinedPortalBlockVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Ruined portal probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_PORTAL_BLOCKS = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib ruined_portal_blocks:: -- --include-ignored
```

The probe loads the complete [portal geometry sample](portals.md) into the stock placement path. It uses controlled stepped heights and a live mixture of stone, air, cave air, sand, water, lava, obsidian and bedrock. The 46 candidates include one rejection and 45 positive starts covering all six variants, 13 templates, five vertical placements and eight rotation and mirror combinations.

For 70 target calls the comparison covers 32,174 writes, 16,309 neighbor notifications, 8,644 frozen heights, 7,757 fluid tick requests and 365 block tick requests. It checks 42 actual chest assignments and the complete saved starts. Java records raw bit widths, values and stream positions for 54,110 decoration draws. The Rust replay checks those values, the order of scatter draws, the draw count at each retained event, and the next long.

The comparison excludes raw write flags, transient jigsaw load callbacks and unsuccessful block entity lookups on lava. All corresponding block writes are checked. Later tick execution, unrelated surrounding block shapes and completed pilot saves remain outside this test.
