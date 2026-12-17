# Read-only inspection of stopped Java 26.4 worlds

The `save::inspect` module supplies discovery, coverage and gap reporting for [CLI and desktop inspection](../user-guide/commands.md#inspect-and-verify). Stop the game and any editors before starting. Keep the same world unchanged through the last page of diagnostics. These APIs neither create a lock nor claim a consistent snapshot in a live world. They never repair files.

## Three independent reads

| Entry point | Work | Result |
| --- | --- | --- |
| `inspect::discover(root)` | Check the [supported profile and layout](session.md) without opening regions | Game version, inherited settings and paths of all three native dimensions, with existing store directories per dimension |
| `inspect::scan(root, dimension, area, stop, report)` | Enumerate terrain, entity and POI directories and check selected records | Aggregate counts and an `Issue` callback per finding with the store, path, position when known and typed cause |
| `inspect::missing(root, dimension, &area, stop)` | Walk selected terrain allocation tables lazily | One `Gap` per affected region with its path, an exact chunk mask and either `NoFile` or `EmptySlots` |

The existing `save::inspect(root)` **function** still reads metadata with its original acceptance rules. The new module requires a native, unmodified world meeting the stricter definition checks used before mutation. Successful discovery alone makes no claim about the contents of any region.

Pass `None` for a complete inventory of allocated records in a dimension. Its requested and missing counts are undefined. With `Some(&selection)` the coverage identity is

```text
requested = full + partial + unresolved + missing
```

- A full record passed version, slot, section and palette checks. A partial record carries an earlier recognized terrain stage. Earlier stages have different required fields. They are never promoted during inspection.
- An unreadable terrain header puts every selected position in that file into `unresolved`. With no selection this means all 1,024 potential positions. A broken occupied payload leaves only its own position unresolved. Damaged allocations never count as vacant slots.
- Missing means there is no terrain allocation under the canonical region name. An orphaned entity, POI or sidecar can still block generation there. Review the complete report before planning changes.
- `entities` and `poi` count readable optional records, including readable orphans. No allocation in either store is normal. Checks include the entity list, position, UUID and type fields, and each POI section, record type, ticket field when present and absolute position. POI positions must agree with the owning chunk and vertical section.
- `corrupt`, `unsupported` and `orphaned` count diagnostics across all stores. A single bad header may account for many unresolved positions. A single position may have multiple independent findings. Unknown versions or stages and unsupported compression codes are separate from malformed records.

Metadata, layout and directory enumeration failures stop the scan. Individual record errors leave other regions readable. Inspection does not verify every registry ID, entity-specific field, lighting calculation or generation decision. Before writing, use an exclusive [session](session.md) and recheck the intended operation.

## Resource use

The summary processes existing files in filesystem order, skipping well-formed region names outside the selected shape before opening their headers. A relevant region requires validating its entire allocation table and external references. Only selected payloads are inflated. Each decode uses the existing [Anvil](anvil-library.md) and NBT limits. The scanner retains a fixed number of headers, at most 1,024 entries for the current region and one decoded payload. It streams issues to the caller, which should bound retention and display independently.

The summary derives gaps from the exact [selection count](selection.md) even for a world-sized request with no files. Ask for `missing` only when individual locations are needed. Page the iterator with `by_ref().take(n)`, then use `gap.mask.chunks()` for absolute positions. An unreadable header produces an error item for that region. Iteration can continue. Cancellation stops either path without publishing partial counts.

## Checks

`cargo test --locked -p crabgen --test inspect -j 2` covers negative coordinates, mixed statuses, per-store corruption, orphaned records, missing external data, a huge empty selection, cancellation and unchanged source bytes. The opt-in test takes a temporary copy under `test/runs/inspect-dev` of the two metadata documents and Overworld stores from the stopped frozen pilot.

```powershell
$env:CRABGEN_INSPECT_SAVE = (Resolve-Path test/runs/pilot/02-frozen/world).Path
cargo test --locked -p crabgen --test inspect -j 2 -- --include-ignored --test-threads=1 --nocapture
```

The local seed 12345 copy contained 14 region files, 1,297 full and 2,596 partial terrain records, 69 entity records and 19 POI records. There were no unresolved slots, orphaned records, unsupported records or corrupt inputs. A separate 512 × 512 block selection centered at (16384, 16384) found all 1,024 requested chunks full and no gaps. Counts outside the requested square depend on which additional chunks vanilla saved.
