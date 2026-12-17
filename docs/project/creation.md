# Experimental fresh Overworld creation

The [user workflow](../user-guide/README.md#create-a-test-world) and
[`create` command](../user-guide/commands.md#create) use the same
[typed action](../../src/action.rs). [Creation](../../src/create.rs)
accepts one new normal Overworld on Java 26.4. It cannot edit, adopt
or resume an existing destination.

## Execution

The CLI and egui resolve the seed before submission. The desktop
remembers a random choice so that rerendering or copying the command
does not draw a second seed. Validate the square, display name and
dependency bounds before filesystem work. A 512-block square can touch
33 chunks on a misaligned axis. Reject anything over 32 per axis until
a tiled implementation preserves neighbor semantics.

Use the [bounded decorated pipeline](decorated.md) with a single CPU
budget. The live path uses [spawn selection](spawn.md#live-spawn-on-a-bounded-square),
refuses missing linked structure placements and reports preparation,
terrain, ordered decoration rows, lighting and neighbor encoding.
The cache must include reports. World generation requires no server
or Java process. Preparing the cache currently requires separate tooling.

## Storage and cancellation

The [writer](../../src/create/storage.rs) is for fresh saves on a trusted
local filesystem. The output parent must exist and support hard links.
Do not open the destination or change its ancestors while a job is active.

1. Create the final directory exclusively. This reserves the name against
   another creator. Refuse existing directories, files and symlinks.
2. Use a temporary subdirectory for the seed, chunk bounds and structure
   flag. Flush this record and exercise hard links before scheduling.
   The existing `tempfile` dependency is used here with default features
   disabled. It owns only the newly allocated staging subdirectory.
3. Hold the bounded area in memory. Write each region in one pass,
   including the supporting ring records. Finish each writer and sync
   both metadata documents.
4. Compare every decompressed record, including partial chunks and
   external streams, against the encoded bytes. Use the stopped-save
   verifier to check the metadata, full target coverage and record schemas.
5. Check cancellation once more. Create each target subdirectory exclusively
   and install only the known payload files using hard links that refuse
   replacement. Link sidecars before regions, then generation settings
   and finally `level.dat`. Ignore late cancellation once publishing starts.
   Successful reports count full and partial chunks separately.
6. Drop temporary links. On a normal earlier error remove the reservation
   only if empty. A crash or late I/O error may leave an incomplete
   directory. Do not promote it on startup or retry into that directory.

This boundary prevents accidental overwrites and ordinary partial
publication. It does not provide a multi-file power-loss transaction,
checkpoint recovery, protection against hostile local directory swaps,
or an existing-world lock. Those remain in the [roadmap](roadmap.md).

## Tests and evidence

Run the workspace checks and prepare the [cache](version-data.md) with
reports. Set `CRABGEN_DATA` to its path before the following additional tests.

```sh
cargo test --release --locked -p crabgen --lib decorated::tests:: -- --include-ignored --test-threads=1
cargo test --release --locked -p crabgen --lib create::tests:: -- --include-ignored --test-threads=1
```

The seed-zero cancellation test stops immediately before publication,
reuses the released path, regenerates and verifies 16 full and 84
supporting chunks. Normal tests cover duplicate reservations, an existing
empty folder, a late conflicting level file, an unrelated file left in
the reservation and a corrupt supporting region.

For manual end-to-end checks run the two examples in the [command
reference](../user-guide/commands.md#create). To repeat the independent
audit use a second fresh output for each seed. For the checker, create a
new parent named `test/runs/decorated-dev/run-<number>-<number>` and set
the destination to its absent `world` child. Supply
`--name "CrabGen decoration probe"`, change the worker count to two and
keep the rest of the generation options. Follow the [stock restart
procedure](decorated.md#reproduction) using the second output as the
source and the first as the reference. Never launch stock on the originals.

On Windows x86-64, four workers generated and verified 1,024 full
targets and 420 supporting chunks for each 512-block case. Seed zero
used climate spawn (−32, 69, 0). Seed 12345 used a center search near
(16384, 16384) and found (16384, 65, 16384). The individual runs took
27.88 s and 28.48 s. They include preparation, storage and readback
under concurrent development load. These are functional checks.
See the [frozen comparisons](decorated.md#integrating-villages-and-abandoned-camps)
for remaining block and entity differences.

Two-worker CLI runs produced identical decoded target records to the
four-worker runs for both seeds. Both marked copies retained every
counter and the global spawn on two stock launches with adjacent terrain
generation. After the second launch vanilla had changed 870 block states
for seed zero and 5,475 for seed 12345. A separate 64-block run with
structures disabled passed both `inspect` and `verify`. None of these
tests includes a player joining or a dimension change.
