//! Target-specific wrapping djb2 for logical source/function identities.
use crate::{Error, Result, bytecode::Target};

/// Compute T6 wrapping djb2, taking every second byte as a signed contribution.
/// Starts at 5381 and does not truncate or normalize the supplied bytes.
pub fn cod_hash(bytes: &[u8]) -> u32 {
    cod_hash_for_target(bytes, Target::Pc)
}

/// Compute the target's function-name hash: T8 and standard T7 profiles sample every byte;
/// T6 and T7 PS4 hash2 compatibility chunks sample every second byte.
/// Signed contributions wrap.
pub fn cod_hash_for_target(bytes: &[u8], target: Target) -> u32 {
    let stride = target.hash_stride();
    bytes.iter().step_by(stride).fold(5381u32, |h, &byte| {
        h.wrapping_mul(33).wrapping_add(byte as i8 as i32 as u32)
    })
}

/// Validate a logical chunk path, normalize backslashes, and prepend `@`.
/// Rejects empty/non-ASCII paths, embedded NUL and an existing `@` prefix.
/// Case is preserved; the path need not correspond to a file on disk.
pub fn source_identity(path: &str) -> Result<String> {
    if !path.is_ascii() || path.is_empty() || path.starts_with('@') || path.contains('\0') {
        return Err(Error::new(
            "chunk path must be nonempty ASCII without @ prefix or NUL",
        ));
    }
    Ok(format!("@{}", path.replace('\\', "/")))
}

/// Hash the concatenation of an internal source identity and optional name.
/// The source length controls which name bytes participate in the stride.
/// This low-level helper does not truncate names or validate source identities.
pub fn function_hash(source: &str, name: Option<&str>) -> u32 {
    function_hash_for_target(source, name, Target::Pc)
}

/// Hash source identity and optional function name with the target's stride.
/// Like [`function_hash`], this does not truncate names or validate identities.
pub fn function_hash_for_target(source: &str, name: Option<&str>, target: Target) -> u32 {
    // Concatenate before applying stride: source length controls name parity.
    let mut bytes = source.as_bytes().to_vec();
    bytes.extend_from_slice(name.unwrap_or_default().as_bytes());
    cod_hash_for_target(&bytes, target)
}

/// Compute the shipping T8 name hash: case-insensitive wrapping FNV-1a,
/// masked to 63 bits after each byte. Empty strings hash to zero; embedded
/// NUL terminates the name and at most 1023 bytes participate.
pub fn xhash(bytes: &[u8]) -> u64 {
    let bytes = bytes.split(|&b| b == 0).next().unwrap_or_default();
    if bytes.is_empty() {
        return 0;
    }
    bytes
        .iter()
        .take(1023)
        .fold(0xcbf29ce484222325u64, |h, &b| {
            let b = b.to_ascii_lowercase() as i8 as i64 as u64;
            (h ^ b).wrapping_mul(0x100000001b3) & 0x7fff_ffff_ffff_ffff
        })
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
