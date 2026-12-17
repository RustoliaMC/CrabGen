# Integration contract qualification on Java 26.3

The [public contract](integration-contract.md) defines host obligations.
The [reference consumer](engine.md#reference-consumer) is the shortest
installation check. The evidence below covers the isolated Rustolia
integration. It does not qualify a full generator or any upstream branch.

## Contract 0.2 engine checks

The [0.2 source](https://github.com/RustoliaMC/CrabGen/commit/6ef06cb1c4b2497dff609b6e00a6cb8fd7378382)
introduces [stricter input validation](integration-contract.md#upgrading-from-01-to-02).
The Windows x86-64 engine checks at that revision used Rust 1.100.1.
The engine, provider, reference consumer and test changes were local
during the first run and committed together at that revision. Neither
a server nor Rustolia is required for these checks.

| Compiled engine providers | Passed, including doctests |
| --- | ---: |
| None | 7 |
| Java 26.4 | 8 |
| Java 26.3 | 32 |
| Both | 34 |

The individual and combined provider runs included the local cache-backed
tests. All 18 selected provider activation tests passed separately.
The boundary tests check both corners and admit only sources with
generatable receivers. The light test rejects 16 and 255, distinguishes
a missing sample and exercises the valid levels 12 and 15.

A new Cargo workspace outside the CrabGen workspace then compiled and ran
the unchanged reference source against that **published Git revision**.
Cargo resolved only `crabgen-engine` directly, using `java-26-3` without
defaults. Both terrain outputs and the delayed gravel request matched
the [example transcript](engine.md#reference-consumer). This check
establishes consumer compatibility independently of host qualification.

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
or unsupported work. The activation adapter preserves unexpected engine errors
in the I/O error chain. At this pin the shared input cache still converted
failed terrain and structure loads to strings and retained failed entries. Rustolia still does the final registry and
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

## Follow-up adapter measurements

The first local run with [9c319b1](https://github.com/RustoliaMC/CrabGen/commit/9c319b1d02d116aed787e9d1947768b86523c454)
used Rustolia `be68e2f1ed0ff674594e19ef5fbb2ca6fe62a477` with edits for
the engine pin and cache diagnostics, stream queue sampling, mounted
block tick dispatch and the live tests. The executable was built before
adding the replacement and rock controls to the unit suite. The
[qualification procedure](#reproduce-the-qualification) and compilation
settings were unchanged. A host library test build overlapped part of
the run. Keep these results separate from clean published runs.

| Request | Median | p95 | Peak queued jobs |
| --- | ---: | ---: | ---: |
| Cold player to target packet, structures off (5) | 1.623 s | 1.772 s | 2–3 at delivery |
| Cold chamber login, structures on (1) | 8.699 s | Single observation | 4 at delivery |
| Serial owner callbacks (9) | 307 ms | 1.261 s | 1 |
| Concurrent owner callbacks (9) | 948 ms | 1.147 s | 8 |

The stream sample counts accepted terrain and plugin requests until first
pickup. Direct handoff counts as one. A fast receiver can take work
before the sample. Waiting for tile ownership or final installation is
outside this measure. Serial completion took 3.511 s and concurrent
completion took 1.147 s. Peak working set across live processes was
403.4 MiB for the largest process. The six cold region observations
ranged from 16.45 to 20.02 ticks per second and 0.042 to 0.914 ms per tick.
The cancellation callback took 1.089 s. The replacement and shifted
owner check took 1.608 s, including intervening work.

All 11 live tests passed and reproduced the six mounted comparisons.
The chamber still had 18 stable differences, eight absent gravel requests
and four differently ordered entity lists. All 36 entity records matched
by position at both login and rejoin. These runs do not change the
[vanilla comparison](#java-comparison).

### Corresponding host changes

The following commits on `feat/crabgen-263` identify the changes in
the tested tree. Every one pins the same
[engine revision](https://github.com/RustoliaMC/CrabGen/commit/9c319b1d02d116aed787e9d1947768b86523c454).
No changes were requested on upstream Rustolia.

| Rustolia commit | Scope |
| --- | --- |
| [424d997a5fb9370ec56c3b7d09609860b993168e](https://github.com/RustoliaMC/Rustolia/commit/424d997a5fb9370ec56c3b7d09609860b993168e) | Pin, preserved cache error chain and queue measurements |
| [a368565808d72bfa28f99cd1ef6cc91dc5db97e3](https://github.com/RustoliaMC/Rustolia/commit/a368565808d72bfa28f99cd1ef6cc91dc5db97e3) | Mounted water and bubble dispatch and guarded schedule checks |
| [f41a3f16a7ce53b7d1f4a5b426e90a0aecf01d0f](https://github.com/RustoliaMC/Rustolia/commit/f41a3f16a7ce53b7d1f4a5b426e90a0aecf01d0f) | Replacement of an east receiver after a real two-owner result reaches the admission queue |
| [1924a04202db6701c33ef645b3ad50746af70e16](https://github.com/RustoliaMC/Rustolia/commit/1924a04202db6701c33ef645b3ad50746af70e16) | [Rock order comparison](feature-order-26.3.md#lower-rock-control) using two independently observed histories |

The local library test build used all four sets of changes over
`be68e2f1ed0ff674594e19ef5fbb2ca6fe62a477`. It passed 80 selected cases,
then the expanded 82 including the two 512 × 512 terrain controls
and stage benchmark. The replacement and schedule checks also passed
three additional times in fresh runs. The recorded order cases used the
actual private observations, including the 61-row underground comparison.
The separate [host audit](engine.md#record-a-host-test) confirmed a clean
published host at the last revision with the expected locked provider.
The tool checkout was `3e8c5a20e86c2590fae14659412146838da76306`.
The audit alone cannot establish how a binary was built.

In the [replacement control](https://github.com/RustoliaMC/Rustolia/blob/1924a04202db6701c33ef645b3ad50746af70e16/CRABGEN.md#replacement-after-activation-planning),
the original group would have produced four source block requests and
six east water requests. A competing edit landed on the replacement
before dispatch resumed. The stale group changed neither queue, consumed
no marks and preserved the edit through the retry and checkpoint.
This controls ticket timing explicitly. The separate player and shutdown
checks exercise normal live demand.

The Rustolia fixture corresponding to the [clocked stock control](scheduled-ticks-26.3.md)
exposed an unguarded block pass in a local regression test over
`1646aad23e0237cb2d529ee7faa1cee51015765e` with the history and stream instrumentation
present. At the updated pin, a missing dispatcher and a neighboring
writer both protected the prepared requests. The upper bubble and outlet
changed at tick 5, with no replay on restart. This host revision still
retained supported gravel and sand which Java consumed at tick 2.
That discrepancy belongs to the [host execution issue](https://github.com/RustoliaMC/CrabGen/issues/222).

### Whole owner square

A 32 × 32 owner run at X and Z 1008 through 1039 used the same local
live test executable built before the publication of the four commits
above. The host checkout was clean at `1924a04202db6701c33ef645b3ad50746af70e16`
during this run. The [comparison](square-26.3.md) used the
structure-free seed 12345 square and four corresponding frozen Java
trials. The four direct owner passes bypassed the streaming queue.

All 1,572,864 quart biomes matched. Of 1,024 owners, 386 were identical
across the five measured fields to every trial and 130 agreed with
observed variants. Another 303 differed where stock was consistent and
205 had differences outside the observed variants. There were 37,755
stable block differences, 1,593 unobserved block variants and 18,425
remaining marks on 94 owners. The aggregate 516 matches and mark counts
repeat the pre-contract control. This is a parity baseline, independent
of interface acceptance.

### Published host repeat

A separate repeat linked a fresh live test executable on clean
Rustolia `1924a04202db6701c33ef645b3ad50746af70e16` against the existing
host library built from the corresponding local production sources
described above. This was an incremental check. The reused library
predates the two test-only additions. The before and after audits
agreed on the engine pin `9c319b1d02d116aed787e9d1947768b86523c454`,
one 26.3 provider, no default features and no local Rustolia edits.
The tool checkout at `3e8c5a20e86c2590fae14659412146838da76306`
had documentation edits to this report, the integration specification,
roadmap and feature matrix. The CrabGen workspace checks ran concurrently.

All 11 live tests and six queue comparisons passed again. The chamber
reproduced all 36 entity records by position before and after restart
and the same ordering and parity differences. The five structure-free
cold packet latencies had median 1.722 s and p95 2.199 s. The cold
chamber packet arrived after 9.163 s. The nine simultaneous owner
callbacks completed in 1.238 s with a sampled peak of seven jobs in
the stream queue. The serial control took 3.287 s with one queued job.
The cancellation callback took 957 ms. These observations are separate
from production performance qualification.

## Contract 0.2 on Rustolia

Both the manifest and lockfile pinned the [0.2 engine](https://github.com/RustoliaMC/CrabGen/commit/6ef06cb1c4b2497dff609b6e00a6cb8fd7378382)
with only `java-26-3`. The library test run started on
`bceb00c0d3bee7d9be2dbd7b65abfa0d4003507b` with local changes to the
manifest, lockfile, host documentation, input cache, activation errors
and three replay controls. The [adapter changes](https://github.com/RustoliaMC/Rustolia/commit/97de7aeaf0a018ceac4350c02d3c31f56bf0a043)
and [test controls](https://github.com/RustoliaMC/Rustolia/commit/d5d1bbfa0431daebc3c7efb8fd3a731aff14902e)
were committed after the run. The Windows library selection passed all 95
tests, including both 1,024-column terrain controls, the
[three chamber pairs](trial-window-26.3.md#chamber-order-controls),
[forest histories](feature-order-26.3.md#recheck-both-recordings-with-generation-heights)
and the [spruce replay](square-26.3.md#replay-with-the-shared-host-window).
The spruce comparison still has 54 block differences before activation.

A failed load now retires its entry from each in-flight cache. Concurrent
waiters observe the same typed engine cause through `Error::source()`.
A later request can recompute and cache the coordinate. The host
classifies an out-of-range light sample as a caller error. All five
selected cache and invalid light checks passed five consecutive times.
These tests exercise retry safety without authorizing an automatic retry.

The production library and player executable then used a clean, published
Rustolia checkout at `d5d1bbfa0431daebc3c7efb8fd3a731aff14902e`.
No Rustolia integration changes were pending. The local CrabGen working
tree changed during that run as tests and feature recovery work proceeded.
The host resolved its engine from the pinned Git dependency throughout.
The [host audit](../../test/integration/host_audit.py) checked both checkouts
before the build and after the comparisons.

All 11 live tests and six mounted comparisons passed. The two
structure-free nine-owner windows matched every block, biome and queue.
The structured window still had 18 stable block differences, eight
missing gravel requests and four different block entity list orders.
All 36 block entities matched by position on both visits. The
two-source experiments do not change live order.

| Request | Median | p95 | Peak queued jobs |
| --- | ---: | ---: | ---: |
| Cold player to target packet, structures off (5) | 1.647 s | 1.828 s | 1–5 at delivery |
| Cold chamber login (1) | 8.658 s | Single observation | 2 at delivery |
| Serial owner callbacks (9) | 342 ms | 1.193 s | 1 |
| Concurrent owner callbacks (9) | 1.006 s | 1.208 s | 8 |

Concurrent callbacks completed in 1.208 s versus 3.396 s serially.
A running cancellation reached its rejected callback after 812 ms.
The largest observed host process working set was 372.2 MiB. The first
five-second tick samples for the structure-free cold joins ranged from
16.01 to 20.52 TPS. Some snapshots included only eight region ticks.
The same diagnostic compiler settings were used as above, with short
single-job engine checks overlapping part of the run. These figures
cannot establish a sustained throughput or tick budget.
