# crabgen-data

Read local [vanilla 26.4 generation inputs](../../docs/project/version-data.md)
from Rust. Both the embedded-data cache and the cache with optional reports
are supported. The library does not start Java, invoke Python, download
anything or write to disk.

```rust
use crabgen_data::{DataPack, Error};

fn inspect() -> Result<(), Error> {
    let pack = DataPack::open("test/runs/data-dev/26.4")?;
    let depth = pack.worldgen("density_function", "minecraft:overworld/depth")?;
    let template = pack.bytes("data/minecraft/structure/igloo/top.nbt")?;
    if pack.has_reports() {
        let blocks = pack.json("reports/blocks.json")?;
        assert!(blocks.is_object());
    }
    Ok(())
}
```

## Integrity and memory

Open a completed local cache once, before launching generation jobs. The
reader requires the exact `manifest.json` bytes from the pinned extractor.
It verifies the document identity before parsing names, recomputes the index
fingerprint and matches the SHA-256 of every file. It rejects unexpected
entries, including unrelated directories, links and Windows reparse points.
Keep the cache directory stable while opening it.

The maximum manifest size is 512 KiB. Each member is limited to 8 MiB.
The verified snapshot retains about 6.2 MiB of raw content without reports
or 17.5 MiB with reports, plus the index and allocation overhead. Reuse it
across workers through shared references or an `Arc`. Lookups only access the
snapshot, so a later filesystem edit cannot change data under a running job.

- `paths()` lists the members in sorted relative path order.
- `fingerprint()` identifies this exact set of generation inputs.
- `worldgen(registry, id)` accepts vanilla IDs with an optional `minecraft:`
  prefix. It resolves nested resource paths within one worldgen registry.
- `json(path)` parses one member with round-trip floating-point conversion.
  The version provider is responsible for schema checks and reference resolution.
- `bytes(path)` returns a copy of the original payload, including compression
  for binary NBT templates. Use forward slashes relative to the cache root.

## Tests

Run `cargo test -p crabgen-data --locked` for synthetic cache tests. All
verification failure fixtures are generated locally with temporary files.

For a stock check, [prepare both caches](../../docs/project/version-data.md#prepare-a-cache)
and run the following command from the workspace root.

```sh
cargo test -p crabgen-data --locked --release --test local -- --ignored
```

The local tests check both fingerprints, parse every JSON document, check
the gzip signatures of the 1,511 templates and exercise nested resource
lookups. No game data is included in this package.

Licensed under [GPL-3.0-only](../../LICENSE).
