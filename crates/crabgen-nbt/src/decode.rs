//! Checked big-endian NBT parsing.

use crate::{Compound, Document, Error, ErrorKind, Limits, Tag, TagType, text};

/// Decode one named Java Edition compound, consuming the entire input.
///
/// # Errors
///
/// Returns [`Error`] for malformed, truncated, duplicate or trailing data,
/// unsupported text or an exceeded [`Limits`] budget.
pub fn decode(bytes: &[u8], limits: Limits) -> Result<Document, Error> {
    if bytes.len() > limits.max_bytes {
        return Err(Error::new(limits.max_bytes, ErrorKind::ByteLimit));
    }
    let mut input = Decoder {
        rest: bytes,
        offset: 0,
        limits,
    };
    input.limits.count_tags(1, 0)?;
    if input.tag_type()? != TagType::Compound {
        return Err(Error::new(0, ErrorKind::InvalidRoot));
    }
    let name = input.string()?;
    let root = input.compound(1)?;
    if !input.rest.is_empty() {
        return Err(Error::new(input.offset, ErrorKind::TrailingData));
    }
    Ok(Document { name, root })
}

struct Decoder<'a> {
    rest: &'a [u8],
    offset: usize,
    limits: Limits,
}

impl<'a> Decoder<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let (bytes, rest) = self
            .rest
            .split_at_checked(len)
            .ok_or_else(|| Error::new(self.offset, ErrorKind::Truncated))?;
        self.rest = rest;
        self.offset += len;
        Ok(bytes)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?
            .try_into()
            .map_err(|_| Error::new(self.offset, ErrorKind::Truncated))
    }

    fn tag_type(&mut self) -> Result<TagType, Error> {
        let offset = self.offset;
        TagType::try_from(u8::from_be_bytes(self.fixed()?)).map_err(|kind| Error::new(offset, kind))
    }

    fn string(&mut self) -> Result<String, Error> {
        let len = usize::from(u16::from_be_bytes(self.fixed()?));
        let offset = self.offset;
        text::decode(self.take(len)?).ok_or_else(|| Error::new(offset, ErrorKind::InvalidText))
    }

    fn length(&mut self) -> Result<usize, Error> {
        let offset = self.offset;
        usize::try_from(i32::from_be_bytes(self.fixed()?))
            .map_err(|_| Error::new(offset, ErrorKind::InvalidLength))
    }

    fn compound(&mut self, depth: usize) -> Result<Compound, Error> {
        self.limits.check_depth(depth, self.offset)?;
        let mut entries = Compound::new();
        loop {
            let ty = self.tag_type()?;
            if ty == TagType::End {
                return Ok(entries);
            }
            self.limits.count_tags(1, self.offset)?;
            let offset = self.offset;
            let name = self.string()?;
            let std::collections::btree_map::Entry::Vacant(field) = entries.entry(name) else {
                return Err(Error::new(offset, ErrorKind::DuplicateName));
            };
            field.insert(self.payload(ty, depth)?);
        }
    }

    fn list(&mut self, depth: usize) -> Result<Tag, Error> {
        self.limits.check_depth(depth, self.offset)?;
        let offset = self.offset;
        let ty = self.tag_type()?;
        let len = self.length()?;
        if ty == TagType::End && len != 0 {
            return Err(Error::new(offset, ErrorKind::InvalidList));
        }
        self.limits.count_tags(len, offset)?;
        if len > self.rest.len() {
            return Err(Error::new(self.offset, ErrorKind::Truncated));
        }
        // Nested lists can claim the same remaining input. Grow with consumed
        // elements so that a chain of bogus lengths cannot force large reserves.
        let mut values = Vec::new();
        for _ in 0..len {
            values.push(self.payload(ty, depth)?);
        }
        Ok(Tag::List(ty, values))
    }

    fn array<const N: usize, T>(&mut self, parse: fn([u8; N]) -> T) -> Result<Vec<T>, Error> {
        let len = self
            .length()?
            .checked_mul(N)
            .ok_or_else(|| Error::new(self.offset, ErrorKind::InvalidLength))?;
        let (chunks, _) = self.take(len)?.as_chunks::<N>();
        Ok(chunks.iter().copied().map(parse).collect())
    }

    fn payload(&mut self, ty: TagType, depth: usize) -> Result<Tag, Error> {
        Ok(match ty {
            TagType::End => return Err(Error::new(self.offset, ErrorKind::InvalidList)),
            TagType::Byte => Tag::Byte(i8::from_be_bytes(self.fixed()?)),
            TagType::Short => Tag::Short(i16::from_be_bytes(self.fixed()?)),
            TagType::Int => Tag::Int(i32::from_be_bytes(self.fixed()?)),
            TagType::Long => Tag::Long(i64::from_be_bytes(self.fixed()?)),
            TagType::Float => Tag::Float(f32::from_be_bytes(self.fixed()?)),
            TagType::Double => Tag::Double(f64::from_be_bytes(self.fixed()?)),
            TagType::ByteArray => {
                let len = self.length()?;
                Tag::ByteArray(self.take(len)?.to_vec())
            }
            TagType::String => Tag::String(self.string()?),
            TagType::List => self.list(depth + 1)?,
            TagType::Compound => Tag::Compound(self.compound(depth + 1)?),
            TagType::IntArray => Tag::IntArray(self.array(i32::from_be_bytes)?),
            TagType::LongArray => Tag::LongArray(self.array(i64::from_be_bytes)?),
        })
    }
}
