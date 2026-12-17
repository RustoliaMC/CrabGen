# Anvil library design

**Goal for 1.0.0.** An independent Rust consumer can read, write, inspect and
compact Anvil region files without a generation engine, CLI, GUI, Minecraft
installation or server. The [current crate](../../crates/crabgen-anvil/README.md)
supports reading and fresh writes. Editing and recovery are planned.
See the [architecture](architecture.md) for its place in CrabGen.

## Package boundary

Keep four levels separate so each can be tested with small fixtures.

| Level | Responsibility |
|---|---|
| Region container | Header, locations, timestamps, sector allocation, inline records, external streams and validated raw copying |
| Compression | Gzip, zlib, uncompressed and Minecraft-compatible LZ4 block streams, with explicit limits |
| NBT | Independent typed binary tag reader and writer. Bound depth, element counts, strings, input bytes and decoded allocations. Preserve unknown tags, numeric widths and list order. |
| World codec | Version-specific chunk schema, block states, biome palettes, status, coordinates, entities, POI and metadata |

The first two belong in Anvil. Expose uncompressed bytes without requiring NBT.
Keep a typed NBT convenience layer optional. The game codec belongs in
[version support](version-support.md). Anvil knows nothing about 26.4 terrain,
Y ranges, registry IDs or whether a file contains terrain, entities or POIs.

## Proposed public operations

| API capability | Contract |
|---|---|
| File names | `RegionPos::parse(&path)` validates canonical `r.<x>.<z>.mca` names and coordinate bounds without accessing the filesystem. This lets a selection skip unrelated files before opening any regions. `RegionPos::file_name()` returns the canonical name. |
| Open, create, edit | Separate read-only, create-new and writable entry points. Read-only access never creates a file, repairs a header or updates a timestamp. Creation refuses an existing path. |
| Inspect | Expose region identity, occupied slots, timestamps, compression, lengths, external status, sector usage, free space and validation findings. Iterate without inflating payloads. |
| Read | Distinguish absent records from malformed ones. Offer validated compressed records and bounded decompressed bytes. Supply explicit size limits for untrusted saves. |
| Write | Accept one or many replacements, choose compression, support raw copies and set timestamps deliberately. Require positions in the opened region. |
| Delete | Remove only explicitly selected entries and their owned sidecars. Distinguish already absent entries. Never interpret a corrupt record as free space. |
| Compact | Rewrite allocated records into a staged file. Retain raw payloads and timestamps where possible. Verify before replacing the original. |
| Finish | Expose errors from flush, durable sync, publication and recovery. Dropping a writer cannot count as a successful commit. |

Use safe coordinate types for region, chunk and slot. For absolute chunk
`(cx, cz)`, the region is `(cx.div_euclid(32), cz.div_euclid(32))` and the slot
is `cx.rem_euclid(32) + 32 * cz.rem_euclid(32)`. Chunk (−1, −1) is slot 1023
of region (−1, −1). Reject positions in a different region even when a masked
slot index would be valid.

## File invariants

Implement against the [region file format](https://minecraft.wiki/w/Region_file_format)
and validate against actual 26.4 files. Each `r.x.z.mca` holds up to 1,024
records. The first two 4,096-byte sectors hold big-endian locations and
timestamps. Check all calculations before seeking or allocating.

- A location has a 24-bit sector offset and an 8-bit sector count. Distinguish
  an empty slot from a half-empty pair. Reject header overlap, duplicate
  ownership, overlapping records, out-of-range spans and truncated headers.
- Validate the record length, compression byte and available sector capacity.
  Do not trust embedded lengths or allocate based on the entire file size.
  Bound decompression and reject unsupported compression explicitly.
- Handle the external compression flag and the corresponding
  `c.<chunk-x>.<chunk-z>.mcc` payload. Compute the sidecar path from validated
  absolute coordinates. Detect missing, stale and ambiguous references.
- Exercise inline-to-external and external-to-inline replacements, including
  crash recovery, compaction and deletion. Never remove an unrelated sidecar.
- Return structured diagnostics with path, region, slot and reason. Readers
  may report several findings. Block mutating operations on corrupt inputs.
  Unknown compression cannot be rewritten as a different codec silently.

## Durability and ownership

Start with staged region replacement and an exclusive writer. Replacing a
single file does not atomically update its sidecars or neighboring stores.
Expose staged outputs and a recoverable commit boundary usable by the world
session. Preserve enough prior state to restore the last complete set.

1. Read and validate the current header, allocation map and input identity.
   Reject unsupported layout or unexpected changes before mutation.
2. Stage new records, headers and external payloads on the destination
   filesystem. Preserve originals, verify lengths and re-read staged records.
3. Sync staged data and recovery metadata before publication. Coordinate
   replacement, backup paths and any deferred sidecar removals with the
   [world transaction](job-management.md#commit-and-recovery).
4. Verify the published set before acknowledging it. On restart, finish or
   restore using the journal. Never guess from filenames or timestamps alone.

Document OS-specific guarantees and test failures on both Windows and Linux.
Compaction needs temporary free space. Report peak staging space separately
from expected bytes reclaimed. Use fault injection at every write, flush,
rename, sync and cleanup boundary.

## Independent distribution

Plan for independent publication on crates.io under the same
[GPL-3.0-only](../../LICENSE) license as CrabGen. Inherit the workspace
license with `license.workspace = true`. Verify the packaged manifest resolves
to `GPL-3.0-only` and the archive includes the full license text. Check the
origin and distribution rights of imported code and preserve third-party
licenses and notices.

Include a README, runnable examples, API docs, changelog and compatibility
policy. Build an external example consumer from the packaged crate without
workspace-only paths or application dependencies. Confirm the package name
is available before publishing. Publication itself is a separate action.

## Acceptance fixtures

- New empty region, first and last slots, negative coordinates, boundary
  transitions at −33, −32, −1, 0, 31 and 32, sparse and full tables.
- Every compression mode with known records, sector-size boundaries, large
  sidecars, replacement with larger and smaller payloads, batch edits, deletion
  and compaction. Compare untouched records and timestamps after reopening.
- Truncated, overlapping, corrupt, unsupported and over-budget inputs. Exercise
  malformed lengths and expansion bombs under limits. Assert failures leave
  original bytes intact. Fuzz the region parser and NBT reader separately.
- Independent readback by a second decoder or stock Minecraft as applicable.
  The current Python comparator handles inline zlib only. Its coverage cannot
  qualify other codecs or external records.
- A standalone example reads a region, copies a record, deletes another,
  compacts the copy and reopens it. The source hash stays unchanged.
