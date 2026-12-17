# CrabGen engineering standards

**Advance two primary workstreams concurrently for live Java 26.3 generation.**

- **Public generation integration contract (G4).** Follow
  [C01–C07](docs/project/roadmap.md#public-integration-contract) for capability
  discovery, API guarantees, an independent consumer and Rustolia validation.
  The [integration contract](docs/project/integration-contract.md) is authoritative
  for callers. Keep the [engine guide](docs/project/engine.md) practical.
- **Vanilla parity.** Investigate decoration differences, structures, activation,
  cross-chunk callbacks, scheduled ticks and entity data. Limit claims to the
  [measured scenarios](docs/project/rustolia-26.3.md).

**Each new generation capability must ship with its public contract,
capability declaration, integration tests and matching vanilla evidence in
the same change.** Track unsupported stages and discrepancies publicly.
G4 is required for 1.0.0 alongside G1–G3. The initial contract milestone
can close while full parity work continues. Both are required for release.

Read the [specification](docs/project/specification-1.0.md),
[architecture](docs/project/architecture.md) and [migration order](docs/project/roadmap.md#migration-order)
before restructuring. Start with a player request for new Overworld terrain.
Verify the stage against stock, run it on Rustolia's workers and follow the
chunk through [client delivery and reload](docs/project/testing.md#live-generation-in-rustolia).
Track which stages CrabGen supplies. An offline benchmark or an intermediate
terrain result alone cannot establish live support.

Keep the [application packages](docs/project/architecture.md#application-packages)
in the existing workspace. Preserve the standalone CLI, egui application,
root launchers, public library API, headless builds, Windows and Linux x86-64
support and the Java 26.4 provider and regression suite.
Check the relevant implementation, fixtures and [evidence](docs/project/feature-matrix.md)
before changing a stage.

**Unmodified vanilla Java of the same release defines generation correctness
for both consumers.** Use stock 26.3 for 26.3 and stock 26.4 for 26.4,
including performance baselines and save compatibility. When Canvas, Paper
or Rustolia disagrees with stock, follow vanilla and document the difference.
Check plugin effects separately. Do not introduce a parity toggle, intentional
gameplay fix or alternative placement policy. The [26.4 pilot](docs/project/vanilla-26.4.md)
cannot qualify 26.3.

## Safety and failure handling

- **Forbid unsafe Rust in all first-party code.** This covers libraries, binaries,
  tests, examples, benchmarks, macros, build scripts and generated code. No unsafe
  blocks, functions, traits, impls, unchecked access or FFI workarounds. No
  performance exceptions. Never relax the compiler's `unsafe_code = "forbid"`.
- Every workspace package must opt into the root lint policy with
  `[lints]` and `workspace = true` in its manifest. Keep first-party Rust targets
  in the workspace. Review dependencies that use unsafe internals and consume
  only safe APIs. First-party code must not hide unsafe operations in a dependency.
- Return typed errors for recoverable library failures. Implement `Display` and
  `Error`, preserve underlying causes and add context such as seed, dimension,
  chunk, stage or path where useful. Use `Option` for expected absence. Format
  human-readable errors and choose exit codes at the application boundary.
- No production `unwrap()`, `expect()`, `panic!()`, `todo!()`, `unimplemented!()`,
  `dbg!()`, `process::exit` or `mem::forget`. Test assertions may use unwrap,
  expect and panic. Validate external data before indexing, allocating or
  converting. Use debug assertions only for internal invariants.
- Treat existing saves as user data. Validate compatibility and ownership before
  writing. Preserve unrelated chunks. Make checkpoints recoverable and count
  work as saved only after the corresponding writes succeed.

## Clear, idiomatic Rust

Use the pinned stable toolchain, edition 2024 and rustfmt. Follow the
[Rust Style Guide](https://doc.rust-lang.org/style-guide/) and the
[Rust API Guidelines](https://rust-lang.github.io/api-guidelines/checklist.html).
Apply the following conventions when writing and reviewing Rust.

### Names and interfaces

- Use `UpperCamelCase` for types, traits and variants, `snake_case` for modules,
  functions and bindings, and `SCREAMING_SNAKE_CASE` for constants and statics.
  Choose domain names that reveal purpose and units, such as `side_blocks` or
  `chunk_count`. Keep short names like `x` and `z` local to clear contexts.
- Use nouns for accessors (`plan.x()`), verbs for actions and `is_` or `has_` for
  predicates. Follow Rust's conversion conventions. Use `as_` for cheap borrowed
  views, `to_` for conversions that may do work while keeping the original, and
  `into_` for consuming conversions.
- Implement [`From`](https://doc.rust-lang.org/std/convert/trait.From.html) for
  obvious, infallible, lossless conversions and `TryFrom` for fallible ones.
  Prefer a named method when rounding, units or a policy choice matter.
- Validate invariants at construction. Use enums for mutually exclusive states
  and named options for ambiguous flags. For example, model a job as queued,
  running, paused or complete so it cannot be both running and paused.
- Derive standard traits such as `Debug`, `Clone`, `Eq` and `Hash` where their
  semantics fit. Keep equality and hashing consistent. Provide `Default` only
  when there is a meaningful valid default.

### Ownership and control flow

- Prefer immutable bindings and narrow mutation scopes. [Borrow](https://doc.rust-lang.org/book/ch04-02-references-and-borrowing.html)
  inputs used only during a call. Accept `&str`, `&[T]` or `&Path` when a view
  suffices. Take ownership when storing or transferring a value. Pass small
  `Copy` values such as coordinates by value.
- Make the owner of each buffer clear. Before cloning to satisfy the borrow
  checker, consider shortening a borrow or moving the value. Use `Arc` for
  shared ownership across threads and keep lock guards short-lived.
- Keep the main path easy to follow. Propagate errors with `?`, handle early
  exits with guards or `let ... else`, and use exhaustive `match` expressions
  when every variant matters. Avoid wildcard arms that hide new job states.
- Choose iterator adapters for straightforward transformations and explicit
  loops when mutation, traversal order or early termination is clearer. Name
  intermediate results in dense expressions. Preserve RNG calls and arithmetic
  order when refactoring generation code.
- Give each function one clear responsibility. Extract helpers around meaningful
  operations. Prefer concrete code until a trait, generic or macro simplifies
  a real use case. Use scoped resource ownership and explicit fallible completion
  for operations such as flushing a region file.

### Documentation and review

- Follow the [rustdoc guidance](https://doc.rust-lang.org/rustdoc/how-to-write-documentation.html).
  Use `//!` for module purpose and `///` for public items. Document units, bounds,
  invariants, side effects and failure cases. Include an `# Errors` section for
  fallible public functions and runnable examples for important APIs.
- Explain why a choice matters, especially around negative coordinates, Java
  arithmetic and ordering. Cite a reference or regression test for surprising
  behavior. Remove stale comments, commented-out code and obsolete workarounds.
- Review public changes from a caller's perspective. Check that inputs, ownership,
  costs and failure modes are clear at the call site. Test observable behavior
  through the public API where practical.

## Architecture and module boundaries

- Expose incremental, in-memory stages through `crabgen-engine`. Bind a
  provider once per world. Accept host-owned worker state and neighbors.
  Return changed chunks and pending effects without file I/O, UI, IPC, a
  running server, a private scheduler or a serialize-and-reload step.
- Put verified shared algorithms and stage contracts in `crabgen-worldgen`.
  Keep release-specific behavior in `versions/java-26-3` and
  `versions/java-26-4`. Validate the version, DataVersion and registry
  fingerprints before mutation. Do not copy an entire provider or assume
  that numeric IDs, array layouts or partial statuses transfer across versions.
- CrabGen owns generation dependencies, data and registry validation,
  structure planning and placement, decoration, initial lighting, spawn,
  population, initial entity data and generation postprocessing. Rustolia
  translates registry IDs, owns tickets, priorities, scheduling, workers,
  region access, plugin changes, entity activation, simulation, network
  delivery and persistence. Recheck demand, holders and input revisions
  before committing all affected columns and effects together exactly once.
- Query the bound world's executable capabilities before scheduling. A
  status graph alone cannot establish support. Reject unsupported settings
  explicitly. Document API compatibility separately from Minecraft versions.
  For breaking changes update migration guidance, examples and consumer tests
  and review Rustolia compatibility. Use pinned revisions in the isolated
  Rustolia `feat/crabgen-263` checkout. Coordinate upstream merges and removal
  of old paths with maintainers after same-version verification.
- Route the headless `crabgen-cli` and native egui `crabgen-gui` through
  `crabgen-app` for shared requests, validation, defaults, progress and
  offline job control. Keep command copying and existing launch commands
  working. Exclude GUI dependencies from headless builds. Keep the offline
  scheduler out of Rustolia. Java and Python are development tools.
- Write the native vanilla layout only for new or stopped saves. Keep
  [Anvil](docs/project/anvil-library.md#independent-distribution) and NBT
  independently usable. Fabric, Paper, Folia and Canvas exports remain
  deferred. Rustolia uses the library directly.
- Prefer focused modules, private fields and the narrowest useful visibility.
  Introduce crates for concrete boundaries. Distinguish block, chunk
  and region coordinates, seeds and registry IDs with domain types where mixing
  them up is possible. Make conversions explicit.
- Review files over 600 lines, functions over 80 lines, signatures over seven
  arguments and nesting deeper than four levels. Prefer cohesive algorithms over
  arbitrary splits. Clippy flags function and argument thresholds. For a justified
  lint exception use a narrowly scoped `#[expect(..., reason = "...")]`. Never
  suppress a workspace rule broadly or exempt unsafe code.

## Determinism and vanilla compatibility

- For equivalent inputs, neighbor history, random streams and execution
  order, reproduce deterministic decoded fields across worker counts, tile
  sizes, pause/resume, build profiles and supported platforms. Do not use
  worker IDs, wall time, incidental completion order or map iteration as
  substitutes for vanilla ordering or randomness.
- Preserve vanilla's order-dependent outcomes and entity-local randomness.
  Replay each observed placement order against stock with the same starting
  state. Never force all orders to pick one winner. Record unexplained
  differences, including ambiguous ordering, as open issues.
- Reproduce the version's random sources, draw order and seed derivation.
  Use explicit wrapping operations for Java overflow and checked arithmetic
  for input sizes and offsets. Use Euclidean division and remainder for negative
  chunk coordinates. Preserve floating-point precision and evaluation order.
  Avoid fast-math and unverified fused operations. Check optimized and SIMD
  paths against the scalar reference.
- Declare stage dependencies and neighboring reads and writes. Preserve
  earlier visible changes across region and batch boundaries. Discard
  failed mutations and associated placement progress together. Hand
  pending ticks and entity requests to the host. Keep simulation outside
  the engine.
- Test Rust repeatability separately from vanilla compatibility. Vanilla varied
  even in frozen trials. Preserve mismatches, investigate causes and never hide
  differences with a global tolerance or seed-specific fixes. Record version,
  seed, bounds, settings, order, tick mode and fields compared. Distinguish
  `unimplemented`, `partial`, `implemented`, `verified`, `order-dependent` and
  `divergent`. Limit verification claims to the evidence. A black-box save
  comparison cannot establish equality of intermediate generation stages.

## Performance and concurrency

- Keep generation and waits for neighbors off the server tick path. Bound
  in-flight work, coalesce shared demand and discard stale results. Verify
  [player request latency and tick impact](docs/project/performance.md#live-exploration)
  from the first live trial.
- Design for [parallel generation within a single job](docs/project/generation-pipeline.md#parallel-generation-within-one-world).
  Independent chunks in one dimension and region must be able to use multiple
  workers from the host's CPU budget. Keep file publication separate from CPU
  scheduling. Test actual overlap and compare equivalent runs with one worker.
- Prefer owned data, immutable shared inputs, bounded worker pools and queues,
  explicit memory budgets and cooperative cancellation. Propagate worker
  failures. Avoid nested pools, per-chunk threads and global mutable state.
  Document lock order. Keep expensive generation and unrelated I/O outside
  critical sections. Never depend on sleep timing for synchronization.
- Favor contiguous buffers, reusable scratch space and pre-resolved numeric
  IDs in hot loops. Avoid per-block locks, allocation, cloning and logging.
  Profile before optimizing. Record a reproducible baseline, workload, hardware,
  timing, memory impact and correctness checks for substantial optimizations.
  Separate generation, persistence and end-to-end measurements.

## Dependencies and repository hygiene

- Apply [GPL-3.0-only](LICENSE) to all first-party work we can license, including
  standalone libraries, tooling, tests, examples and documentation. Set
  `license.workspace = true` in each Cargo package. Preserve third-party
  licenses and notices. Check provenance and distribution rights before
  importing code or data.
- Prefer the standard library for simple tasks. Review new dependencies for
  maintenance, security, license, native build requirements, unsafe internals
  and enabled features. Minimize duplicate versions and pin Git revisions.
  Commit `Cargo.lock`. Keep production builds on stable Rust.
- Keep Minecraft JARs, decompiled material, saves, credentials, local environments
  and build output out of Git. Preserve unrelated work. Keep changes focused,
  update relevant docs and use [Conventional Commits](https://www.conventionalcommits.org/)
  when committing. Record consequential design decisions and their tradeoffs.

## Keep documentation current

- **Update affected documentation in the same change as the implementation.**
  Check documentation during development and before handoff. A behavior change
  is incomplete while its instructions, examples or help text are stale.
- For every added, changed or removed command, flag, argument or default, keep
  CLI help and the [command reference](docs/user-guide/commands.md) in sync.
  Cover syntax, units, defaults, limits, output, side effects and exit codes.
  Run the affected examples against the current binary and check error cases.
- For egui changes, update the [user guide](docs/user-guide/README.md) with
  the current control names, steps and equivalent CLI commands. Verify that
  copied commands reproduce the same settings.
- Update the [README](README.md) for setup or quick-start changes and the
  [project docs](docs/project/README.md) for architecture, compatibility or
  testing changes. Keep the black-box tooling under `test/` and its instructions
  in the [testing guide](docs/project/testing.md).
- Keep planned features and prototypes clearly labeled in `docs/project/`.
  Document working commands in `docs/user-guide/`. Update the
  [documentation index](docs/README.md) and check links when pages move.
- When a requirement changes status, update its
  [feature matrix](docs/project/feature-matrix.md) entry with the scope tested
  and evidence. Keep the milestone exit checks consistent with approved scope.

## Verification

Add tests with behavior changes and regression cases with fixes. Cover negative
coordinates, borders, extreme seeds, corrupted input and interrupted writes as
applicable. Use property tests for invariants and fuzz parsers where useful.
Never weaken tests to make a change pass. Report any checks skipped or blocked.

Run the Rust checks below before handing off Rust changes. CI treats warnings
as errors, including documentation warnings.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings -F unsafe-code
cargo test --workspace --all-features --locked
cargo test --workspace --all-features --release --locked
cargo build --workspace --all-features --release --locked
cargo doc --workspace --all-features --no-deps --locked
```

For Python tooling, run `python -m unittest discover -s test/vanilla -v`
from the repository root in the project environment.
Follow the [reference runner instructions](docs/project/testing.md)
when testing vanilla parity. Pin the JAR, data, version and settings for each
fixture. Keep large server experiments separate from routine unit tests.
For shared changes run both providers' applicable regressions. Verify library
and headless builds independently from the all-features build. For live
integration check overlapping requests, cancellation, region boundaries,
activation and reload against matching vanilla inputs. Report observed
results, skipped checks and remaining gaps.
