# Contract 0.1 qualification on Java 26.3

The [public contract](integration-contract.md) defines host obligations.
The [reference consumer](engine.md#reference-consumer) is the shortest
installation check. The evidence below covers the isolated Rustolia
integration. It does not qualify a full generator or any upstream branch.

## Revisions under test

| Scope | CrabGen | Rustolia | Local changes |
| --- | --- | --- | --- |
| Pre-contract control | [10611aa](https://github.com/RustoliaMC/CrabGen/commit/10611aa296e8d83b00310d20d9f1dac0adb00769) | [4f3c5e7](https://github.com/RustoliaMC/Rustolia/commit/4f3c5e7fd63f5a49683acb8dff5b8b4cc21fa626) | Local water adapter, lock and five tests over `877ba35e978e6330399eb906ac867b8157f3ef89`, committed as linked after testing. |
| Contract tests and reference executable | [cab770c](https://github.com/RustoliaMC/CrabGen/commit/cab770c45538435ad8005f3182e1f5966b0cc81d) | None | Ran on the working tree committed as linked. A separate Cargo project used that exact Git pin and a verbatim copy of its consumer source. |
| First published integration | [cab770c](https://github.com/RustoliaMC/CrabGen/commit/cab770c45538435ad8005f3182e1f5966b0cc81d) | [1646aad](https://github.com/RustoliaMC/Rustolia/commit/1646aad23e0237cb2d529ee7faa1cee51015765e) | Built the adapter in the working tree, committed those sources and the test instrumentation, then ran the live binary and library tests from the clean published branch. No upstream merge requested. |
| Admission follow-up | [9c319b1](https://github.com/RustoliaMC/CrabGen/commit/9c319b1d02d116aed787e9d1947768b86523c454) | None | Repeated all engine configurations on the sources committed as linked. Built and ran a second independent workspace against this exact Git revision. |

Exact first contract pair, in the same order as the table.

```text
CrabGen  cab770c45538435ad8005f3182e1f5966b0cc81d
Rustolia 1646aad23e0237cb2d529ee7faa1cee51015765e
```

Both consumers resolved the 26.3 engine through a pinned Git dependency.
The [Rustolia adapter](https://github.com/RustoliaMC/Rustolia/blob/1646aad23e0237cb2d529ee7faa1cee51015765e/src/generation/crabgen.rs)
checks capabilities before creating workers. It uses the bound planner
for fresh groups and previously visible targets. It may defer incomplete
or unsupported work. Unexpected engine errors reach the owning request
through the I/O error chain. Rustolia still does the final registry and
layout conversion, validates holder identities and controls publication.

## Reproduce the qualification

1. [Record both checkouts](engine.md#record-a-host-test) and repeat the
   audit after testing. For older revisions, record `git rev-parse HEAD`
   and `git status --short` in both checkouts.
   Keep the checked lockfiles. Verify `cargo tree --locked -p rustolia --depth 1`
   in the isolated host. Confirm the full Git source and revision in its lockfile.
2. Follow [data preparation](integration-contract.md#installation-and-binding).
   Run `python test/integration/check_dependencies.py` in CrabGen.
   This checks the reference package's direct dependency and the normal
   and build dependencies for each provider choice. It excludes offline
   jobs, Anvil, desktop packages and CLI libraries.
3. Run the [provider checks](engine.md#verification) with all stock captures,
   then the [reference consumer](engine.md#reference-consumer). The ordinary
   tests can run without Minecraft data. The ignored tests need private
   data and same-release controls. Record which set actually ran.
4. Follow the [pinned host guide](https://github.com/RustoliaMC/Rustolia/blob/1646aad23e0237cb2d529ee7faa1cee51015765e/CRABGEN.md)
   to prepare the 26.3 registry and structure inputs. Run the mounted,
   chamber and edge tests with separate fresh output directories and the
   appropriate data for each. Run the [activation and stage tests](https://github.com/RustoliaMC/Rustolia/blob/1646aad23e0237cb2d529ee7faa1cee51015765e/CRABGEN.md#public-engine-contract)
   on a single test thread. Avoid competing writes to the same world.
5. Use the [owner and packet checks](testing.md#live-generation-in-rustolia)
   to compare with independent frozen stock worlds. Keep timings and
   unresolved parity differences separate from contract acceptance.

## Interface and lifecycle checks

The complete local engine test runs on Windows x86-64 passed 25 checks
for 26.3 alone, seven for 26.4 alone and 27 with both enabled. Counts
include doctests and overlap across configurations. The
[public API tests](../../crates/crabgen-engine/tests/contract.rs) exercise
both structure modes and distinguish graph visibility from execution.
The existing caller, structure and feature suites cover concurrent workers,
foreign volumes and starts, supplied references, ordering, incomplete
writer history, cancellation and retry. The standalone consumer also
reproduced both samples when installed in a separate Cargo workspace
with the Git dependency above.

The admission follow-up passed 29 checks with 26.3, eight with 26.4 and
31 with both providers enabled. It adds typed data loading, checked
discovery of adjusting structure IDs and earlier coordinate validation.
The consumer checks the sample before installing it. To migrate a
caller of `DataPack::open_for`, use `open_data` for cache admission and
retain the engine error as a source. Keep `open_for` for inspection
without reports. Existing callers of ordered structure linking can
continue to supply validated unique IDs. For per-start observations
use the [filtering example](engine.md#generating-with-structure-starts).
Neither addition changes the Java profile or the integration version.

All 65 targeted Rustolia library tests passed on the published pair.
They cover rollback of earlier results when a later group fails, the
activation and structure adapters, concurrent generation, admission and
worker reuse. The [stage measurements](#single-worker-stages) used the
same library test build.

All 11 non-square [live tests](https://github.com/RustoliaMC/Rustolia/blob/1646aad23e0237cb2d529ee7faa1cee51015765e/tests/crabgen_live.rs)
passed on the first published pair. The tests include a real player
disconnect during generation, an executor stop with a running carve,
competing loads, a shift to the neighboring ticket, retirement and
replacement of an empty holder, a player edit followed by reload, and
retained-image promotion. Nine concurrent requests across four regions
used 49 underlying terrain inputs. The two overlapping 5 × 5 windows
used 90 terrain inputs and produced 30 decorated destinations. This
demonstrates shared input work. Live decoration still replays source
history per target.

## Java comparison

- All six mounted pilot comparisons passed. The two structure-free 3 × 3
  windows each matched all 884,736 blocks and 13,824 quart biomes,
  without remaining marks. The pilot had 46 block and 107 fluid requests.
  The bubble window had five and 39. Queue order matched the controls.
- The [chamber window](trial-window-26.3.md) retained 18 stable block
  differences and eight missing gravel ticks. All 60 fluid requests,
  structure records and 36 block entities by position agreed. Entity
  list order differed in four chunks. Reopening preserved the records.
- The earlier water control matched at least one of four trials in all
  five measured fields for 516 of 1,024 structure-free chunks. It left
  18,425 marks on 94 owners. The water owner itself matched all four.
  The full square was measured on the pre-contract control.
- A matching saved tick queue establishes its contents and order only.
  Execution after promotion is a separate simulation check.

## Live performance observations

Measurements on the first pair used Windows x86-64, Rust 1.100.1,
a Ryzen 7 5800X and local test data. The host library used release
settings with optimization level 0 and 512 codegen units for Rustolia,
level 1 for dependencies, and debug information disabled. The live test
executable was compiled directly against that library at level 1.
A library test build overlapped part of the sample. These observations
are diagnostics, without a production throughput claim.

| Operation | Samples | Median | p95 |
| --- | ---: | ---: | ---: |
| Cold login to first target packet, structures disabled | 5 | 1.665 s | 1.867 s |
| Serial chunk request to owner callback | 9 | 343 ms | 1.192 s |
| Nine simultaneous requests to owner callback | 9 | 1.008 s | 1.209 s |

Percentiles use nearest rank. The maximum is the p95 for each small
sample. Total time for all nine callbacks was 3.285 s serially and
1.209 s concurrently. A separate cold structure-enabled chamber login
took 9.315 s. At the six cold target observations the rolling region
samples ranged from 17.95 to 20.03 ticks per second and from 0.047 to
0.963 ms per tick. These are short windows during startup. They cannot
isolate the effect of a particular stage.

Stopping the executor during a carve took 831 ms to return the rejected
callback. The holder replacement through a verified shifted owner took
1.655 s including intervening generation and edit checks. Peak working
set across the three live test processes was 377.9 MiB for the largest
process, including the host, registry and workers. This is not a
per-worker allocation estimate.

### Single-worker stages

The [stage fixture](https://github.com/RustoliaMC/Rustolia/blob/1646aad23e0237cb2d529ee7faa1cee51015765e/src/generation/crabgen/shadow/performance.rs)
uses seed 12345 and target (1022, 1029). Each timing excludes correctness
checks, input file I/O and destruction of the result. For warm operations,
three complete iterations precede 41 measured ones. There are nine biome
volumes per iteration. Rates divide the count by total timed duration.

| Timed work | Structures | Calls | Median µs | p95 µs | Calls/s |
| --- | --- | ---: | ---: | ---: | ---: |
| Quart volume | Off | 369 | 11.1 | 17.9 | 84,645 |
| Terrain with supplied volumes | Off | 41 | 15,680 | 21,826 | 59.5 |
| Translate to host volume | Off | 41 | 1,654 | 2,014 | 571 |
| Copy shared volume into private storage | Off | 41 | 13.7 | 34.0 | 55,182 |
| Starts, each owner visited once | On | 289 | 0.5 | 0.5 | 45,191 |
| Starts, chamber owner alone | On | 41 | 5,239 | 5,812 | 187 |
| References with supplied owners | On | 41 | 5.6 | 8.0 | 167,621 |
| References with warm host lookups | On | 41 | 193 | 228 | 5,019 |
| Quart volume | On | 369 | 11.0 | 12.2 | 89,768 |
| Terrain with volumes and links | On | 41 | 26,954 | 36,628 | 35.5 |
| Translate to host volume | On | 41 | 1,654 | 2,136 | 579 |
| Copy shared volume into private storage | On | 41 | 15.2 | 34.1 | 54,026 |

The 289-owner sample contained a single accepted start. Its cost is
visible in the separate chamber row and in overall throughput. Median
time for the mixed set mostly reflects empty owners. Running only this
test in a fresh process gave a 130.3 MiB peak working set. That figure
includes one worker, its bound world, registry, fixture and test binary.
The concurrent nine-request run reported nine active carving workers
at peak. Worker count and queued requests measure different quantities.
