# Vanilla versions and save compatibility

**Primary target** · Java 26.3 (DataVersion 5023). **Standalone provider** ·
Java 26.4 (5136). Keep the 26.4 implementation and its fixtures separate
from new 26.3 evidence. Qualify Windows and Linux x86-64 independently.
The [engine](engine.md) exposes the first 26.3 terrain operations. No 26.3
save writer is available yet. Keep the [Anvil library](anvil-library.md)
independent of game versions.

## Vanilla save qualification

Use the unmodified server for the exact provider version for
[parity comparisons](testing.md), the [performance baseline](performance.md)
and checks on disposable copies of standalone output. Rustolia consumes
the [in-memory engine](architecture.md#rustolia) and owns live persistence.

1. Inspect stock fixtures to establish the layout and settings for each
   dimension. The [pilot](vanilla-26.4.md) reads
   `data/minecraft/world_gen_settings.dat` and
   `dimensions/minecraft/overworld/{region,entities,poi}`. Verify paths and
   schemas for each supported version and dimension before enabling writes.
2. Independently decode the untouched Rust save and compare it with repeated
   vanilla trials for the same seed, preset, settings, dimension and selection.
   Save these results before Minecraft can tick, migrate or rewrite anything.
3. Open a disposable copy in the matching stock release. Verify seed, settings, spawn and
   completed chunks. Load chunks on both sides of a region boundary. Make
   an edit, generate adjacent terrain, save, stop and reopen. Check the edit
   and existing chunks survived and the new terrain uses the same settings.
4. Test offline expansion, inspection, verification, trimming and compaction
   on copies of vanilla saves. Cover all three dimensions, preserve unrelated
   data and reject incompatible inputs before writing.

A successful reload demonstrates usability. Generation parity requires its
own comparison of the original decoded output. Record the exact JAR hash,
settings, coordinates, operations and results for both checks.

## Deferred exports

W6 covers future convenience exports to Fabric, Paper, Folia and Canvas.
No third-party build, fixture or adapter is needed for vanilla development
or qualification. Keep exports separate from the version provider.

When work resumes, first try opening an unchanged vanilla save on each
receiving server. Add conversion only where tests show a layout or metadata
difference. Verify the export preserves generated chunks and settings through
a save, restart and expansion. Keep the original world intact. Export support
alone does not establish safe in-place editing of a server's existing saves.

## Preflight for a stopped save

1. Inspect the existing save read-only. Validate the vanilla layout and
   built-in generation profile for the selected game version. Reject unknown
   metadata layouts or incompatible registries. Paths alone cannot prove
   which software created a world.
2. Resolve the canonical root, dimension IDs, logical stores, metadata paths,
   lock scope and existing data versions. Reject ambiguous duplicates, escaped
   paths, conflicting roots and active server sessions. Revalidate after locking.
3. Read the saved seed, preset, dimensions, structures, settings, pack list and
   registry identity. Verify the operation's inputs and required neighbors.
   Reject unknown or mixed versions requiring migration, old terrain blending,
   unsupported generator options and incompatible user overrides. No silent
   fallback to another version or preset.
4. Classify each relevant record as absent, full, supported partial, unsupported
   partial or corrupt. Skip full chunks unchanged. Continue a supported partial
   only when its persisted stage and required data are understood. Do not replace
   ambiguous chunks with fresh terrain. Report blockers before mutating a
   user world. For large selections, stream the scan and persist bounded summaries.
5. Pin the effective definition and identities to the job. If a saved world
   changes while paused, revalidate before resuming and reject stale work.

## Planning inputs

The [compiled registry](../../crates/crabgen-app/src/profile.rs) currently provides version
identity, completed status and Overworld section bounds for 26.4. A
test-only profile changes those rules to exercise version isolation.
The [seed parser](../../crates/crabgen-app/src/seed.rs) uses the semantics of
`WorldOptions.parseSeed` in the pinned server. Numeric vectors were checked
by calling that method with JDK 25, including zero, both signed limits,
overflow, whitespace, supplementary characters and mixed-script digits.
Java parses decimal digits one UTF-16 unit at a time. The test for decimal
digit ranges uses the zero code points returned by `Character.digit(c, 10)`
for `char` values from 0 to 65535. A fresh seed uses the OS random source.
The CLI can replay its printed value. Job persistence remains future work.

## Game implementation contract

Compile each version as a Rust provider registered at startup. Keep hot sampling
code concrete. The provider supplies these capabilities to the engine.

- Exact release ID, DataVersion, supported dimensions, presets, settings and
  built-in data fingerprints. Reject unknown identifiers explicitly.
- Seed parsing, registry loading, random sources, noise configuration, initial
  spawn logic and dimension-specific generation. Bind immutable lookup tables
  once. Scope seeded state to a world, dimension and profile.
- Stage dependencies, write footprints, ordered feature semantics, recognized
  partial statuses and completion requirements.
- World and chunk codecs, palette rules, height limits, lighting, entity and
  POI schemas, scheduled updates and metadata defaults.
- Compatibility validation and normalization rules used by tests. Keep the
  independent reference decoder separate from production serialization.

The [26.4 pilot](vanilla-26.4.md) exercises 24 Overworld sections, 4,096
block states and 4,096 biome values per section. Treat these assumptions as
version and dimension data. Do not embed them in the Anvil package or job manager.

### Version data

Define a reproducible way to prepare the built-in data and templates from
permitted sources. Record the original version, hashes, extraction tool revision
and derived schema. Validate caches at load time and reject incomplete data.
Document how a user supplies any required local assets without starting a JVM.
Do not redistribute server JARs, decompiled code or unapproved derived content.
Resolve data packaging and prove a clean offline run before release.

## Adding a game version after 1.0.0

1. Pin its reference artifact and capture reproducible seed, metadata, partial
   chunk and layout fixtures. Identify changes with respect to the closest
   verified version.
2. Add a provider under `versions/` and a build feature. Register it once.
   Advertise only its actual capabilities. The selection layer, scheduler,
   Anvil crate and interfaces should not need scattered version comparisons.
3. Supply new version data, mappings and codecs. Reuse shared algorithms when
   tests establish equivalence. Isolate changed behavior in the new provider.
4. Add stock save fixtures, wrong-version rejection tests and cross-version
   isolation tests. Ensure caches and resume state cannot leak across profiles.
5. Qualify every advertised preset, dimension and platform through the
   [release checklist](roadmap.md#release-checklist). Update the feature matrix,
   command reference, GUI availability and release notes together.

[Architecture](architecture.md) · [Generation pipeline](generation-pipeline.md)
