//! Minecraft compression IDs and strict bounded inflation.

use crate::ErrorKind;
use flate2::{
    Decompress, FlushDecompress, Status,
    bufread::GzDecoder,
    write::{GzEncoder, ZlibEncoder},
};
use std::io::{Read, Write};

/// Encoding of a single chunk. The external flag is stored separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Compression {
    /// Gzip, code 1.
    Gzip = 1,
    /// Zlib, code 2.
    Zlib = 2,
    /// Uncompressed, code 3.
    None = 3,
    /// The lz4-java block stream used by Minecraft, code 4.
    Lz4 = 4,
}

impl TryFrom<u8> for Compression {
    type Error = ErrorKind;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::Gzip),
            2 => Ok(Self::Zlib),
            3 => Ok(Self::None),
            4 => Ok(Self::Lz4),
            other => Err(ErrorKind::UnsupportedCompression(other)),
        }
    }
}

impl Compression {
    pub(crate) fn decode(self, bytes: Vec<u8>, limit: usize) -> Result<Vec<u8>, ErrorKind> {
        match self {
            Self::Gzip => gzip(&bytes, limit),
            Self::Zlib => zlib(&bytes, limit),
            Self::None if bytes.len() > limit => Err(ErrorKind::DecodedLimit),
            Self::None => Ok(bytes),
            Self::Lz4 => decode_blocks(&bytes, limit),
        }
    }

    pub(crate) fn encode(self, bytes: &[u8]) -> Result<Vec<u8>, ErrorKind> {
        match self {
            Self::Gzip => {
                let mut writer = GzEncoder::new(Vec::new(), flate2::Compression::default());
                writer.write_all(bytes).map_err(ErrorKind::Io)?;
                writer.finish().map_err(ErrorKind::Io)
            }
            Self::Zlib => {
                let mut writer = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                writer.write_all(bytes).map_err(ErrorKind::Io)?;
                writer.finish().map_err(ErrorKind::Io)
            }
            Self::None => Ok(bytes.to_vec()),
            Self::Lz4 => encode_blocks(bytes),
        }
    }
}

fn append(out: &mut Vec<u8>, new: &[u8], limit: usize) -> Result<(), ErrorKind> {
    if new.len() > limit - out.len() {
        return Err(ErrorKind::DecodedLimit);
    }
    out.try_reserve(new.len())
        .map_err(|_| ErrorKind::Allocation)?;
    out.extend_from_slice(new);
    Ok(())
}

fn gzip(bytes: &[u8], limit: usize) -> Result<Vec<u8>, ErrorKind> {
    let mut decoder = GzDecoder::new(bytes);
    let mut out = Vec::new();
    let mut buf = [0; 8192];
    loop {
        let count = decoder.read(&mut buf).map_err(ErrorKind::Io)?;
        if count == 0 {
            if !decoder.into_inner().is_empty() {
                return Err(ErrorKind::InvalidStream);
            }
            return Ok(out);
        }
        append(&mut out, &buf[..count], limit)?;
    }
}

fn zlib(bytes: &[u8], limit: usize) -> Result<Vec<u8>, ErrorKind> {
    // The Read adapter can report EOF for a truncated stream. Require a verified
    // trailer and an exact input boundary instead.
    let mut decoder = Decompress::new(true);
    let mut out = Vec::new();
    let mut buf = [0; 8192];
    loop {
        let used = usize::try_from(decoder.total_in()).map_err(|_| ErrorKind::InvalidLength)?;
        let status = decoder
            .decompress(&bytes[used..], &mut buf, FlushDecompress::None)
            .map_err(|err| ErrorKind::Io(err.into()))?;
        let count =
            usize::try_from(decoder.total_out()).map_err(|_| ErrorKind::DecodedLimit)? - out.len();
        append(&mut out, &buf[..count], limit)?;
        if status == Status::StreamEnd {
            if decoder.total_in() != bytes.len() as u64 {
                return Err(ErrorKind::InvalidStream);
            }
            return Ok(out);
        }
        if decoder.total_in() == used as u64 && count == 0 {
            return Err(ErrorKind::InvalidStream);
        }
    }
}

// lz4-java's legacy LZ4Block stream has little-endian lengths, a method
// nibble, and a maximum block size of 2^(10 + low nibble) bytes.
const MAGIC: &[u8; 8] = b"LZ4Block";
const RAW: u8 = 0x10;
const COMPRESSED: u8 = 0x20;
const LEVEL: u8 = 6;

fn checksum(bytes: &[u8]) -> u32 {
    // StreamingXXHash32.asChecksum() exposes only the low 28 bits.
    xxhash_rust::xxh32::xxh32(bytes, 0x9747_b28c) & 0x0fff_ffff
}

fn encode_blocks(bytes: &[u8]) -> Result<Vec<u8>, ErrorKind> {
    let mut out = Vec::new();
    for data in bytes.chunks(1 << (10 + LEVEL)) {
        let compressed = lz4_flex::block::compress(data);
        let (method, payload) = if compressed.len() < data.len() {
            (COMPRESSED, compressed.as_slice())
        } else {
            (RAW, data)
        };
        out.extend_from_slice(MAGIC);
        out.push(method | LEVEL);
        for length in [payload.len(), data.len()] {
            out.extend_from_slice(
                &u32::try_from(length)
                    .map_err(|_| ErrorKind::InvalidLength)?
                    .to_le_bytes(),
            );
        }
        out.extend_from_slice(&checksum(data).to_le_bytes());
        out.extend_from_slice(payload);
    }
    out.extend_from_slice(MAGIC);
    out.push(RAW | LEVEL);
    out.extend_from_slice(&[0; 12]);
    Ok(out)
}

fn decode_blocks(mut bytes: &[u8], limit: usize) -> Result<Vec<u8>, ErrorKind> {
    let mut out = Vec::new();
    loop {
        let ([magic @ .., token], rest) = bytes
            .split_first_chunk::<9>()
            .ok_or(ErrorKind::InvalidStream)?;
        bytes = rest;
        if magic != MAGIC || !matches!(token & 0xf0, RAW | COMPRESSED) {
            return Err(ErrorKind::InvalidStream);
        }
        let mut word = || {
            let (word, rest) = bytes
                .split_first_chunk::<4>()
                .ok_or(ErrorKind::InvalidStream)?;
            bytes = rest;
            Ok::<_, ErrorKind>(u32::from_le_bytes(*word))
        };
        let stored = word()? as usize;
        let length = word()? as usize;
        let expected = word()?;
        if stored == 0 && length == 0 && expected == 0 && bytes.is_empty() {
            return Ok(out);
        }
        if length == 0 || stored == 0 || length > 1 << (10 + (token & 15)) {
            return Err(ErrorKind::InvalidStream);
        }
        if length > limit - out.len() {
            return Err(ErrorKind::DecodedLimit);
        }
        let payload = bytes.split_off(..stored).ok_or(ErrorKind::InvalidStream)?;
        let start = out.len();
        if token & 0xf0 == RAW {
            if stored != length {
                return Err(ErrorKind::InvalidStream);
            }
            append(&mut out, payload, limit)?;
        } else {
            out.try_reserve(length).map_err(|_| ErrorKind::Allocation)?;
            out.resize(start + length, 0);
            let actual = lz4_flex::block::decompress_into(payload, &mut out[start..])
                .map_err(|_| ErrorKind::InvalidStream)?;
            if actual != length {
                return Err(ErrorKind::InvalidStream);
            }
        }
        if checksum(&out[start..]) != expected {
            return Err(ErrorKind::InvalidStream);
        }
    }
}
