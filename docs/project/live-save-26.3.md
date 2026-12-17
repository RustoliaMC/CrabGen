# Stopped Java 26.3 saves for live generation checks

Use the [vanilla controller](../../test/vanilla/vanilla.py) to create fresh
reference saves with an unmodified server. This measures full chunks after
loading and saving. The separate [terrain probe](terrain-26.3.md) captures
the earlier terrain stage before decoration, player activity or game ticks.
Keep the two comparisons separate.

## Prepare the reference

Use the [Python environment](testing.md#set-up-the-python-tools) and Java 25.
Set `JAVA_HOME` or pass the absolute executable path via `--java`. Put the
official 26.3 dedicated server at `test/vanilla/vanilla26.3server.jar` or
pass `--jar`. Keep JARs, trial worlds and logs local. The controller checks
the selected [release pin](../../test/vanilla/prepare_data.py) before
running Java or creating an output directory.

| Release | DataVersion | Full chunk status field | Biome entries per section | Biome entries per Overworld chunk |
| --- | ---: | --- | ---: | ---: |
| 26.3 | 5023 | `Status` | 64 | 1,536 |
| 26.4 (default) | 5136 | `status` | 4,096 | 98,304 |

Both store 4,096 blocks per section. Each 26.3 biome entry represents a
4 × 4 × 4 quart cell. Count a changed entry once. Computing the biome
seen by a player at a particular block also needs the zoom algorithm
and neighboring biome cells.

## Run a pair of frozen trials

Run from the repository root. Use `--accept-eula` only after accepting
the [Minecraft EULA](https://www.minecraft.net/eula). The controller records
acceptance in each isolated trial directory. Use a new output directory on
each run. Vanilla starts one process at a time on loopback with a 3 GiB
heap limit. Each trial has a fresh world.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 12345 --center 16392 16392 --side 16 --processors 1 --modes frozen frozen --compare --out test/runs/live263/mounted-pilot --accept-eula
```

The command requests exactly chunk (1024, 1024), blocks 16384 through
16399 inclusive on each horizontal axis. The mounted Rustolia control
uses a normal Overworld with this seed and structures disabled. For a
512 × 512 sample, change the center to `--center 16384 16384`, the side to
`--side 512` and use a different output path. That selects chunks
1008 through 1039 inclusive on both axes.

The default remains 26.4 with structures enabled. `--structures` enables
them explicitly. `--no-structures` sets `generate-structures=false` before
the first launch. The [other trial options](testing.md#run-fresh-trials)
continue to apply. Omitting `--modes` runs normal, frozen, frozen, normal.
A processor count changes the JVM's reported processor budget. It
cannot guarantee a fixed scheduling order.

## Audit stopped runs

```powershell
.\.venv\Scripts\python.exe test/vanilla/compare.py test/runs/live263/mounted-pilot
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -v
```

The first command reruns the same audit as `--compare` after all servers
have exited and writes `comparison.json`. It validates the release, JAR
hash recorded in `plan.json`, level and generation DataVersions, seed,
preset, structure flag and any recorded difficulty. Older plans default
to structures enabled, the normal preset and the Overworld. The comparator
validates each requested chunk's status, coordinates, section range and
palette resolution, plus the release of any entities and POI records.
The 26.3 trial uses the dimension-local `region`, `entities` and `poi`
stores below `world/dimensions/minecraft/overworld`. The second command
includes synthetic tests for both layouts without starting a server.

A failed launch, missing chunk or incompatible input stops the audit.
Field differences between valid trials are reported in the JSON. A
successful command alone does not establish equality. Inspect the
per-trial `run.json` and `console.log`, plus the field counts and
coordinates in the comparison.

## Observed stock results

The two frozen trials above used Java 26.3, DataVersion 5023, seed 12345,
easy difficulty and one reported processor. Both reached full status at
(1024, 1024), with game time 1 before and after the measured work.
`LastUpdate` was 1 and `InhabitedTime` was 0. The paired audit found zero
differences across 98,304 block states, 1,536 quart biomes and every other
compared field. This is evidence for one requested chunk in two runs.

Both saved chunks contained four live heightmaps, sky light arrays in
sections 3 through 6 and block light arrays in sections −4, −3 and 1.
The 24 `PostProcessing` lists were empty. Each save included the following
scheduled work with priority 0.

| Queue | Block or fluid | Count | Saved delay in ticks | Location |
| --- | --- | ---: | ---: | --- |
| Fluid | Water | 1 | 0 | (16397, −49, 16392) |
| Fluid | Water | 1 | 5 | (16385, 22, 16397) |
| Block | Gravel | 8 | 2 | Y 42, X 16397–16399 and Z 16386–16390 |

Neither save had a block entity, entity-store slot or POI-store slot for
the target. Both structure starts and references were empty. Frozen game
time still permits queued work to be recorded during generation and loading.

### Repeated 512-block squares

Run the pilot command with `--center 16384 16384 --side 512` and use
a fresh directory for each processor count. Keep the same seed, normal
preset, easy difficulty, frozen mode and disabled structures. Each trial
requested four batches of 256 chunks in the same order. The game clock
stayed at 1 for the measured interval in all four trials.

| Reported JVM processors | Block differences between runs | Affected chunks | Quart biome differences | Different sky light chunks | Different block tick queues |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 18,731 | 169 | 0 | 92 | 59 |
| 2 | 27,881 | 205 | 0 | 142 | 66 |

Each pair compared 100,663,296 block states and 1,572,864 biome samples.
The two-processor pair included 1,924 air-to-snow changes, 1,869 in
reverse and 1,055 diorite-to-granite changes. In contrast, the target
(1024, 1024) had identical pre-edit client fields across the single-chunk
pair and both square pairs. See the [Rustolia comparison](rustolia-26.3.md#compare-the-packet-and-owner-with-stock).

Freezing game ticks and reporting one available processor to Java still
allow differences in complete saves. One pair per setting cannot establish
a causal effect of worker count. The black-box controller observes no
internal feature order. Keep each trial independently and compare
observable placement histories with an isolated probe.

## Compare with a mounted player session

Use each frozen reference separately. Vanilla acknowledges `tick freeze`
before force-loading the requested area. Zero elapsed game ticks
refers to that measured interval. Startup, activation, loading neighbors
and shutdown can still affect what reaches disk. A player join, forced
tickets and a mounted preview can expose different generation histories.

Compare the target's decoded block states and properties, all quart
biomes, available heightmaps and ordered post-processing lists. Preserve
repeated offsets and distinguish scheduled fluid or block ticks. Compare
the pre-edit resident snapshot separately from the saved and rejoined
chunk. Record deliberate player edits, block entity changes and lighting
differences rather than silently masking coordinates. A server save
contains no client packet capture. Packet delivery, ownership callbacks
and reload behavior require the independent Rustolia session evidence.
