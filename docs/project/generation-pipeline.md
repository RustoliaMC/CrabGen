# Selection, traversal and generation

**Standalone scheduling.** Rustolia uses [its own tickets and workers](architecture.md#rustolia)
for the same generation stages. The current [square planner](../../crates/crabgen-app/src/lib.rs) supplies
bounds, counts and lazy [region traversal](traversal.md). The [CPU pool](scheduler.md)
accepts independent terrain tasks. A selection
determines **which** chunks are requested. Traversal chooses **where to work
next**. The version implementation determines **what can run safely**.

## Plan membership before scheduling

1. Validate a [selection](specification-1.0.md#selection-and-planning) in
   signed block coordinates for the chosen dimension. Normalize units, shape,
   extents and anchor. Resolve spawn, saved border and corner inputs before
   traversal. Persist the resolved selection for repeatable resume.
2. Compute a checked bounding box and candidate region range. Each region
   contains 32 × 32 chunk slots. Use Euclidean division and remainder at
   negative coordinates. Produce an empty, full or partial mask per region.
3. Use one membership implementation for counting, planning, generation and
   trimming. Flat-sided and curved shapes need explicit inclusion and tie rules.
   Test tangent edges, negative centers, both corner orders, odd extents and the
   orientation of triangles, polygons and stars. Record boundary fixtures for
   all nine [Chunky shapes](https://github.com/pop4959/Chunky/wiki/Shapes).
4. Count set bits with wide checked totals. Stream masks and use analytic
   counts for full spans. Avoid allocating an item for every world chunk.
   Classify existing slots and blockers independently of membership.

For trim, the universe is the existing records in the selected dimension.
Intersect it with the selection for inside trim, or its complement for outside
trim. Filter by inhabited time only after classification. Preview the exact
candidate set. Include linked entity, POI and sidecar records in the mutation.
Reject ambiguous orphan handling and stale inputs. Never let a generation
support mask enlarge the deletion set.

## One traversal for 1.0.0

Use **region-aligned Hilbert traversal**. Chunky's
[region pattern](https://github.com/pop4959/Chunky/wiki/Patterns) is a useful
locality reference. CrabGen prioritizes Hilbert order **across regions**, with
a dependency-aware scheduler inside the active window. Do not expose a pattern
selector or implement the other Chunky traversal modes in 1.0.0.

- Give a traversal strategy a bounded region domain and membership provider.
  Return a lazy stream of region keys. Keep generation, I/O, ordering of feature
  writes and progress ownership outside the strategy.
- Translate the minimum region coordinates to a local origin. Enclose the
  bounding rectangle in the next power-of-two square. Fix axis orientation
  and a stable traversal revision. A useful first curve visits local regions
  (0,0), (0,1), (1,1), (1,0) for a two-by-two domain.
- Prune entire subtrees outside the selected bounds. Drop empty masks. Avoid
  walking a huge padded square for long, thin rectangles. Translate back to
  signed coordinates with checked arithmetic.
- Admit a bounded window of neighboring regions. Within it, start with small
  work tiles and tune their size using [measurements](performance.md). Tiles
  are a unit of dispatch. Region files are units of storage. Neither determines
  the mathematical order of conflicting writes.

Prove coverage against a simple enumerator on small selections. Include a single
region, axes crossing zero, holes, asymmetric shapes and non-power-of-two bounds.
Require every selected coordinate exactly once and no duplicate commits on
resume. Test ordering separately from the coverage set.

## Generate by stage and neighborhood

The following apply to both version providers and their host. Derive status
names, transitions, required radii and persistence from version evidence.
Internal subdivisions do not imply a safe on-disk completion status.

| Stage | Work and dependency checks |
|---|---|
| Initialize | Resolve built-in registries, dimensions, seed streams, preset and settings. Discover existing chunks and supported partial states. |
| Structures | Determine starts, placement constraints, pieces, references and effects on terrain. Include starts outside the requested selection that can affect it. |
| Biomes | Evaluate climate and resolve the biome volume with version-correct sampling, including neighboring values required by terrain. |
| Terrain | Evaluate density and interpolation, aquifers, base materials, surface rules, noise caves and carvers. Track heightmaps, carving information and fluid postprocessing. |
| Features | Apply ordered structure pieces, ores, springs, vegetation, ice, decorations and other biome features. Preserve random draw order, block entities and loot metadata. |
| Light and population | Initialize and propagate block and sky light across boundaries, resolve heightmaps, initial population, POIs and generation-side updates in version order. |
| Finalize | Preserve pending block and fluid ticks, structures, biome data, entities and all required fields. Serialize the actual completed status only after all prerequisites succeed. |
| Publish | Persist a coherent bundle, verify, record the commit and evict inputs after their last consumer. Finalize spawn and shared metadata through the session. |

## Parallel generation within one world

**J5 requires parallel CPU work even for one job, one dimension and one
region.** The scheduler assigns ready chunk stages to workers in the shared
pool. A region's Hilbert priority controls when its work enters the queue.
Its exclusive writer controls publication. Neither gives a worker exclusive
ownership of all generation in that region.

For example, a 512-block square centered at (256, 256) requests the 1,024
chunks of region (0, 0). With four workers available, the scheduler can dispatch
four independent terrain tiles from that region once their inputs are ready.
When one finishes, a worker can start another ready tile or advance a later
stage whose neighborhood is complete. A feature that reads a neighbor's
pending changes waits for those changes. Unrelated terrain work can continue.

- Keep a bounded set of ready tasks. Schedule only after dependencies, memory
  and worker permits are available. Release workers to other tasks while
  waiting for neighbors or storage. The same scheduler must make progress with
  one worker. Avoid a global barrier between stages.
- Share immutable generation data, keep scratch buffers local to workers and
  assign one owner to each mutable output. Preserve version-defined random
  streams and draw order independently of which worker takes the task.
- Encode and compress finalized chunks using the same CPU budget. Overlap
  generation with bounded storage I/O. Group records for the owning writer
  and count progress only after a [durable commit](job-management.md#commit-and-recovery).
  Slow storage must limit admission before buffers exhaust memory.

See [single-world scaling](performance.md#single-world-scaling) for the
benchmark and [qualification tests](testing.md#qualification-plan-for-100)
for proving concurrency independently of throughput.

### Dependencies and deterministic ordering

- A task key includes world identity, dimension, position and stage. Expand
  requested full chunks into the required earlier stages of neighbors. Derive
  support per stage, never hardcode one padding distance. Deduplicate work in
  flight, share read-only inputs and pin data until its consumers finish.
- Make overlapping reads and writes explicit, including writers outside the
  selection. Respect the provider's dependencies and the actual history of
  neighboring writes. Preserve the resulting random draws. Do not merge
  final block lists in arbitrary worker order.
- Independent tasks may run concurrently. Enforce required dependencies
  or serialize the affected neighborhood. Ensure dependencies
  remain acyclic. Admit required neighbors even outside the current priority
  window. A stalled queue with unfinished tasks must expose the blocked keys.
- Keep fresh support chunks transient unless the version requires persistence.
  Account for any extra saved chunks explicitly. Existing full chunks remain
  protected. Consume compatible partial state where available. If correct
  expansion would overwrite protected data or require unsupported blending,
  reject the operation with context.
- Reconstruct or restore frontier state on resume. Compare deterministic
  fields across workers and tile sizes for equivalent inputs and ordering.
  Test variable outcomes against the [corresponding vanilla history](specification-1.0.md#generation-correctness).

## First test cases

Use the [pilot](vanilla-26.4.md) and two 512-block fixtures centered at
(256, 256) and (0, 0). Compare a one-region selection against a four-region
crossing for coverage and boundary handling. Exercise a tree, vein, light
source and structure spanning a region boundary. Generate a larger surrounding
selection and investigate differences in the shared interior. Test expansion
into missing chunks beside preserved edits and compare resumed runs with
uninterrupted runs. Record the first affected coordinate, state and stage
where observable. Keep the reference comparison independent of Rust codecs.
