# Java Edition 26.4 bastion remnants

The `bastion` module shares the [Nether complex spread and weighted retry](fortress.md) with fortresses. Bastions use the [jigsaw layout algorithm](jigsaw.md) with a dedicated catalog of 60 rigid template pools. Their initial height is 33, expansion depth is six and the maximum distance from the center is 80. The resulting bounds enclose the accepted pieces exactly. There is no terrain adaptation or twelve-block reference margin.

## Generation and placement

1. Create `Bastions::new(data, &terrain)?` for the seeded `nether::Terrain`. Cache `generate(chunk)?` over the owner area, including eight chunks around each requested target. Call `complexes().generate(chunk)?` for the corresponding fortress query. `nearby(chunk)?` on each provider collects just the starts of its own family.
2. Prepare `BastionBlocks::new(data, &terrain)?` once. In the Nether structure callback for `minecraft:bastion_remnant`, pass the slot's stream, mixed starts and a resident collector to `place_linked(world, &starts, random, |resident| residents.push(resident))?`. The callback applies loot chests and magma cube spawners directly to the window. The initial structure tags remain valid after placement.
3. For each resident, obtain a stable UUID with `stable_uuid(seed, Dimension::Nether, resident.at, resident.id(), ordinal)`. Use the occurrence at that block for that type as the ordinal. Call `Entity::bastion(resident, uuid)?` and retain insertion order within its owning chunk.
4. For an isolated replay, call `place_with` on one linked start at a time. Handle template effects immediately. `Resident::finalize` takes a transformed pool entity payload and the target's independent `bastion::region_random(seed, chunk)` legacy stream. Keep that stream across all starts in the slot.

The placement engine clips the single-template pieces to the target columns in Y 1–255 and places air as well as solid blocks. It resolves jigsaw connectors before applying the selected processor list. Degradation uses a fresh legacy stream at each absolute block. The high rampart tests vertical distance from the first piece's lower center and includes equality at the sampled probability. Chests draw signed loot seeds from the slot's decoration stream. The magma cube spawner retains the template's zero delay and weighted spawn potential.

## Resident behavior

At the initial normal difficulty, piglins keep the template's sword or crossbow. The region stream selects hunting memory duration, four armor slots, and enchantment checks for equipped items. The initial enchantment probability is zero and the draws still matter. Brutes acquire a golden axe and a home memory at their floored Nether position. Hoglins draw their baby status, which changes age and attack damage. All three draw their follow-range bonus and handedness after species setup. UUID generation consumes neither stream. The materializer targets the five stock mob templates and their common grounded motion.

## Reproducing the comparison

Use a [prepared data cache](version-data.md), local unmodified 26.4 server JAR and compatible JDK. The helper initializes a temporary stock game test server to create registry-backed block entities and residents. It does not enter the gameplay tick loop. Run from the repository root and leave the probe data in the ignored run folder.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probes = (Resolve-Path test/vanilla/TrialBlockVectors.java, test/vanilla/SettlementBlockVectors.java, test/vanilla/BastionVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/bastion-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . @probes
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) BastionVectors blocks.nbt
    if ($LASTEXITCODE -ne 0) { throw "Bastion probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_BASTION = Join-Path $run.FullName blocks.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 -p crabgen --release --lib bastion:: -- --include-ignored
```

The fixture samples 128 Nether complex candidates on seeds 12345 and 0, covering grid indices −4 through 3 on each axis. The 64 bastions include 19 bridges, 18 hoglin stables, 15 housing units and 12 treasure rooms. It checks 5,979 child records, full starts and bounds, and 1,600 stock reference arrays with only the sampled bastion owners.

The first winner of each family per seed also runs through every intersecting target in its bounding rectangle. The eight starts use 139 distinct templates and all twelve named processors. The controlled world supplies lava below Y 32, netherrack through Y 54 and air above that. Across 157 clipped passes the comparison checks 675,557 ordered writes, 146 block entity accesses, 71 chest and two spawner payloads, 142 counted draws and the next value from each stream. It also checks the transformed poses and complete saved records of 189 piglins, 71 brutes and 21 hoglins, including five babies. The save comparison supplies the recorded UUID because fresh vanilla UUIDs vary between runs.

A Rust integration test also runs a treasure room at seed 12345, chunk (−96, 6) through the Nether decoration callback on generated terrain. It checks the surviving spawner and two chests and the ordered positions of three residents. Multi-structure interactions and post-save ticking require separate checks.
