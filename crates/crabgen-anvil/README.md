# crabgen-anvil

Read, inspect and create Minecraft Anvil region files in safe Rust. This crate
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

## Compatibility and license

The pre-1.0 API may evolve across minor releases. See the
[changelog](CHANGELOG.md) for changes and [LICENSE](LICENSE) for GPL-3.0-only.
