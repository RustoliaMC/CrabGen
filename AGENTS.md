# CrabGen engineering standards

CrabGen targets offline Minecraft Java Edition world generation in safe Rust. The
current reference is the unmodified 26.4 server. Read the relevant implementation,
tests and [pilot results](docs/project/vanilla-26.4.md) before changing generation behavior.

Use the [1.0.0 specification](docs/project/specification-1.0.md),
[architecture](docs/project/architecture.md) and [roadmap](docs/project/roadmap.md)
when planning changes. Prioritize [vanilla parity](docs/project/roadmap.md#vanilla-parity-first)
on Windows and Linux x86-64. Use stock Java 26.4 as the sole generation
reference, performance baseline and save compatibility test runtime. Write
the vanilla save layout directly. Defer Fabric, Paper, Folia and Canvas
exports, fixtures and server tests until export work resumes. Keep server
choices out of generation, scheduling and job configuration.
Keep the [Anvil package](docs/project/anvil-library.md#independent-distribution)
usable independently of the application.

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

- CrabGen has two user interfaces by design. Use **egui** for the desktop GUI
  and the **CLI** for headless and scripted use. Keep egui optional so the CLI
  builds and runs without a display or GUI dependencies.
- Keep the library independent of both interfaces and the server. Route GUI
  actions and CLI commands through the same typed requests, defaults, validation
  and progress events. The GUI should call the library directly and offer the
  equivalent CLI command for copying. Keep math independent of I/O and storage
  independent of generation. Java and Python are development tools.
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

- A fixed version, seed, generation settings, selection and ordering policy must
  reproduce decoded output across worker counts, tile sizes, execution speeds,
  pause/resume and build profiles. Verify each supported architecture. Do not
  derive generation decisions from wall time, entropy, worker IDs, completion
  order or randomized map iteration.
- Reproduce the version's random sources, draw order and seed derivation.
  Use explicit wrapping operations for Java overflow and checked arithmetic
  for input sizes and offsets. Use Euclidean division and remainder for negative
  chunk coordinates. Preserve floating-point precision and evaluation order.
  Avoid fast-math and unverified fused operations. Check optimized and SIMD
  paths against the scalar reference.
- Declare neighboring reads, writes and dependencies. Order conflicting feature
  placements deterministically. Never let region boundaries change generation.
  Persist pending simulation work for Minecraft. Keep gameplay simulation out
  of the offline engine.
- Test Rust repeatability separately from vanilla compatibility. Vanilla varied
  even in frozen trials. Preserve mismatches, investigate causes and never hide
  differences with a global tolerance or seed-specific fixes. Record version,
  seed, bounds, settings, order, tick mode and fields compared. Distinguish
  `unimplemented`, `partial`, `implemented`, `verified`, `order-dependent` and
  `divergent`. Limit verification claims to the evidence. A black-box save
  comparison cannot establish equality of intermediate generation stages.

## Performance and concurrency

- Design for [parallel generation within a single job](docs/project/generation-pipeline.md#parallel-generation-within-one-world).
  Independent chunks in one dimension and region must be able to use multiple
  workers from the shared CPU pool. Keep file publication separate from CPU
  scheduling. Test actual overlap and compare decoded output with one worker.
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
when testing vanilla parity. Keep large server experiments separate from routine
unit tests. Report observed results and remaining gaps.
