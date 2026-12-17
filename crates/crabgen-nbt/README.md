# crabgen-nbt

A standalone, safe Rust codec for named Java Edition NBT compounds. The
library preserves root names, nested values, numeric widths and list element
types, including the type of an empty list. It serializes compound keys in
sorted order. Retain the original bytes separately when exact byte equality
matters.

## Reading and writing

Use `decode` and `encode` for raw documents such as decompressed Anvil records.
Use `decode_gzip` and `encode_gzip` for a single gzip member, for example
`level.dat`. The caller owns file access and decompression of region records.

```rust
use crabgen_nbt::{Document, Limits, Tag, decode, encode};

fn round_trip() -> Result<(), crabgen_nbt::Error> {
    let mut doc = Document::default();
    doc.root.insert("DataVersion".into(), Tag::Int(5136));
    let limits = Limits::default();
    let raw = encode(&doc, limits)?;
    let copy = decode(&raw, limits)?;
    assert_eq!(copy.root.get("DataVersion").and_then(Tag::as_int), Some(5136));
    Ok(())
}
```

## Bounds and failures

Set limits per document and bound reads at the file boundary too. The defaults
allow 16 MiB of raw data, 16 MiB of compressed input or output, 131,072 tags
and 64 nested containers including the root. Depth has a hard ceiling of 128.
List elements count individually. Each primitive array counts as one tag and
its payload consumes the raw byte budget. Budget additional memory for the
parsed tree and compression buffers when scheduling concurrent tasks.

The parser rejects duplicate names, negative lengths, malformed or trailing
data and unsupported type IDs. Text uses the
[Java modified UTF-8 format](https://docs.oracle.com/en/java/javase/25/docs/api/java.base/java/io/DataInput.html).
It accepts canonical representations of Unicode scalar values, including NUL
and supplementary characters. It rejects unpaired surrogates and noncanonical
encodings to avoid lossy updates. Errors include a byte offset and a typed
cause. A successful parse alone does not validate a world's game data.

## Verification

From the workspace root, run `cargo test -p crabgen-nbt --locked`. Tests cover
Java string bytes, signed widths, floating-point bit patterns, truncated and
mutated samples, malicious lengths, nesting limits and gzip checksums.

The [round-trip example](examples/nbt_roundtrip.rs) reads a raw or gzip
document on standard input and emits the same format on standard output.
To compare with an independent decoder, install the
[Python testing dependencies](../../docs/project/testing.md#set-up-the-python-tools),
run `cargo build --release --example nbt_roundtrip -p crabgen-nbt --locked`
and use the following Python from the workspace root with an existing pilot.

```python
from pathlib import Path
import gzip, io, os, subprocess, sys
import nbtlib

sys.path.insert(0, "test/vanilla")
from compare import canonical

tool = Path("target/release/examples/nbt_roundtrip")
if os.name == "nt":
    tool = tool.with_suffix(".exe")

def read(raw):
    doc = nbtlib.File.parse(io.BytesIO(gzip.decompress(raw)))
    return doc.root_name, canonical(doc)

original = Path("test/runs/pilot/02-frozen/world/level.dat").read_bytes()
result = subprocess.run([tool], input=original, capture_output=True, check=True)
assert read(original) == read(result.stdout)
```

Licensed under [GPL-3.0-only](../../LICENSE).
