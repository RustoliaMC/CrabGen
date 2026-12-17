//! Read one named NBT compound from stdin and emit its canonical re-encoding.
//! Accept both uncompressed and single-member gzip streams.

use crabgen_nbt::{Limits, decode, decode_gzip, encode, encode_gzip};
use std::io::{self, Read, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let limits = Limits::default();
    let max_input = u64::try_from(limits.max_bytes.max(limits.max_compressed_bytes))?;
    let mut bytes = Vec::new();
    io::stdin()
        .lock()
        .take(max_input + 1)
        .read_to_end(&mut bytes)?;
    let result = if bytes.starts_with(&[0x1f, 0x8b]) {
        encode_gzip(&decode_gzip(&bytes, limits)?, limits)?
    } else {
        encode(&decode(&bytes, limits)?, limits)?
    };
    let mut writer = io::stdout().lock();
    writer.write_all(&result)?;
    writer.flush()?;
    Ok(())
}
