# Expanding a stopped Java 26.4 save

The [CLI](../user-guide/commands.md#expand) and [desktop](../user-guide/README.md)
share the [expansion action](../../crates/crabgen-app/src/action/maintenance/expansion.rs).
It resolves the selected dimension’s saved border, saved spawn or explicit
coordinates before calling [the expansion library](../../crates/crabgen-app/src/expand.rs).
Stop the game, server and other editors. Keep an independent backup.

## Approval and generation

1. Preview the exact mask and the [direct generation footprint](chunk-dependencies.md).
   The current bound is 32 target chunks per axis with room for the
   eleven surrounding rings. Fingerprint the [saved inputs](inheritance.md)
   and [participating files](expansion-inputs.md). The token binds both
   fingerprints, the selection, dimension, worker count and cache path.
   Preview creates no lock and does not need to open the cache.
2. Check the submitted token before taking a world session. If every
   target is full, return the skipped count without a lock or generation.
   Otherwise read the same inputs again under exclusive ownership.
3. Open the validated data pack. Generate from the saved preset, seed,
   structure switch, gameplay settings and clock-dependent local difficulty.
   Set `LastUpdate` to the saved game tick. Skip spawn selection and the
   bonus chest. The run never rewrites level metadata or player data.
4. Recheck the settings and region identities. Preflight all proposed
   terrain, entity and POI changes before publishing the first group.
   [Append plans](append.md) preserve every full slot, even if generation
   produced different bytes. They compare existing partials against
   independent output, including optional stores.
5. [Checkpoint](expansion-ledger.md) each completed region group and
   count promoted and inserted targets separately from neighbors. A
   cancellation during generation discards provisional data. A later
   cancellation can leave a durable prefix. Recovery settles the active
   transaction. Preview remaining work with a new token.

## Boundaries of the current implementation

An isolated area with empty dependency slots requires no replay. A full
rectangle enclosed by the selection, without additional full neighbors,
is a candidate for reconstructing an earlier generation pass. Replay the
rectangle with the same provider. A partial may advance only if its live
records match that independent replay byte for byte. A supplied partial
identical to the desired result stays unchanged. Other partial changes
block the entire request before publication. A rectangular outline alone
never authorizes a replacement.

The generator computes a fresh neighborhood in memory. It does not yet
import arbitrary player edits into placement or light propagation. Existing
full slots remain protected, so their edge can disagree with regenerated
neighbors. Advancing vanilla partials with a different tick, order, lighting
or placement history, and resuming arbitrary shaped overlaps, remain open.
Only use experimental copies. Do not remove unexpected records to bypass
a failed preflight.

## Checks

Run synthetic cases, then cache-backed tests with the [prepared reports](version-data.md#prepare-a-cache).

```powershell
cargo test --locked -p crabgen --test expansion --test expand_cli
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --release --locked -p crabgen --test expansion -- --include-ignored --test-threads=1
```

The tests cover negative coordinates, stale approvals, an inherited extreme
seed, expansion from 4 to 16 full targets, cancellation after one committed
group, unchanged player and level data, repeat skipping without a cache
and rejection of a modified partial before any group commits.

The [stock-copy check](../../test/vanilla/check_expansion.py) requires the
second frozen seed 12345 pilot under `test/runs/pilot`. It copies the
stopped pilot into a fresh private directory, expands an isolated 64-block
square centered at (17408, 16384), and checks the complete inventory,
existing file hashes, game tick, stale approval and idempotent repeat.
With EULA acceptance, add the two reload options for an independent
witness copy.

```powershell
cargo build --release --locked -p crabgen --bin crabgen
python test/vanilla/check_expansion.py target/release/crabgen.exe --reload --accept-eula
```

### Stock copy observations

On Windows x86-64 the frozen pilot began with 3,893 Overworld terrain
slots. The test retained all of them and added 16 full targets plus 660
partial neighbors. Every original file except the excluded session lock
kept its SHA-256 digest. All 676 new records used the saved game tick.
Stale confirmation failed and repeating the preview found no work.

Two stock launches retained all 16 target markers with identical biomes.
On each comparison with the unplayed expansion, the only changed block
states were 123 water cells that became bubble columns in seven chunks.
The activated result was stable between launches. Postprocessing, pending
ticks and counters also differed from the offline state. The witness covers
a disconnected area. It does not show that an arbitrary played boundary
can be expanded without changing its appearance.
