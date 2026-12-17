//! Validated big-endian NBT serialization.

use crate::{Compound, Document, Error, ErrorKind, Limits, Tag, TagType, text};

/// Encode one named Java Edition compound in deterministic field order.
///
/// # Errors
///
/// Returns [`Error`] if a length does not fit the wire format, a list
/// contains an element of the wrong type or [`Limits`] are exceeded.
pub fn encode(document: &Document, limits: Limits) -> Result<Vec<u8>, Error> {
    let mut output = Encoder {
        bytes: Vec::new(),
        limits,
    };
    output.limits.count_tags(1, 0)?;
    output.write(&[TagType::Compound as u8])?;
    output.string(&document.name)?;
    output.compound(&document.root, 1)?;
    Ok(output.bytes)
}

struct Encoder {
    bytes: Vec<u8>,
    limits: Limits,
}

impl Encoder {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() > self.limits.max_bytes.saturating_sub(self.bytes.len()) {
            return Err(Error::new(self.bytes.len(), ErrorKind::ByteLimit));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }

    fn string(&mut self, value: &str) -> Result<(), Error> {
        let invalid = Error::new(self.bytes.len(), ErrorKind::InvalidLength);
        let bytes = text::encode(value).ok_or(invalid)?;
        let size = u16::try_from(bytes.len())
            .map_err(|_| Error::new(self.bytes.len(), ErrorKind::InvalidLength))?;
        self.write(&size.to_be_bytes())?;
        self.write(&bytes)
    }

    fn length(&mut self, count: usize) -> Result<(), Error> {
        let len = i32::try_from(count)
            .map_err(|_| Error::new(self.bytes.len(), ErrorKind::InvalidLength))?;
        self.write(&len.to_be_bytes())
    }

    fn compound(&mut self, entries: &Compound, depth: usize) -> Result<(), Error> {
        self.limits.check_depth(depth, self.bytes.len())?;
        self.limits.count_tags(entries.len(), self.bytes.len())?;
        for (name, value) in entries {
            self.write(&[value.tag_type() as u8])?;
            self.string(name)?;
            self.payload(value, depth)?;
        }
        self.write(&[TagType::End as u8])
    }

    fn list(&mut self, ty: TagType, values: &[Tag], depth: usize) -> Result<(), Error> {
        self.limits.check_depth(depth, self.bytes.len())?;
        self.limits.count_tags(values.len(), self.bytes.len())?;
        self.write(&[ty as u8])?;
        self.length(values.len())?;
        for value in values {
            if value.tag_type() != ty {
                return Err(Error::new(self.bytes.len(), ErrorKind::InvalidList));
            }
            self.payload(value, depth)?;
        }
        Ok(())
    }

    fn payload(&mut self, value: &Tag, depth: usize) -> Result<(), Error> {
        match value {
            Tag::Byte(n) => self.write(&n.to_be_bytes()),
            Tag::Short(n) => self.write(&n.to_be_bytes()),
            Tag::Int(n) => self.write(&n.to_be_bytes()),
            Tag::Long(n) => self.write(&n.to_be_bytes()),
            Tag::Float(n) => self.write(&n.to_be_bytes()),
            Tag::Double(n) => self.write(&n.to_be_bytes()),
            Tag::String(s) => self.string(s),
            Tag::List(ty, values) => self.list(*ty, values, depth + 1),
            Tag::Compound(entries) => self.compound(entries, depth + 1),
            Tag::ByteArray(bytes) => {
                self.length(bytes.len())?;
                self.write(bytes)
            }
            Tag::IntArray(values) => {
                self.length(values.len())?;
                for n in values {
                    self.write(&n.to_be_bytes())?;
                }
                Ok(())
            }
            Tag::LongArray(values) => {
                self.length(values.len())?;
                for n in values {
                    self.write(&n.to_be_bytes())?;
                }
                Ok(())
            }
        }
    }
}
