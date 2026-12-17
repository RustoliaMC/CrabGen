# Fresh generation record spool

The Rust library in [`create::spool`](../../crates/crabgen-app/src/create/spool.rs) stages final
26.4 record bytes under a private fresh-save directory. A job can release its
generated NBT after each successful append and resume from a verified
checkpoint. The spool handles storage only. Selection, the generation frontier,
metadata, publishing a new destination and stopped-world expansion belong to
their respective callers. These storage limits do not establish a playable
world size or raise the generator's tested bounds.

## Caller contract

1. Reserve a private, exclusive stage on a local filesystem. Use a separate
   absent child path for each dimension. Keep that stage and its parents under
   the job's control during the entire operation. Do not point it at a save
   being edited or move it between runs.
2. Use `Spool::create(&path, dimension, input)` for a new stream or
   `Spool::open_with(&path, dimension, input, stop)` to resume one. The
   opaque 32-byte input fingerprint should pin the version, reference data,
   seed, settings, complete dependency footprint, traversal and generator
   revision. A different dimension, input, location or file identity fails
   replay. `open` uses the same checks without caller cancellation.
3. Call `append(&records, stop)` in deterministic generation order, once a
   chunk has its final content for this job. Each batch has 1 to 1,024
   unique positions. It can cross region boundaries. Terrain is required,
   with optional entities and POI. The same structural checks as generated
   [expansion records](append.md) apply. Accepted terrain stages are
   `structure_starts`, `noise_biomes`, `terrain`, `initialize_light` and
   `full`. A support stage is final for this job. Any second occurrence of
   its slot is an error, even for an identical record.
4. After a successful append, persist `len()` and `prefix()` with the
   generation checkpoint. The count includes every staged slot. The
   SHA-256 prefix commits to dimension, input, and the ordered positions
   and length-delimited original terrain, entity and POI bytes. It excludes
   diagnostic counters, filesystem details, compression and batch boundaries.
   On restart compare the recovered count and prefix with the generator's
   checkpoint. If the spool advanced before the generator checkpoint became
   durable, reconcile the deterministic replay before continuing. Never
   infer generator state from slot presence alone. For constant-space replay
   create `Prefix::new(dimension, input)`, call `extend(&records)?` for
   regenerated records in the original order and compare its `len()` and
   `digest()` against `spool.len()` and `spool.prefix()`. The helper performs
   no file I/O, compression, NBT validation or deduplication. `contains(pos)` and
   `rows(region)` expose recovered coverage for exact checks.
5. Build the expected masks independently from the planned target **and**
   support footprint. Call `finish(expected, stop)` with one
   `(RegionPos, [u32; 32])` for each nonempty region. Row `z` bit `x`
   denotes the chunk at local coordinates `(x,z)`, using Euclidean division
   and remainder for negatives. Duplicate, empty, missing and unexpected
   groups or slots fail before output creation. Mask order is immaterial.
   The caller remains responsible for which slots must be full.

## Recovery and physical format

The spool holds an exclusive file lock on `records`. A second opener fails.
The `checkpoint` file contains a version marker, count, end offset, logical
prefix, compressed stream hash chain and a checksum binding the job, absolute
path, parent directory, spool directory, stream file and checkpoint file
identities. Files must have one link. Symlinks and Windows reparse points at
managed entries are refused. These checks detect stale copies and accidental
corruption. They do not authenticate against an attacker controlling the
private directory.

Each frame stores a 92-byte header followed by the three zlib streams in
terrain, entity and POI order. A missing optional store has length zero.
The header contains chunk coordinates, the prior frame's offset and digest
for that region, a digest of the original NBT payloads and three stored
lengths. The compressed bytes are ready for Anvil without another deflate
pass. Appending checks ownership, the current marker and stream metadata,
validates the new batch and updates only touched groups. It does not reread
prior payloads.

The writer syncs all new stream bytes, writes and syncs an exclusive draft,
checks the draft and previous marker, then atomically renames the draft over
the checkpoint in the same directory. On Linux it syncs the directory too.
Windows has no corresponding portable directory sync in safe Rust here.
Process interruption is tested. Power-loss behavior depends on the local
filesystem and device.

After a failed late write, cancellation or sync, drop the handle and reopen.
The marker may have advanced even when the last call failed. Opening scans
the committed stream once, validates all record lengths, links and digests
and reconstructs the masks. Only after successful verification does it
truncate an uncommitted suffix on the same locked file. A corrupt marker,
short stream or damaged committed prefix blocks recovery. The spool leaves
drafts, prior output attempts and unknown files alone. There is no recursive
cleanup or repair from guesses.

## Packing and installing fresh paths

Each successful `finish` yields an `Output` with an absolute private
`root` and relative `regions` and `sidecars` paths starting with
`dimensions/minecraft/<dimension>/<store>/`. Each attempt uses a newly
created child of the spool. A failed attempt cannot overwrite previous files.
The packer follows one region's reverse links, validates frame hashes, orders
occupied slots by increasing `x + 32*z`, and uses
[`RegionWriter::write_raw`](anvil-library.md) with zlib and timestamp zero.
The writer externalizes payloads that cannot fit the 255-sector limit to
canonical `.mcc` files. Empty stores produce no region file. The packer
reopens the resulting MCA/MCC inventory, inflates every occupied slot,
checks the original NBT digests and seals the file identities and bytes.

Before any install, call `output.verify(stop)` for **every** output.
It checks the original root and directory identities, exact path lists,
single-link ownership and SHA-256 over the file inventory. In the caller's
separate, exclusively reserved destination, create the required relative
ancestors once. For each listed relative path, hard-link
`output.root.join(relative)` to `destination.join(relative)` without
replacement. Install all sidecars before their referencing region files.
Install verified world metadata last under the fresh publisher's rules.
Use the listed paths only. Never copy the spool tree into a world. A
post-link verification would correctly reject the additional links.

## Bounds and checks

- Maximum 131,072 distinct region coordinates per spool. At full density
  this represents 134,217,728 positions as an index limit. No generation
  or performance result at this scale is claimed.
- A per-region entry holds 128 bytes of row masks and a 40-byte link, plus
  the key and ordered map overhead. Append temporarily tracks at most 1,024
  touched entries. Packing holds at most 1,024 frame descriptors for one
  region, three store writers/readers and bounded per-record data. The
  caller owns its current batch.
- Output inventory is limited to three MCA paths per region and 131,072
  sidecars per dimension. Each store's NBT and stored stream must separately
  fit the default 16 MiB NBT and stored-record budgets.
- Disk use includes the compressed frames and headers, the 120-byte marker
  and a separate final Anvil tree with sector padding, headers and external
  files. Interrupted or repeated packing attempts consume extra disk space.

Run `cargo test --locked -p crabgen-app --lib create::spool` for synthetic
coverage of prefix replay, order invariance of packed files, negative
coordinates, masks, bounds, aliases, changed identities, interrupted writes,
external payloads, cancellation and all five stages across three dimensions.
These checks establish persistence behavior separately from vanilla terrain
parity.
