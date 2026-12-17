//! Java `DataInput` modified UTF-8. Supplementary characters are encoded as
//! two surrogate code units and NUL has its own two-byte representation.

fn continuation(input: &mut std::slice::Iter<'_, u8>) -> Option<u16> {
    let byte = *input.next()?;
    (byte & 0xc0 == 0x80).then_some(u16::from(byte & 0x3f))
}

pub(super) fn decode(bytes: &[u8]) -> Option<String> {
    if bytes.is_ascii() && !bytes.contains(&0) {
        return Some(std::str::from_utf8(bytes).ok()?.to_owned());
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut input = bytes.iter();
    while let Some(&byte) = input.next() {
        let unit = match byte {
            1..=127 => u16::from(byte),
            0xc0 if input.next() == Some(&0x80) => 0,
            0xc2..=0xdf => u16::from(byte & 0x1f) << 6 | continuation(&mut input)?,
            0xe0..=0xef => {
                let unit = u16::from(byte & 0x0f) << 12
                    | continuation(&mut input)? << 6
                    | continuation(&mut input)?;
                if unit < 0x800 {
                    return None;
                }
                unit
            }
            _ => return None,
        };
        units.push(unit);
    }
    String::from_utf16(&units).ok()
}

pub(super) fn encode(value: &str) -> Option<std::borrow::Cow<'_, [u8]>> {
    if value.len() > usize::from(u16::MAX) {
        return None;
    }
    if value.is_ascii() && !value.as_bytes().contains(&0) {
        return Some(value.as_bytes().into());
    }
    let mut bytes = Vec::with_capacity(value.len());
    for unit in value.encode_utf16() {
        let [high, low] = unit.to_be_bytes();
        let tail = 0x80 | (low & 0x3f);
        let middle = (high << 2 | low >> 6) & 0x3f;
        match unit {
            1..=127 => bytes.push(low),
            0..=0x7ff => bytes.extend_from_slice(&[0xc0 | middle, tail]),
            _ => bytes.extend_from_slice(&[0xe0 | (high >> 4), 0x80 | middle, tail]),
        }
        if bytes.len() > usize::from(u16::MAX) {
            return None;
        }
    }
    Some(bytes.into())
}
