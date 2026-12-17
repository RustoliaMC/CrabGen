# Recovering a bounded save transaction

`save::journal` coordinates one region coordinate of one stopped Java 26.4
dimension. It supports compaction, deletion of explicitly enumerated full
chunks and [additive generation results](append.md). Compaction and trim
repack every present store in the group. Append repacks stores receiving
new data and can create missing native files. Deleting the last record
retains an 8 KiB header. The journal never writes world metadata.

The group limit is three MCA files, 3,072 external MCC files and 1,024
terrain slots. Record validation uses the [writer session](../../crates/crabgen-app/src/save/session.rs)
and the [Anvil library](anvil-library.md). Keep the game, standalone region
editors and all other writers stopped. Take an independent backup before
editing. A rollback link does not protect against storage failure.

## Calling the API

1. Call `journal::pending(root)` before previewing. An outstanding decision
   needs recovery under a `Session`. Read-only inspection never resolves it.
2. Preview `Plan::compact(root, dimension, region)` or
   `Plan::trim(root, dimension, region, &removed)`. Neither creates any
   workspace or lock. The caller resolves the selection, side and inhabited
   time before requesting deletion. Duplicate, missing, partial, out-of-region
   and orphaned targets fail. Known partial neighbors can be retained.
3. Show `plan.summary()` and obtain approval for `plan.token()`. Sizes count
   logical file bytes, including retained external streams. The token covers
   the format revision, canonical world location and directory identities,
   both metadata files, dimension, region, normalized local Z rows and the
   length, filesystem identity and SHA-256 of each input. This includes unused
   sectors and timestamps. A digest identifies the preview. The calling
   application obtains and checks user consent.
4. Acquire the world `Session` and check for previous work with
   `journal::recover(&mut session)` before allowing another write. Call
   `plan.apply(&mut session, approved_token, &cancellation)`. It repeats the
   preview under lock. A stale or unapproved request cannot start publication.
5. Persist the returned receipt and job progress together. Use its random
   128-bit transaction ID as a deduplication key. Only then call
   `receipt.acknowledge(&mut session)`. If cleanup fails, retain the
   checkpoint and recover before admitting more work.

The receipt includes the original token, dimension, region, operation, counts,
sizes and exact deletion mask. Row zero is the northern edge of the region.
Bit zero in each row is local X zero. Record counts include optional stores.
Chunk counts count terrain once.

## On-disk decisions

The reserved world directory is `.crabgen-journal/`. It may remain empty.
An existing MCA opened for editing has a persistent Anvil lock directory. A previous
independent Anvil edit blocks the preview. Filesystem identity and raw
contents must match on reentry. Journal entries have numeric store and slot
keys. Recovery reconstructs canonical names without accepting stored paths.
The binary ledger is bounded below 350 KiB and protected by SHA-256.
This checksum detects corruption and does not authenticate malicious input.

| Durable state | Live files and recovery |
| --- | --- |
| Empty workspace | `Clean`. Nothing pending. |
| Only private `draft` | No live edits. Discard the interrupted draft. |
| `active` with original inventory | Finish discarding any Anvil staging after verifying the originals. |
| `active` with both inventories | Validate all current files and required backups, recover inner Anvil work, then restore old files and remove verified additions. |
| `committed` | Verify the complete result. Return the same receipt at every recovery until acknowledged. |

A flushed, synced and reread draft replaces the active marker before
creating any rollback links. Every changed original is hard-linked under
its numeric key with an `.old` suffix. The filesystem must support local
hard links and same-filesystem replacement. A staging or link allocation
failure happens before publication. Allow space for all three complete
staged groups, their journals and directory entries. Filesystem allocation
can exceed the logical sizes in a preview.

Anvil verifies and publishes one store at a time while the world marker
remains active. A store can be complete while the world group is uncommitted.
After verifying the entire destination, a single rename changes `active`
to `committed`. Checkpoint acknowledgment releases the backups before
removing the last marker. Files and prepared ledgers are synced before use.
On Unix each affected directory is synced. Safe standard Rust has no portable
Windows directory sync. The Windows tests establish recovery across process
interruption and operation errors. Sudden power loss remains outside that
evidence.

Cancellation is checked during preflight and staging. Publication defers
cancellation until the group decision. After a failure always reenter through
`recover`. An error alone cannot say which side of the commit decision was
reached. Uncommitted recovery checks all needed originals before restoring
any store, relinks removed sidecars before replacing their referencing
header, and tolerates interruption of rollback itself. Unknown entries,
conflicting data, missing required backups, malformed ledgers and unsafe paths
stop recovery. Preserve the directory and investigate the reported path.
Recovery never starts another destructive request.

## Verification

```text
cargo test --locked -p crabgen-app --lib save::journal -- --include-ignored --test-threads=2 --nocapture
```

Tests create independent temporary worlds with negative coordinates, known
partial terrain, externally stored retained and removed records in all
three stores, nonzero spare sectors and regular metadata. Checks cover
read-only previews, byte-identical replacements, wrong approvals, orphaned
sidecars, external changes, missing backups, committed replay and interrupted
cleanup. The two opt-in fault tests inject an I/O error at each world
publication and rollback boundary, drop the session and reacquire it. On
Windows the fixture reached 34 publication and checkpoint boundaries and
13 rollback boundaries. The Anvil crate separately exercises faults inside
each region transaction.
