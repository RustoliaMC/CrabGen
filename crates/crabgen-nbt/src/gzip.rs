//! Single-member gzip compression for named NBT metadata.

use crate::{Document, Error, ErrorKind, Limits, decode, encode};
use flate2::{
    Compression,
    bufread::{GzDecoder, GzEncoder},
};
use std::io::Read;

/// Decompress exactly one gzip member and parse the complete named compound.
///
/// # Errors
///
/// Rejects invalid gzip, trailing data (including additional members), malformed
/// NBT and exceeded byte, tag or depth limits.
pub fn decode_gzip(bytes: &[u8], limits: Limits) -> Result<Document, Error> {
    if bytes.len() > limits.max_compressed_bytes {
        return Err(Error::new(
            limits.max_compressed_bytes,
            ErrorKind::CompressedLimit,
        ));
    }
    let mut input = GzDecoder::new(bytes);
    let payload =
        bounded_read(&mut input, limits.max_bytes, ErrorKind::ByteLimit).map_err(|mut error| {
            if matches!(error.kind, ErrorKind::Gzip(_)) {
                error.offset = bytes.len() - input.get_ref().len();
            }
            error
        })?;
    let rest = input.into_inner();
    if !rest.is_empty() {
        return Err(Error::new(
            bytes.len() - rest.len(),
            ErrorKind::TrailingData,
        ));
    }
    decode(&payload, limits)
}

/// Encode a named compound into a single gzip member.
///
/// # Errors
///
/// Rejects invalid documents and exceeded [`Limits`] as in [`encode`]. Also
/// returns [`Error`] on compression failures or excessive compressed length.
pub fn encode_gzip(document: &Document, limits: Limits) -> Result<Vec<u8>, Error> {
    let bytes = encode(document, limits)?;
    let mut input = GzEncoder::new(bytes.as_slice(), Compression::default());
    bounded_read(
        &mut input,
        limits.max_compressed_bytes,
        ErrorKind::CompressedLimit,
    )
}

fn bounded_read(
    input: &mut impl Read,
    limit: usize,
    exceeded: ErrorKind,
) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let mut buf = [0; 8192];
    loop {
        let len = input
            .read(&mut buf)
            .map_err(|error| Error::new(bytes.len(), ErrorKind::Gzip(error)))?;
        if len == 0 {
            return Ok(bytes);
        }
        if len > limit - bytes.len() {
            return Err(Error::new(limit, exceeded));
        }
        bytes.extend_from_slice(&buf[..len]);
    }
}
