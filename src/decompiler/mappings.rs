//! Verified T8 display names for TXHASH constants.
use crate::{
    Error, Result,
    bytecode::{MAX_BYTES, MAX_ITEMS},
    hash::xhash,
};
use std::{collections::HashMap, sync::OnceLock};

/// A display dictionary indexed by the compiler's case-insensitive XHash.
/// An empty dictionary (Default) keeps raw literals. Conflicting spellings
/// deliberately resolve to no name, regardless of insertion order.
#[derive(Default)]
pub struct XHashNames(HashMap<u64, Option<String>>);

impl XHashNames {
    /// Common T8 names. Keys are computed with the same routine as native compilation.
    pub fn common() -> &'static Self {
        static COMMON: OnceLock<XHashNames> = OnceLock::new();
        COMMON.get_or_init(|| {
            let mut map = Self::default();
            // Empty names cannot be supplied by CSV, but @"" is an exact zero TXHASH.
            map.add(xhash(b""), "");
            for name in include_str!("t8-names.txt").lines() {
                map.add(xhash(name.as_bytes()), name);
            }
            map
        })
    }

    fn add(&mut self, key: u64, name: &str) {
        self.0
            .entry(key)
            .and_modify(|old| {
                if old.as_deref() != Some(name) {
                    *old = None;
                }
            })
            .or_insert_with(|| Some(name.to_owned()));
    }

    /// Extend the common dictionary with UTF-8 lines of the form hex,name.
    /// The first comma is the separator. Names are literal and retain whitespace.
    /// Reject mismatches, NULs and values that would be truncated by the compiler.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::new("hash map exceeds size limit"));
        }
        let text =
            std::str::from_utf8(bytes).map_err(|_| Error::new("invalid UTF-8 in hash map"))?;
        let mut map = Self(Self::common().0.clone());
        let mut entries = 0;
        for (i, line) in text
            .strip_prefix('\u{feff}')
            .unwrap_or(text)
            .lines()
            .enumerate()
        {
            if line.is_empty() {
                continue;
            }
            entries += 1;
            if entries > MAX_ITEMS {
                return Err(Error::new("too many hash map lines"));
            }
            let invalid = || Error::new(format!("invalid hash map entry on line {}", i + 1));
            let (key, name) = line.split_once(',').ok_or_else(invalid)?;
            let key = key.strip_prefix("0x").unwrap_or(key);
            if key.len() > 16
                || !key.bytes().all(|b| b.is_ascii_hexdigit())
                || name.is_empty()
                || name.len() > 1023
                || name.contains('\0')
            {
                return Err(invalid());
            }
            let key = u64::from_str_radix(key, 16).map_err(|_| invalid())?;
            if xhash(name.as_bytes()) != key {
                return Err(Error::new(format!(
                    "XHash mismatch on hash map line {}",
                    i + 1
                )));
            }
            map.add(key, name);
        }
        Ok(map)
    }

    pub(super) fn lookup(&self, key: u64) -> Option<&str> {
        self.0.get(&key)?.as_deref()
    }

    /// Resolve only canonical lexer-produced strings, with a path that the
    /// quoted-require rewrite reproduces exactly (including dot normalization).
    pub(super) fn require_path(&self, bytes: &[u8]) -> Option<&str> {
        let encoded = std::str::from_utf8(bytes).ok()?.strip_prefix("x64:")?;
        let key = u64::from_str_radix(encoded, 16).ok()?;
        if encoded != format!("{key:x}") {
            return None;
        }
        let name = self.lookup(key)?;
        let normalized = name.replace('.', "/");
        (name.len() <= 255 && xhash(normalized.as_bytes()) == key).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_map_preserves_all_builtin_spellings() {
        let map = XHashNames::parse(include_bytes!("../../data/t8-hash-map.csv")).unwrap();
        for name in include_str!("t8-names.txt").lines() {
            assert_eq!(map.lookup(xhash(name.as_bytes())), Some(name), "{name}");
        }
    }
}
