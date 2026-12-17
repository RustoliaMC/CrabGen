# CrabGen vanilla pilot · Minecraft Java 26.4

**The requested chunks generated while gameplay was frozen. Repeating the same requests still produced different blocks.** All six fresh saves contained the 1,024 requested chunks at `minecraft:full`. In each frozen trial the game clock stayed at tick 1 through generation and the final flush.

## Setup

- Official 26.4 server, DataVersion 5136, OpenJDK 25.0.1 on Windows. The supplied JAR matched Mojang's 26.4 server SHA-1 `61082a6d523bb729ae1e775a0c3c74bdee576c27`. The controller pins SHA-256.
- Seed 12345, default Overworld with structures. Both axes run from 16,128 through 16,639 blocks inclusive, or chunks 1008 through 1039. The square crosses four region files well away from spawn.
- Each trial used a new server directory, 3 GiB max heap, no players and four 256-chunk batches in the same order. We added the second normal trial after the initial three, then did a separate pair with `-XX:ActiveProcessorCount=1`. This JVM hint does not guarantee serial execution.
- Timed batches include console polling and ticket removal. Total includes startup, save and shutdown. These are observations from a correctness test. Startup lag warnings occurred. Avoid treating these durations as a throughput benchmark.

## Trial measurements

| Trial | JVM CPU setting | Game ticks elapsed | Batch seconds | Total seconds | Saved entities in square |
|---|---|---:|---:|---:|---:|
| Normal 1 | Default | 134 | 10.203 | 23.750 | 155 |
| Frozen 2 | Default | 0 | 9.797 | 24.547 | 121 |
| Frozen 3 | Default | 0 | 9.640 | 24.391 | 113 |
| Normal 4 | Default | 133 | 10.171 | 22.891 | 158 |
| Frozen A | 1 | 0 | 31.844 | 50.078 | 120 |
| Frozen B | 1 | 0 | 28.750 | 45.828 | 120 |

## Saved-world comparisons

Each pair compares 100,663,296 block states and the same number of biome values, including air, across Y −64 through 319. State property differences count. Chunk counts below refer to chunks containing at least one differing block state.

| Pair | Different positions | Percent | Affected chunks |
|---|---:|---:|---:|
| Normal 1 vs normal 4 | 30,201 | 0.0300% | 382 |
| Frozen 2 vs frozen 3 | 37,417 | 0.0372% | 307 |
| Normal 1 vs frozen 2 | 39,430 | 0.0392% | 576 |
| Normal 1 vs frozen 3 | 39,594 | 0.0393% | 564 |
| Frozen 2 vs normal 4 | 43,519 | 0.0432% | 556 |
| Frozen 3 vs normal 4 | 39,315 | 0.0391% | 542 |
| Frozen A vs frozen B | 20,605 | 0.0205% | 165 |

All seven comparisons matched on biome values and saved structure metadata. That alone cannot establish parity for the blocks placed by structures. Frozen 2 and 3 also differed in heightmaps (102 chunks), sky light (119), block light (43), pending block ticks (109), pending fluid ticks (20) and block entities (6). The entity type counts differed in two chunks. Even after removing top-level entity UUIDs, eight chunks had different entity lists.

The frozen pair differed in snow, spruce foliage, ice and underground stone variants. A separate scalar read of the region data confirmed andesite at (16143, 16, 16143) in frozen 2 and diorite at the same location in frozen 3. This is independent of palette order.

Across the four default trials, 8,829 positions agreed within each mode and differed between modes. For example, 740 were air in both frozen runs and water with level 8 in both normal runs. The normal saves included 29 and 32 falling-block entities respectively, while both frozen saves had zero. These are candidate simulation effects. Two repeats per mode cannot isolate causation from ordinary run-to-run variation.

## Consequences for CrabGen

Use frozen vanilla to reduce post-generation changes. Keep normal vanilla as the end-to-end baseline. Test Rust determinism independently across worker counts. Preserve vanilla mismatches for investigation rather than adopting a blanket tolerance. One vanilla save cannot serve as a universal exact reference for this workload. The cause of the variation remains open. A useful follow-up is a repeated fixed-order, one-chunk-at-a-time request sequence with the same seed, separating edge and interior differences. The pilot did not measure long-run ticket retention or peak memory.

## Evidence

- [Default processor count](../../test/results/pilot.json)
- [One reported processor](../../test/results/onecpu.json)
- [Reproduce the comparison](testing.md)

These summaries omit local launch commands and per-chunk diagnostics.
For a detailed report, run the experiment with `--compare` and open
`comparison.json` in the output directory you chose with `--out`.
