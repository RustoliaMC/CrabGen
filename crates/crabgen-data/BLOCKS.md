# Java 26.3 and 26.4 block state registry

Load `blocks::BlockRegistry` from a [verified cache](README.md) prepared
with [`--reports`](../../docs/project/version-data.md#prepare-a-cache).
The registry uses `reports/blocks.json` and needs no running server. Load the
desired release with `DataPack::open_for(path, release)` and call
`BlockRegistry::load(&pack)`. Before sharing state IDs, verify
`registry.is_for(&pack)`. A registry constructed from arbitrary JSON via
`BlockRegistry::from_report` has no authenticated release and always fails
this check.

- Resolve common names with `default_state` before generating blocks. Use
  `state_id(name, &properties)` for exact states. The namespace defaults to
  `minecraft:`. A nonempty property set must be complete and contain no
  duplicate keys. Input order does not matter.
- Keep the resulting two-byte `StateId` in memory, scoped to this cache.
  Numeric state IDs, block registry IDs and section palette indices are
  separate domains. Resolve each unique state with `state(id)` before
  writing a palette.
- Use `name()` and `properties()` for a full logical comparison. Use
  `palette_properties()` for the compact save representation. A default
  state has an empty set of saved properties, even when the block defines
  several possible values. Represent all other states with their full set.

The [registry](src/blocks.rs) stores the property vocabulary once per block.
Each property value contributes a digit to a combination index. The index
selects an explicit ID from the report. Row order alone cannot encode this
mapping reliably. Reverse lookup uses a dense array indexed by state ID.
Construction checks all combinations, defaults and ID continuity.

## Verification

Run `cargo test -p crabgen-data --locked --test blocks` for synthetic fixtures.
With reports in `test/runs/data-dev/26.3` and `test/runs/data-dev/26.4`,
run the full report check.

```sh
cargo test -p crabgen-data --locked --release --test blocks -- --ignored
```

The [test](tests/blocks.rs) compares 35,723 state IDs for 1,286 blocks in
26.3 and 37,840 state IDs for 1,311 blocks in 26.4 with their own reports.
It resolves each state from both complete properties and its compact
palette representation. The default deepslate ID differs between releases,
so even a valid index in both reports can refer to a different state.

In a separate check of the 26.4
[first frozen pilot save](../../docs/project/vanilla-26.4.md)
(`02-frozen`, chunks 1008–1039 on each axis), 83,177 entries were bare
names of propertyless blocks, 16,627 were bare names of blocks with
properties and 7,017 had all properties of a nondefault state. This sample
covers 332 distinct states. It does not establish placement parity.
