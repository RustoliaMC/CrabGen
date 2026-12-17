# Bounded expansion input checks

`save::session::Neighborhood` inspects an exact set of Java 26.4 chunk
positions in one dimension. Supply selected positions and the required
[support footprint](chunk-dependencies.md) together when generation needs
both. The reader deduplicates repeated positions. It accepts up to 2,916
distinct positions in at most nine region coordinates, enough for a
54 × 54 footprint. Positions outside the supported world fail. An empty
set still validates the world definition and pending-work state.

## Read and confirm

1. Stop the game, server and other editors. For a read-only plan call
   `Neighborhood::preview(root, dimension, positions, &stop)`. It verifies
   the writer profile without creating `session.lock`, store directories,
   scratch files or transaction markers.
2. Call `status(position)` for each target. A known position returns
   `Some(Status::Absent)`, `Some(Status::Full)` or
   `Some(Status::Partial(stage))`. A position omitted from the scan returns
   `None`. When every target is already full, generation and support loading
   can be skipped. Otherwise include the exact support needed by the caller
   before approving generation.
3. Retain `identity()` in the request alongside the caller's generator,
   data and selection fingerprints. Acquire a writer `Session`, then call
   `neighborhood.revalidate(&session, &stop)` before publication. A caller
   already holding the lock can start with
   `Neighborhood::read(&session, dimension, positions, &stop)`.
4. Build [append plans](append.md) for the generated records and use the
   [expansion ledger](expansion-ledger.md) for ordered groups. A partial
   status never grants permission to replace that record. Supply an
   independently known prior baseline when advancing a partial.

## Identity and read scope

The digest is SHA-256 over the canonical world location, root and native
directory identities, both metadata documents and their file identities,
dimension, sorted group coordinates, normalized row masks, present and
absent region files, and all referenced external files. Each physical
file contributes its filesystem identity, length and raw byte hash.
This detects byte-identical replacement, changed timestamps, unallocated
sector edits and changes to unselected sidecars in the same group.
Other region coordinates are outside the snapshot.

The ownership file is excluded from the digest so establishing the first
writer lock cannot invalidate a preview. Preview checks its file type when
present. A locked read separately verifies exclusive session ownership and
the protected world profile before and after scanning. A preview alone does
not synchronize with a live server.

Each store is inspected in terrain, entities and POI order. The reader
opens each participating region header once and checks physical allocations,
external references and ancillary records without matching terrain.
Only requested slots are inflated and validated as NBT, including optional
records at those positions. Unsupported requested data, orphan records,
dangling sidecars and pending transactions block admission. The publication
layer validates every retained record in a group it will rewrite.

Small store directories use one enumeration for sidecars. After 1,024
entries per participating region coordinate the reader switches to direct
lookups of the bounded canonical sidecar names. File hashing is streamed.
Cancellation is checked during collection, enumeration, hashing and record
reads. The result retains statuses and the identity digest.

## Verification

Run `cargo test --locked -p crabgen-app --lib save::session::neighborhood`.
Disposable fixtures cover repeated and reordered positions, negative region
coordinates, partial support, all-full skips, omitted records, unselected
payload changes, replacement with identical bytes, invalid optional stores,
missing directories and pending transactions. The boundary fixture spans
all nine region coordinates. No test opens an existing user save.
