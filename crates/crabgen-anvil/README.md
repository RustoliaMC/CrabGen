# crabgen-anvil

Read, inspect, create and edit Minecraft Anvil region files in safe Rust. This crate
handles region containers and compression. It does not interpret NBT or depend
on a game version, Minecraft installation, generator or GUI.

## Read a record

```rust
use crabgen_anvil::{ChunkPos, Error, Limits, Region};
use std::path::Path;

fn read_chunk(directory: &Path, x: i32, z: i32) -> Result<Option<Vec<u8>>, Error> {
    let pos = ChunkPos::new(x, z);
    let mut file = Region::open(directory.join(pos.region().file_name()))?;
    file.read(pos, Limits::default())
}
```

- Use canonical file names (`r.-1.0.mca`, for example) and absolute chunk
  coordinates. A missing file is an I/O error. An empty slot returns `Ok(None)`.
- `Region::open` validates sector allocations and record headers, including
  the existence and size of external files. It rejects truncated headers,
  partially filled sectors, invalid spans, overlaps and unknown codecs.
  `entries()` exposes occupied slots in slot order without decompressing them.
  Run `audit_sidecars()` separately to detect orphaned `.mcc` files.
- `read_raw` returns the payload exactly as stored. `read` decodes gzip,
  zlib, uncompressed data or Minecraft's
  [lz4-java block stream](https://github.com/lz4/lz4-java/blob/master/src/java/net/jpountz/lz4/LZ4BlockOutputStream.java).
  Read limits default to 16 MiB stored and 32 MiB decoded per record.
  Budget additional memory for codec state and buffer capacity.

## Write a new region

Use an empty private staging directory on the destination filesystem.
`RegionWriter::create` refuses existing files. Call `write` once per
position with a Unix timestamp in seconds, a compression choice and the
payload. Use `write_raw` only for trusted encoded bytes. This bypasses
stream validation. A payload requiring over 255 sectors automatically
goes into `c.<x>.<z>.mcc`.

Call `finish()` explicitly, check the result and reopen the output before
publication. Each file is synced, including external payloads. A failed or
dropped writer can leave partial files. Discard the private staging set
after a failure. Callers own exclusive access, directory integrity,
publication and recovery. This API does not edit existing regions in place.

### Repack a copy

Create an empty destination directory and run the following from the workspace.

```sh
cargo run --release -p crabgen-anvil --example repack -- /path/to/r.0.0.mca /path/to/empty-directory
```

The example audits sidecars, recompresses each record with zlib, retains
occupied timestamps, reopens the new region and compares decoded payloads.
It leaves the original region and sidecars untouched. It cannot verify world
semantics or update related terrain, entity and point-of-interest stores.

## Edit one stopped region

Stop all access to the region and keep its parent directory under your
control. First back up the world. `RegionEdit` is a separate API for an
existing file. It handles one MCA and its own MCC payloads. The region
can be terrain, entities or points of interest. The caller coordinates
consistency across those stores.

```rust
use crabgen_anvil::{ChunkPos, Compression, EditReport, Error, Limits, RegionEdit};
use std::path::Path;

fn replace(path: &Path, pos: ChunkPos, timestamp: u32, bytes: &[u8]) -> Result<EditReport, Error> {
    let mut edit = RegionEdit::open(path, Limits::default())?;
    edit.write(pos, timestamp, Compression::Zlib, bytes)?;
    let prepared = edit.prepare()?;
    // Inspect the staged files or storage estimates before deciding.
    println!("Staged {} bytes", prepared.report().staging_bytes);
    prepared.commit()
}
```

- Submit each position once. `write_raw` accepts already encoded data.
  Preparation checks each stream against the limits, including retained
  payloads. `delete` returns false for a vacant slot. A failed change
  prevents a partial batch from being committed.
- Use `RegionEdit::open(path, limits)?.commit()?` for compaction alone.
  Records keep their exact compressed bytes, timestamps and external
  status unless changed. Existing vacant timestamps survive compaction.
- `prepare()` reopens the stage, checks the encoded records and exposes
  `staged_path()` for inspection only. `abort()` removes unpublished work.
  Dropping either handle releases the writer lock and leaves private
  files for recovery. A fresh writer and a read-only region ignore this
  advisory lock. Never let another tool or server access the files mid-edit.
- The sibling directory `.r.x.z.mca.crabgen` is reserved. Its `lock` file
  persists after release. Keep it in place so overlapping editors always
  use the same filesystem lock. Use a local filesystem with hard links
  and replacement renames. Keep enough space for the complete new set.
- After interruption, including a failed commit, call
  `RegionEdit::recover(path)` under the same exclusive conditions.
  `Discarded` means only scratch files were removed. `Restored` verifies
  and restores the old set. `Committed` verifies and keeps the new set.
  `Clean` means no work remains. `ErrorKind::Committed` on commit means
  publication succeeded and cleanup needs attention. Never retry blindly.
  An unexpected hash or invalid journal requires investigation. Preserve
  the entire workspace and all live files in that case.

A single file switch is atomic on supported local filesystems. Multiple
files are updated in sequence. The protocol uses checksummed file lists,
hard-linked backups, explicit file syncs and an atomic journal decision.
Unix builds also sync directory entries. Safe standard Rust cannot
provide the same directory sync on Windows. The interruption tests model
process failure. Power loss and disk failure require separate testing.
The files inherit local filesystem metadata such as permissions when
created. The transaction preserves Anvil data, without promising to
reproduce arbitrary filesystem attributes.

### Exercise a new copy

Supply a region with at least two occupied records, a new destination
directory and the absolute chunk coordinates to remove from the copy.

```sh
cargo run --release -p crabgen-anvil --example edit_copy -- /path/to/r.0.0.mca /path/to/new-directory 5 12
```

The example copies the occupied records, removes the selected slot from
the copy, compacts, reopens and checks every retained stream. The source
is read-only. The [package verification script](verify/package.py)
exercises the same example with synthetic regions in a separate workspace.

## Compatibility and license

The pre-1.0 API may evolve across minor releases. See the
[changelog](CHANGELOG.md) for changes and [LICENSE](LICENSE) for GPL-3.0-only.
