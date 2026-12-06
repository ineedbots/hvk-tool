//! T6 djb2 with signed-byte contributions and stride two.
use crate::{Error, Result};

pub fn cod_hash(bytes: &[u8]) -> u32 {
    bytes.iter().step_by(2).fold(5381u32, |h, &byte| {
        h.wrapping_mul(33).wrapping_add(byte as i8 as i32 as u32)
    })
}

pub fn source_identity(path: &str) -> Result<String> {
    if !path.is_ascii() || path.is_empty() || path.starts_with('@') || path.contains('\0') {
        return Err(Error::new(
            "chunk path must be nonempty ASCII without @ prefix or NUL",
        ));
    }
    Ok(format!("@{}", path.replace('\\', "/")))
}

pub fn function_hash(source: &str, name: Option<&str>) -> u32 {
    // Concatenate before applying stride: source length controls name parity.
    let mut bytes = source.as_bytes().to_vec();
    bytes.extend_from_slice(name.unwrap_or_default().as_bytes());
    cod_hash(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoreboard_identities() {
        let source = source_identity("ui_mp\\t6\\hud\\scoreboard.lua").unwrap();
        assert_eq!(function_hash(&source, Some("(main chunk)")), 0xc14e50d1);
        assert_eq!(function_hash(&source, None), 0xd34b5b37);
        assert_eq!(
            function_hash("@scoreboard.lua", Some("(main chunk)")),
            0x4d07ab43
        );
    }
    #[test]
    fn signed_bytes_and_parity() {
        assert_eq!(cod_hash(&[255]), 5381u32 * 33 - 1);
        assert_eq!(function_hash("a", Some("bc")), cod_hash(b"abc"));
        assert!(source_identity("é.lua").is_err());
    }
}
