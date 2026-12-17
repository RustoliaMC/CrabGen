# Filling empty region slots

`save::append` publishes a bounded group of Java 26.4 generation results
into a stopped world. Generation and neighborhood planning remain the
caller’s responsibility. Generate from the settings of the locked world.
Take an independent backup and keep the game, server and third-party
editors stopped throughout.

## Caller contract

1. Acquire a [writer session](../../crates/crabgen-app/src/save/session.rs). Resolve a previous
   [world journal](journal.md) using the operation that owns its checkpoint.
   A [maintenance checkpoint](maintenance.md) must be retired before expansion.
2. Supply one to 1,024 borrowed `decorated::Record` values, one per absolute
   chunk coordinate, all in one region and dimension. The records contain
   named uncompressed NBT. The caller supplies the raw Anvil timestamp
   in Unix seconds. The plan borrows the proposed records through publication.
3. Call `append::Plan::new(&session, dimension, records, timestamp, &stop)`.
   For a known generator-owned partial transition call
   `Plan::with_baselines(&session, dimension, records, baselines, timestamp, &stop)`.
   Baselines are consumed during comparison. Supply independent previous
   generator output bound to the same world and generation revision.
   Reading the destination and treating it as its own baseline would defeat
   protection against changes.
4. Check `plan.summary()` or `plan.masks()`. Each mask has 32 local Z rows
   with bit zero at local X zero. `plan.token()` binds the original world and
   physical inventory, classifications, timestamp and proposed write bytes.
5. Call `plan.apply(&mut session, &stop)`. A successful all-skipped request
   returns `None` without creating any transaction files. On `Some(receipt)`,
   persist the transaction ID, plan token, exact masks and progress in the job
   checkpoint before calling `receipt.acknowledge(&mut session)`. On an error,
   check recovery before admitting another transaction.

| Existing terrain | Result |
| --- | --- |
| Absent across all stores | Insert the generated records. |
| Full | Leave all stores untouched at this slot even when proposed bytes differ. |
| Partial, identical to the proposed records | Skip without changing timestamps. |
| Partial, different from the proposal | Require a matching independent baseline and a strictly later supported stage. |
| Unsupported, incompatible or damaged | Stop before publication. |

Existing partial comparisons cover decompressed terrain, entities and POI,
including optional record presence. The supported progression is
`minecraft:structure_starts`, `minecraft:noise_biomes`, `minecraft:terrain`,
`minecraft:initialize_light` and `minecraft:full`. An identical
known partial can be skipped without a baseline. A caller cannot replace a
full chunk by supplying a baseline. New optional payloads are written only
when supplied. Omitted payloads leave prior optional records intact.
Unselected full and partial neighbors keep their raw streams, timestamps
and external storage. Existing regions can be repacked. The operation
does not update level metadata, exported player data or other dimensions.

## Publication and interruption

Existing files use the [Anvil editor](anvil-library.md). New files are
written in the world journal workspace and reopened for byte and timestamp
checks. New streams use zlib and can spill into external MCC sidecars.
The world decision covers all three stores, including newly created headers.
Every changed original remains available through a rollback link. New files
are installed using non-overwriting hard links, sidecars before headers.
Recovery restores original headers before removing newly introduced
sidecars. A newly created header is removed before its new sidecars.

A successful receipt has `Operation::Append`, `appended` masks and verified
before/after logical sizes. Existing region and record counts describe the
input inventory. Use the masks for inserted, promoted, skipped-full and
unchanged-partial counts. Replay is keyed by receipt ID. Recovery never
starts another generation request.

A cancelled or interrupted initialization may leave empty native directories
and permanent Anvil lock infrastructure. Existing metadata stays unchanged.
Filesystem and sync assumptions are the same as the world journal, including
the Windows limitation on directory flushes. This layer verifies storage
compatibility. It cannot establish vanilla correctness of an arbitrary
caller’s generated blocks, lighting, entities or cross-chunk effects.

## Tests

```text
cargo test --locked -p crabgen-app --lib save::journal::append -- --include-ignored --test-threads=2 --nocapture
```

Tests use disposable worlds and include fresh stores, foreign full chunks,
verified partial transitions, malformed data, stale plans, reopened receipts,
large external streams and failure injection. Separate journal and
maintenance suites cover compaction, trimming and interrupted checkpoints.
