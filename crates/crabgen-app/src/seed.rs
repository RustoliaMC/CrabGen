//! Java Edition seed selection. Resolve user input once per world.

use crabgen_worldgen::random::java_string_hash;

/// A numeric seed, a text seed converted with Java's string hash, or a
/// request to select a fresh seed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeedInput {
    /// A signed 64-bit seed, including zero.
    Number(i64),
    /// The signed hash of the trimmed UTF-16 text.
    TextHash(i32),
    /// Assign a fresh seed when resolving this request.
    Random,
}

impl SeedInput {
    /// Interpret the level seed using Java Edition 26.4 rules.
    ///
    /// Empty input requests a random seed. Numbers outside the signed 64-bit
    /// range fall back to text just like other non-numeric input.
    ///
    /// ```
    /// use crabgen_app::seed::SeedInput;
    /// assert_eq!(SeedInput::parse(" -0 "), SeedInput::Number(0));
    /// assert_eq!(SeedInput::parse("abc"), SeedInput::TextHash(96_354));
    /// assert_eq!(SeedInput::parse(" "), SeedInput::Random);
    /// ```
    #[must_use]
    pub fn parse(input: &str) -> Self {
        // Java String.trim removes only code points up to U+0020.
        let input = input.trim_matches(|c| c <= ' ');
        if input.is_empty() {
            return Self::Random;
        }
        decimal(input).map_or_else(|| Self::TextHash(java_string_hash(input)), Self::Number)
    }

    /// Resolve the seed. Keep the resulting number when duplicating or resuming work.
    ///
    /// # Errors
    ///
    /// Returns the system random source error if a random seed cannot be selected.
    pub fn resolve(self) -> Result<i64, getrandom::Error> {
        match self {
            Self::Number(seed) => Ok(seed),
            Self::TextHash(hash) => Ok(i64::from(hash)),
            Self::Random => getrandom::u64().map(u64::cast_signed),
        }
    }
}

fn decimal(input: &str) -> Option<i64> {
    if input.is_ascii() {
        return input.parse().ok();
    }
    // Long.parseLong examines UTF-16 units individually. Supplementary
    // digits therefore cause the entire seed to fall back to text.
    let (negative, digits) = match input.as_bytes().first()? {
        b'-' => (true, input.get(1..)?),
        b'+' => (false, input.get(1..)?),
        _ => (false, input),
    };
    // Accumulate negatively so MIN is representable.
    let value = digits.encode_utf16().try_fold(0_i64, |n, unit| {
        n.checked_mul(10)?.checked_sub(i64::from(digit(unit)?))
    })?;
    if negative {
        Some(value)
    } else {
        value.checked_neg()
    }
}

fn digit(unit: u16) -> Option<u16> {
    // Starts of ten-digit ranges, measured with Character.digit(char, 10)
    // over all UTF-16 units on the reference JDK 25.
    const ZEROS: &[u16] = &[
        0x0030, 0x0660, 0x06f0, 0x07c0, 0x0966, 0x09e6, 0x0a66, 0x0ae6, 0x0b66, 0x0be6, 0x0c66,
        0x0ce6, 0x0d66, 0x0de6, 0x0e50, 0x0ed0, 0x0f20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946,
        0x19d0, 0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0,
        0xa9f0, 0xaa50, 0xabf0, 0xff10,
    ];
    let index = ZEROS.partition_point(|&zero| zero <= unit).checked_sub(1)?;
    let digit = unit - ZEROS[index];
    (digit < 10).then_some(digit)
}

#[cfg(test)]
mod tests {
    use super::SeedInput::{self, Number, Random, TextHash};

    #[test]
    fn matches_java_26_4_world_options_parse_seed() {
        for (input, expected) in [
            ("", Random),
            ("\t \r", Random),
            ("  -0 ", Number(0)),
            ("+12345", Number(12345)),
            ("-9223372036854775808", Number(i64::MIN)),
            ("9223372036854775807", Number(i64::MAX)),
            ("9223372036854775808", TextHash(-1_773_151_197)),
            ("  abc  ", TextHash(96_354)),
            ("123a", TextHash(1_509_487)),
            ("CrabGen", TextHash(-1_605_467_072)),
            ("🦀", TextHash(1_772_802)),
            ("\u{104a0}", TextHash(1_770_687)),
            ("１٢3", Number(123)),
            ("\u{a0}5\u{a0}", TextHash(155_563)),
        ] {
            assert_eq!(SeedInput::parse(input), expected, "{input:?}");
        }
    }

    #[test]
    fn resolves_numeric_and_text_once() {
        assert_eq!(SeedInput::parse("0").resolve().unwrap(), 0);
        assert_eq!(
            SeedInput::parse("CrabGen").resolve().unwrap(),
            -1_605_467_072
        );
        let seed = Random.resolve().unwrap();
        assert_eq!(Number(seed).resolve().unwrap(), seed);
    }
}
