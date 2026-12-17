# 1.0.0 feature and evidence matrix

Use the IDs in the [specification](specification-1.0.md) when opening work.
The milestone column names the delivery steps in the [roadmap](roadmap.md).
The first table lists release requirements. Examples and API sketches do not count
as implementations. Update each row with the implementing revision, tested
scope and evidence as work lands.

**Current status.** The Rust library, CLI and egui desktop plan nine shapes, inspect records
and [create experimental single and multi-dimension saves](creation.md). Python drives stock 26.4 and checks the Rust storage
[round trip](testing.md#round-trip-the-pilot).
A private [decorated save experiment](decorated.md) writes normal Overworld
records from a seed. Existing measurements cover 26.4 unless explicitly
labeled. Track 26.3 separately as the [primary target](roadmap.md#vanilla-parity-first).
Complete generation and production rates remain unverified.

| ID | Capability | Status | Milestones | Evidence needed to close |
|---|---|---|---|---|
| G1 | Version isolation | Partial | P01, P04 | The [offline registry](../../src/profile.rs) supports 26.4. [Cache checks](version-data.md) pin 26.3 and 26.4 and reject mixed inputs. The [engine](engine.md) binds both releases and rejects foreign input volumes. Check saves and checkpoints separately. |
| G2 | Incremental generation library | Partial | P08–P11 | [26.3 carved terrain](terrain-26.3.md) matches two stock squares with structures disabled, including [ordered updates](terrain-updates.md). [Terrain](../../crates/crabgen-worldgen/src/terrain.rs) and [feature windows](../../versions/java-26-4/src/neighborhood.rs) exist for 26.4. The [caller](../../crates/crabgen-engine/tests/caller.rs) supplies 26.3 biome inputs. [26.3 structure replay](structures-26.3.md#replaying-captured-geometry-in-rust) matches four targets using captured starts and traversal. Fresh selection remains open. Later stages still need the shared API. |
| G3 | Live Rustolia generation | Partial | P09–P11, P13 | The [isolated adapter](rustolia-26.3.md) matches both stock squares. The original host passed a loopback test. Verify a [player request through delivery and reload](testing.md#live-generation-in-rustolia). Record the stages supplied by CrabGen. Close after full replacement, stock 26.3 comparisons, overlap tests and persistence checks across all required profiles. |
| W1 | Create a complete vanilla save | Partial | P04, P11 | [Fresh metadata](fresh-save.md) survived stock restart for two seeds. Vanilla retained and finished [nine Rust terrain checkpoints](proto.md) with structures disabled. [Fresh POI encoding](poi.md) and [terrain re-encoding](complete-records.md) matched all 3,072 stopped-save slots from vanilla inputs. [Entity records](entities.md) reproduced stock carts and guardians with supplied UUIDs. [Private decorated trials](decorated.md) retain all 1,024 marked terrain records on reload. [Direct neighbor stages](chunk-dependencies.md) matched block and biome cells in three stock 5 × 5 terrain footprints. [Direct light checks](light.md#direct-requests-and-edges) matched all 85 arrays. Entity fields and order still differ. [Integrated structures and creature groups](decorated.md#adding-structures-and-live-creature-groups) produced byte-identical regions on one and four workers in the first area. [Village and camp placement](decorated.md#integrating-villages-and-abandoned-camps) reached all linked structure families in both pilots. Seed zero matched across worker counts, originally with 265,149 block differences from the first frozen reference. The direct sweep reduced that count to 226,762. [Fresh creation](creation.md) uses exclusive destinations and verifies all staged records. A [snowy village and warm ruin](decorated.md#snowy-village-and-warm-ocean-ruin) matched all 111 block entity payloads at shared positions. Finish missing families, finalization and interrupted-job recovery. |
| W2 | Numeric, text and random seeds | Partial | P01, P08 | [Seed tests](../../src/seed.rs) and [CLI replay](../../tests/planning.rs) cover numeric limits, zero, Unicode and random selection. Creation records the seed in staging before scheduling. Persist job history and verify restart. |
| W3 | Three dimensions and four Overworld presets | Partial | P01, P08–P11 | Stock terrain comparisons cover [normal, Amplified and Large Biomes](terrain-26.4.md), [Superflat](flat.md), the [Nether](nether.md) and the [End](end.md). [Preset saves](creation.md#saved-preset-comparisons) exercise the CLI, GUI request mapping and frozen references. [Multi-dimension saves](creation.md#multi-dimension-trials) use independent sizes and stock reload checks. [Shaped trials](selection.md#creation-and-readback) covered independent masks in all three dimensions. Verify travel, portal behavior and external player joins. |
| W4 | Standard world creation settings | Partial | P04, P11 | [Creation settings](creation.md#gameplay-settings) include exact spawn, modes, difficulty, cheats, hardcore, all 58 rules, borders and a [bonus chest](bonus.md). [Spawn search](spawn.md) reproduced nine saved positions from decorated terrain. [Live spawn](spawn.md#live-spawn-on-a-bounded-square) uses climate or a selected center. [Difficulty-dependent equipment and eligibility](difficulty.md) and [nested riders](riders.md) have controlled stock comparisons. Qualify more live structures and border combinations. |
| W5 | Same-version expansion and skipping | Partial | P04, P11 | [Single-group appends](append.md) skip full slots and protect partials by exact comparison. [Inherited inputs](inheritance.md) include per-dimension borders and clock-dependent difficulty. [Neighborhood snapshots](expansion-inputs.md) detect replaced inputs and [checkpoint tests](expansion-ledger.md) cover interrupted publication. [Expansion](expansion.md) replays contained rectangles and skips completed targets. Test further boundaries and arbitrary overlapping partials. |
| W7 | Compatibility checks | Partial | P01, P04 | [Plan tests](../../tests/planning.rs) reject unknown versions, dimensions and presets. [Session tests](session.md) reject unsupported content, ambiguous layouts and blending, and check mutual exclusion with a Java file channel. The stock lock probe passed on Windows. Maintenance uses these checks. [Expansion](expansion.md) rechecks the selected neighborhood under lock. |
| S1 | Nine selection shapes | Partial | P06 | [Nine shape plans](selection.md) have fixture and traversal tests. [Target masks](selection.md#generation-targets) retain excluded corners as partial records. [Creation and readback](selection.md#creation-and-readback) covered every shape. Check edge cases against the intended commands. |
| S2 | Units, size forms, anchors and adjustments | Partial | P06 | [Input fixtures](../../tests/selection_cli.rs) exercise radii, units, corners, saved spawn and borders, expansion and contraction. Trim uses these inputs. Creation accepts resolved centers and block sizes. |
| S3 | Membership and one traversal | Partial | P06, P07 | [Region traversal](traversal.md) covers clipped squares, negative origins and sparse masks. [All nine outlines](../../tests/selection.rs) use the same masks. [Bounded sweep tests](streaming.md) cover mask carries and safe finalization. Verify resume. |
| S4 | Read-only planning and estimates | Partial | P06, P12 | [Seeded plans](../user-guide/commands.md#plan-a-specific-world) report ranges, totals and world settings. [Stopped-world plans](selection.md) count full, partial and missing terrain. Add estimates for supporting work, time and storage. |
| J1 | Multiple jobs and worlds | Partial | P07 | [Batch creation](scheduler.md#concurrent-world-creation) produced 28 byte-identical files across two simultaneous saves, including the Nether and End. Test restart and shared sessions. |
| J2 | Lifecycle and recovery | Partial | P07, P11 | [Record staging](spool.md) verifies deterministic prefixes and recovers an interrupted append in isolation. Connect jobs to the stage. Pause, restart, resume, cancel, duplicate and view history. Recover each injected failure exactly once. |
| J3 | Resource management | Partial | P07, P13 | [Pool](scheduler.md) checks CPU caps, active jobs and transient reservations. Batches reserve estimated resident memory and limit writers. Measure RAM, compression and disk limits. |
| J4 | Monitoring and configuration | Partial | P07, P12 | [Benchmark](scheduler.md#terrain-benchmark) reports aggregate terrain progress and throughput. Verify counters after resume, intervals, silent mode, JSON and config reload. |
| J5 | Parallel generation within one job | Partial | P07, P09, P11, P13 | [One region](scheduler.md) matched all terrain arrays across 1, 2 and 4 workers with actual overlap. Verify full saves, recovery and [single-world scaling](performance.md#single-world-scaling). |
| I1 | CLI and egui feature equivalence | Partial | P01, P12 | Current commands share [typed requests](../../src/action.rs). [Command tests](../../src/bin/crabgen-gui/command.rs) cover paths, seeds and settings. [Create](creation.md) covers all nine shapes. [Trim and compact](maintenance.md) and [expansion](expansion.md) share preview, confirmation and recovery. Extend to job control. |
| I2 | Background process and local IPC | Unimplemented | P07, P12 | Second terminal reconnects and controls jobs. Disconnect is harmless. Other users and incompatible clients are rejected. |
| M1 | Read-only inspection and verification | Partial | P04, P05 | [Save tests](../../tests/saves.rs) cover metadata, negative slots, missing and incomplete terrain. [Dimension verification](../user-guide/commands.md#inspect-and-verify) reads all three native stores. [Inventory and scan](inspection.md) stream multiple diagnostics, distinguish unknown slots from missing data and check all three stores. The frozen pilot had all 1,024 selected terrain records. Broaden malformed-input fixtures. |
| M2 | Trim | Partial | P05, P06 | [Region group transactions](journal.md) preview and delete explicit full slots, reject stale plans and restore interrupted writes. [Multi-region tests](maintenance.md) cover inside, outside, inclusive inhabited time, missing fields and interrupted checkpoints. [Stock copy](maintenance.md#stock-copy-trial) removed 65 records with 3,916 retained. Verify stock regeneration. |
| M3 | Compaction | Partial | P03, P05 | [Single-region editing](anvil-library.md#single-region-editing-in-the-current-crate) retains compressed payloads, timestamps and sidecars through compaction and interruption tests. [Group recovery](journal.md) covers all three stores. [Multi-region plans](maintenance.md) bind a reviewed dimension and recover committed prefixes. [Windows stock copy](maintenance.md#stock-copy-trial) reclaimed 12,288 bytes without changing retained streams. Repeat on Linux. |

## Deferred work

| ID | Capability | Status | Milestones | Evidence for future support |
|---|---|---|---|---|
| W6 | [Convenience exports](version-support.md#deferred-exports) for Fabric, Paper, Folia and Canvas | Unimplemented | Unscheduled | Verify each export opens, retains the generated data and survives a save and restart in the receiving software. |

## Cross-cutting release requirements

| Area | Evidence required | Delivery |
|---|---|---|
| Reusable storage | Independent [Anvil consumer](anvil-library.md), codec fixtures, integrity and recovery tests, packaging and license review | P02–P03 |
| Version extensibility | Another test provider registers without editing common generation loops, interfaces or storage | P01, P04 |
| Generation accuracy | [Density and saved biome values](density-26.4.md), [terrain with carving](terrain-26.4.md), [heightmaps](heightmaps.md), [starts](starts.md) and [pieces](pieces.md) for eight sets, [mineshafts](mineshafts.md), [mineshaft block placement](mineshaft-blocks.md), [ocean monuments](monument-blocks.md), [igloo and spring template placement](template-blocks.md), [shipwreck and cold ruin placement](marine-blocks.md), [template entities](template-entities.md), [trial chambers](trial-blocks.md), [mineshafts with rooms](neighborhood.md#interleaving-mineshafts), [six jigsaw families](jigsaw.md), [strongholds](stronghold.md), [mansion and stronghold save trials](decorated.md#woodland-mansion-and-stronghold), [portals](portals.md), [mansions](mansions.md), [fresh references](structure-inputs.md), [placement rules](decoration.md), [ores, ice-cave sequences, disks, springs, lakes, freezing, magma, simple blocks, geodes, block columns, monster rooms, icebergs and blue ice on real terrain](neighborhood.md), [unfiltered features with mineshafts and monuments on both pilot squares](neighborhood.md#unfiltered-biome-feature-replay), [initial population attempts](population.md), [initial creature groups](population-rules.md), [scattered structures](scattered-blocks.md), [ancient city, outposts and trail ruins](relic-blocks.md), [sculk in a frozen city comparison](decorated.md#ancient-city-and-deep-dark) and [fresh lighting](light.md) checked in the normal Overworld. All 18 normal Overworld sets have initial layout support. All [normal Overworld feature roots and nested terminals](neighborhood.md#normal-overworld-feature-coverage) have dispatch paths. Still require more natural structure comparisons, order analysis and full saved-world qualification across profiles. | P08–P11, P13 |
| Repeatability | Compare deterministic fields across workers, job mix, resume, tiles, builds and platforms under equivalent inputs and history. Test each observed order against [vanilla](specification-1.0.md#generation-correctness). | P07–P13 |
| Packaging | Headless and desktop artifacts tested on Windows and Linux x86-64 without server processes or development runtimes | P12–P13 |
| Performance | [Live latency and tick impact](performance.md#live-exploration) from the first player trial. Separate [offline workloads](performance.md#workloads), memory and disk behavior, fairness and measured scaling. | P09–P11, P13 |

## Chunky workflow coverage

Use [Chunky commands](https://github.com/pop4959/Chunky/wiki/Commands),
[configuration](https://github.com/pop4959/Chunky/wiki/Configuration) and
[task semantics](https://github.com/pop4959/Chunky/wiki/Tasks) as the comparison
checklist. Compare user outcomes independently of plugin command syntax.

| Chunky workflow | CrabGen equivalent | IDs |
|---|---|---|
| World, shape, center, radius, corners, spawn, world border, selection | World path and dimension plus a reviewable selection. Use coordinates where a server plugin would use player location. | W1, W3, S1–S4 |
| Start, pause, continue, cancel | Individual and global controls with persistent jobs. Cancel keeps committed chunks. | J1, J2 |
| Progress, quiet, silent, reload | Status, interval controls, silent output and validated config or job reload | J4 |
| Trim | Preview and confirmed inside or outside removal, optional inhabited-time threshold | M2 |
| Existing world | Fill gaps and verify existing records. No forced gameplay loading of complete chunks. | W5, M1 |
| Pattern | One internal Hilbert traversal. Alternate patterns and CSV traversal are explicitly excluded. | S3 |

Use the status vocabulary in [AGENTS.md](../../AGENTS.md). For a verified row
link the test or report and list any unverified combinations. Keep observed
vanilla variation distinct from a known CrabGen divergence.
