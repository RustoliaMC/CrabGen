# Stopped-world maintenance

`save::maintenance` previews and applies compaction and trimming for one
dimension of a stopped Java 26.4 world. Keep the game, server and all other
editors stopped. Make an independent backup before editing.

## Scope

- `Operation::Compact` visits all existing region groups in the dimension
  and packs retained records. It includes empty files and groups without
  reclaimable space.
- `Operation::Trim` uses a resolved [selection](../../crates/crabgen-app/src/selection.rs).
  `Side::Outside` is the default. `Side::Inside` removes only eligible
  terrain within the selection. Chunk membership uses the same exact
  geometry as planning. The operation never scales coordinates between
  dimensions or adds a generation halo.
- `max_inhabited_time: Some(limit)` includes full terrain with a nonnegative
  NBT long `InhabitedTime` less than or equal to the tick limit. Missing,
  negative and wrongly typed values are preserved and counted as unknown.
  An unfiltered trim does not inspect this field for eligibility.
- Known partial terrain is always retained. Its count covers the selected
  side, or the whole dimension for compaction. Invalid, unsupported and
  orphaned records fail the scan, including records in skipped groups.
  Missing dimensions produce an empty plan. No missing region is created.
- A trim removes the matching entity and POI records and external streams.
  All existing stores in a touched region are compacted together. A store
  that becomes empty keeps its 8 KiB region header. This operation performs
  no regeneration, reference repair or metadata changes.

## Preview and confirmation

Call `Plan::preview(root, dimension, operation, &cancellation)` before
acquiring a writer session. Preview creates no files or locks. Show the
resolved selection, side, limit and backup recommendation with the returned
summary. Logical file sizes include referenced sidecars and exclude
temporary storage, journals, history and filesystem allocation rounding.

`Plan::groups()` is sorted by region Z then X. Each group lists the present
stores, a region coordinate, exact local rows and a group summary. The
canonical MCA path is built from the world root, `dimension.directory()`,
`store.directory()` and `group.region.file_name()`. `group.chunks()`
enumerates victims for trim and occupied terrain for compaction. Summary
`chunks` and `records` count all prior records in touched groups.
`removed_chunks` and `deletions` count the exact subset to be removed.

Present `plan.token()` as 32 bytes or 64 hexadecimal digits. Bind approval
to this digest. It covers the operation, dimension, selection shape, center
and dimensions, side, inclusive threshold, world identity and every
validated group, including skipped groups. An approval cannot be transferred
to a copied world or a different request with the same victim count.

Acquire a [writer session](../../crates/crabgen-app/src/save/session.rs) and call
`plan.apply(&mut session, approved, &stop, on_progress)`. The entire
request is previewed again under lock before the first group. Each affected
group is then independently checked against its own approved token before
publication. Progress callbacks report only checkpointed groups. A cancelled
scan returns an error. After admission cancellation returns the committed
prefix. Compare `completed` and `total` before reporting completion.

## Interruption and recovery

The [world journal](journal.md) handles the active group across all stores.
Maintenance holds one exclusive world session. It records a checksummed
active marker in `.crabgen-maintenance/` before each group, with the
world identity, plan and next group tokens, previous transaction ID and
cumulative progress. A verified receipt is recorded in
`history/<transaction-id>.receipt` before checkpoint advancement. The
history entry also contains the region coordinate, removed rows, counts and
sizes. An identical entry can be replayed. A conflicting entry is never
overwritten. The active marker advances before the world receipt is
acknowledged. Only after acknowledgment is progress reported.

On startup or after a failed apply, check `maintenance::pending(root)`.
Acquire the same world session and call `maintenance::recover(&mut session)`.
Recovery resolves the interrupted group, records any unacknowledged receipt
once and retires the request. Earlier completed groups remain committed.
Review and approve a fresh preview for remaining work. A standalone journal
without a maintenance checkpoint must be recovered by its owning operation.
Preserve conflicting transaction files for investigation. Never delete
markers to bypass a recovery failure.

## Resource limits and checks

Scanning visits existing files, so a large ungenerated area adds no
per-chunk work. The in-memory catalog admits at most 262,144
region coordinates and 1,048,576 physical MCA/MCC files per dimension.
A larger catalog fails before publication. A plan retains group summaries,
masks and digests. Decoded records and full physical inventory hashes are
bounded to one region group. Publication needs temporary disk space for
one compact group and its journals. Immutable history uses one small file
per committed group, including the filesystem cost of its directory entry.

Run the synthetic tests with `cargo test --locked -p crabgen-app --lib save::maintenance`.
They cover inclusive filtering, outside and inside masks, missing dimensions,
stale skipped inputs, compaction, cancellation, receipt deduplication and
interrupted checkpoints. The journal tests separately interrupt physical
publication and rollback.

## Stock copy trial

On Windows x86-64, copy the second frozen 512-block pilot to a disposable
directory. Hash every file. Preview `trim COPY --inside --shape circle
--side 128 --center 16384 16384` and review all four pages. File hashes
were unchanged. The default zero-tick limit selected 60 full terrain
chunks plus five associated records. Confirming the token removed those
65 records and reclaimed 602,112 bytes. A separate reader compared absolute
chunk coordinates, timestamps and compressed streams from each MCA header
against a geometric circle intersection test. All 3,916 retained records
were unchanged. The next preview found zero victims. Reusing the prior
approval failed, and `recover` found no pending work.

For a controlled compaction test on that same copy, append three unused
4 KiB sectors to `region/r.31.31.mca` in the Overworld. A read-only compact
preview predicted 12,288 reclaimable bytes. Confirming it processed eight
region groups and reclaimed exactly that amount. All 3,916 records still
matched. The next preview reported zero reclaimable bytes. These checks
cover physical retention on a disposable save. They do not test subsequent
vanilla regeneration of a trimmed area.
