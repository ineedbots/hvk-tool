//! Target-independent numeral conversion for the initial T6 PC compiler.
use crate::bytecode::Constant;
use crate::{Error, Result};

/// Parse an unsigned numeral token. Unary minus belongs to expression parsing.
/// Integer literal extensions must be explicitly enabled, like reference -L.
pub fn parse(bytes: &[u8], integer_literals: bool) -> Result<Constant> {
    let s = std::str::from_utf8(bytes).map_err(|_| Error::new("non-ASCII numeral"))?;
    if !s.is_ascii() || s.is_empty() {
        return Err(Error::new("malformed number"));
    }
    let lower = s.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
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
                let value = u32::try_from(value)
                    .map_err(|_| Error::new("integer literal too large for T6 PC lightuserdata"))?;
                Ok(Constant::LightUserData(value))
            } else if value & 15 != 0 {
                Err(Error::new("60-bit literal must have lowest 4 bits zero"))
            } else {
                Ok(Constant::Ui64(value))
            };
        }
        if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::new("unsupported or malformed hexadecimal number"));
        }
        // All integers through 2^53 are represented exactly by f64. Longer
        // hexadecimal literals need a correctly rounded converter before support.
        let significant = hex.trim_start_matches('0');
        if significant.len() > 13 {
            return Err(Error::new(
                "hexadecimal number exceeds currently supported exact conversion range",
            ));
        }
        let value = if significant.is_empty() {
            0
        } else {
            u64::from_str_radix(significant, 16).unwrap()
        };
        return Ok(Constant::Number((value as f64 as f32).to_bits()));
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
