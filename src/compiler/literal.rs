//! Float32 numeral conversion and target-width integer literal checks.
use crate::bytecode::Constant;
use crate::{Error, Result};

/// Parse an unsigned numeral token. Unary minus belongs to expression parsing.
/// Integer literal extensions must be explicitly enabled, like reference -L.
pub fn parse(bytes: &[u8], integer_literals: bool) -> Result<Constant> {
    parse_for_target(bytes, integer_literals, crate::bytecode::Target::Pc)
}
/// Parse a numeral token with the target address width for `hi` suffixes.
/// Ordinary numbers narrow from binary64 to float32. Explicitly enabled `hi`
/// values must fit the target; `hl` values must have four low zero bits.
/// Rejects malformed tokens and disabled extensions. Unary minus is handled
/// by expression parsing rather than this unsigned-token API.
/// T8 accepts the tool-specific `xh` suffix for exact 64-bit hash payloads,
/// independently of the legacy integer-literal flag.
pub fn parse_for_target(
    bytes: &[u8],
    integer_literals: bool,
    target: crate::bytecode::Target,
) -> Result<Constant> {
    let s = std::str::from_utf8(bytes).map_err(|_| Error::new("non-ASCII numeral"))?;
    if !s.is_ascii() || s.is_empty() {
        return Err(Error::new("malformed number"));
    }
    let lower = s.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        if let Some(digits) = hex.strip_suffix("xh") {
            if target.generation() != crate::bytecode::Generation::T8 {
                return Err(Error::new("XHash literals require a T8 target"));
            }
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::new("malformed XHash literal"));
            }
            return u64::from_str_radix(digits, 16)
                .map(Constant::XHash)
                .map_err(|_| Error::new("XHash literal exceeds 64 bits"));
        }
        if hex.ends_with("hi") || hex.ends_with("hl") {
            if !integer_literals {
                return Err(Error::new(
                    "integer literal extensions require explicit enablement",
                ));
            }
            let suffix = &hex[hex.len() - 2..];
            let digits = &hex[..hex.len() - 2];
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(Error::new("malformed integer literal"));
            }
            // C strtoull saturates on overflow; match that before suffix checks.
            let mut value = 0u64;
            for b in digits.bytes() {
                value = value
                    .saturating_mul(16)
                    .saturating_add(u64::from((b as char).to_digit(16).unwrap()));
            }
            return if suffix == "hi" {
                if target.size_width() == 4 && value > u64::from(u32::MAX) {
                    return Err(Error::new(
                        "integer literal too large for 32-bit lightuserdata",
                    ));
                }
                Ok(Constant::LightUserData(value))
            } else if value & 15 != 0 {
                Err(Error::new("60-bit literal must have lowest 4 bits zero"))
            } else {
                Ok(Constant::Ui64(value))
            };
        }
        return Ok(Constant::Number((hex_number(hex)? as f32).to_bits()));
    }
    let mut parts = lower.split('e');
    let mantissa = parts.next().unwrap();
    let exponent = parts.next();
    if parts.next().is_some() {
        return Err(Error::new("malformed number"));
    }
    let mut dots = 0;
    let mut digits = 0;
    for b in mantissa.bytes() {
        if b == b'.' {
            dots += 1;
        } else if b.is_ascii_digit() {
            digits += 1;
        } else {
            return Err(Error::new("malformed number"));
        }
    }
    if dots > 1 || digits == 0 {
        return Err(Error::new("malformed number"));
    }
    if let Some(exponent) = exponent {
        let exponent = exponent
            .strip_prefix('+')
            .or_else(|| exponent.strip_prefix('-'))
            .unwrap_or(exponent);
        if exponent.is_empty() || !exponent.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::new("malformed exponent"));
        }
    }
    // Reference strtod first rounds to binary64, then assigns to lua_Number
    // (float32). Parsing directly to f32 can differ through double rounding.
    let value: f64 = s.parse().map_err(|_| Error::new("malformed number"))?;
    Ok(Constant::Number((value as f32).to_bits()))
}

// Correctly round the exact hexadecimal integer significand to binary64 before
// narrowing to float32, matching strtod followed by assignment to lua_Number.
fn hex_number(text: &str) -> Result<f64> {
    let (digits, exponent) = if let Some((digits, exp)) = text.split_once('p') {
        if exp.is_empty() || !exp.bytes().all(|b| b.is_ascii_digit()) {
            return Err(Error::new("malformed hexadecimal exponent"));
        }
        let exponent = exp.bytes().fold(0usize, |n, b| {
            n.saturating_mul(10).saturating_add((b - b'0') as usize)
        });
        (digits, exponent)
    } else {
        (text, 0)
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::new("malformed hexadecimal number"));
    }
    let mut bits = 0usize;
    let mut head = 0u64;
    let mut sticky = false;
    for b in digits.bytes() {
        let nibble = (b as char).to_digit(16).unwrap();
        for shift in (0..4).rev() {
            let bit = (nibble >> shift) & 1;
            if bits == 0 && bit == 0 {
                continue;
            }
            bits += 1;
            if bits <= 54 {
                head = (head << 1) | u64::from(bit);
            } else {
                sticky |= bit != 0;
            }
        }
    }
    if bits == 0 {
        return Ok(0.0);
    }
    let mut power = bits.saturating_sub(1).saturating_add(exponent);
    let mantissa = if bits <= 53 {
        head << (53 - bits)
    } else {
        let guard = head & 1;
        let mut rounded = head >> 1;
        if guard != 0 && (sticky || rounded & 1 != 0) {
            rounded += 1;
        }
        if rounded == 1u64 << 53 {
            power = power.saturating_add(1);
            rounded >>= 1;
        }
        rounded
    };
    if power > 1023 {
        return Ok(f64::INFINITY);
    }
    Ok(f64::from_bits(
        ((power as u64 + 1023) << 52) | (mantissa & ((1u64 << 52) - 1)),
    ))
}
