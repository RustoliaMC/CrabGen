# Checkpointing an existing-world expansion

`save::expansion` binds an ordered collection of
[append plans](append.md) to a stopped Java 26.4 world. Each append plan
covers one native dimension and region. The collection uses a single
dimension, caller-defined order and one writer session. A successful prefix
can be recovered independently of the remaining generation work.

## Preparing a request

1. Keep the game, server and other editors stopped. Take an independent
   backup. Acquire one `save::session::Session`. Check for existing
   [maintenance](maintenance.md), [world journal](journal.md) and expansion
   work before issuing a new request. Use the owning recovery API.
2. Generate the requested chunks and necessary support from the inherited
   settings. Supply the strongest stage needed for each coordinate.
   The [dependency measurements](chunk-dependencies.md) distinguish full
   targets from partial support. If promoting an existing partial, supply
   independently known prior records to `append::Plan::with_baselines`.
3. Pass the session, dimension, a caller-owned 32-byte input digest, the
   ordered append plans and cancellation handle to `expansion::Plan::new`.
   The digest should bind the resolved selection and targets, settings,
   source data hashes, version, seed, generation revision and traversal
   order. This layer treats that digest as opaque. It independently binds
   the original world, native dimension and every append plan token in
   order. Duplicate coordinates, mixed worlds and empty plans are rejected.
4. Review `summary()` and `groups()`. Retain the 32-byte `token()` from the
   approved review. Call `apply(&mut session, approved, &stop, on_progress)`.
   The session, world and all physical inventories are checked again before
   writing the first group. Any required native store directories are prepared
   together. The new directory identities are pinned for every group.
5. Verify `completed == total` before reporting completion. Cancellation
   during admission returns an error. After admission it stops between
   recoverable decisions and returns the completed prefix. Empty store
   directories may remain after cancellation or interruption.

The caller owns generated NBT through publication. The collection stores
borrowed plans and their inventory hashes. Only one group stages its MCA and
MCC output at a time. The transaction layer does not generate a neighborhood
or prove vanilla parity of the caller’s inputs.

## Counting progress

`Progress` contains the input and approval digests, dimension, cumulative
group counts and the same four terrain classifications as each append
plan. The totals include support positions. Use
`group.masks().within(&target_rows)` to count only selected chunks. Local
Z indexes the 32 rows and the low bit is local X zero. For a completed
prefix include the first `completed` groups in their submitted order.
This covers both entirely skipped and physically written groups.

The callback receives `&Progress` after acknowledgment of each committed
group or verification of a skipped group. `last` retains the most recent
physical receipt, including exact masks and transaction ID. It stays
unchanged across skips. An entirely skipped request leaves no expansion
workspace or region journal. Skips before the first publication can be
rechecked without replaying any mutation.

## On-disk sequence

The reserved `.crabgen-expansion/` directory contains a checksummed
`active` checkpoint, private `draft` during updates and immutable
`history/<transaction-id>.receipt` files. Each document is bounded to
1 KiB. A receipt snapshot includes both the full job progress and the
latest physical group result. Filesystem block rounding can exceed the
logical size.

1. Before admitting a group, record the previous completed prefix and an
   expected random transaction ID, region and group token. Flush, sync,
   reread and install this checkpoint. A standalone edit of the same inputs
   cannot supply this independently chosen ID.
2. Use that ID for the [three-store journal](journal.md). Revalidate
   destination identities immediately before staging. Stop on conflicts
   without overwriting changed files. Defer cancellation once publication
   starts.
3. After the inner commit, persist the receipt in history, advance the
   active checkpoint and then acknowledge the inner journal. If interrupted,
   replay compares the exact receipt, so the same changes count once.
4. Remove the active checkpoint only after verifying the last durable
   history record. A mismatch or damaged record leaves evidence available
   for investigation.

## Recovery

`expansion::pending(root)` reads only the expansion namespace.
`expansion::recover(&mut session)` verifies the original world and
transaction ownership. It restores an interrupted group or accounts for
an already committed one. It returns the completed prefix and retires the
interrupted request. A foreign maintenance decision or unrelated standalone
journal is refused. The standalone and maintenance APIs likewise refuse
to process an active expansion.

Recovery never runs generation or starts the next group. Prepare a fresh
request for any remaining work. Keep all evidence intact if ownership,
identity, checksums or history disagree. The filesystem assumptions and
Windows directory-sync limitation are shared with the world journal.

## Verification

Run `cargo test --locked -p crabgen-app --lib save::expansion`. The tests
use disposable stopped saves. They exercise missing native stores,
caller order, repeated and stale requests, early partial promotions,
target masks, skipped groups, cancellation and interruption before and
after receipt recording. They also test conflict isolation with standalone
and maintenance operations and damage to acknowledged history.
