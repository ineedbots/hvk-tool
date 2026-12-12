//! Deterministic candidate indexing shared by CPU verification and the GPU kernel.
use super::{Result, identifier};
use std::{collections::BTreeSet, ops::Range};

pub struct Plan {
    pub words: Vec<String>,
    pub parts: u32,
    pub prefix: String,
    pub suffix: String,
    pub separator: String,
    pub total: u64,
}

impl Plan {
    pub fn new(
        words: Vec<String>,
        parts: u32,
        prefix: String,
        suffix: String,
        separator: String,
    ) -> Result<Self> {
        Self::build(words, parts, prefix, suffix, separator, false)
    }

    pub fn paths(
        words: Vec<String>,
        parts: u32,
        prefix: String,
        suffix: String,
        separator: String,
    ) -> Result<Self> {
        Self::build(
            words,
            parts,
            prefix.replace('\\', "/"),
            suffix.replace('\\', "/"),
            separator.replace('\\', "/"),
            true,
        )
    }

    fn build(
        words: Vec<String>,
        parts: u32,
        prefix: String,
        suffix: String,
        separator: String,
        paths: bool,
    ) -> Result<Self> {
        if words.is_empty()
            || !(1..=8).contains(&parts)
            || words.iter().any(|s| {
                !(if paths {
                    super::asset_path(s.as_bytes())
                } else {
                    identifier(s.as_bytes())
                }) || !s.is_ascii()
                    || s.bytes().any(|b| b.is_ascii_uppercase())
            })
        {
            return Err(
                "words must be nonempty lowercase ASCII identifiers; parts must be 1..8".into(),
            );
        }
        let max_length = words.iter().map(String::len).max().unwrap() * parts as usize
            + prefix.len()
            + suffix.len()
            + separator.len() * (parts as usize - 1);
        if max_length > 1023
            || [&prefix, &suffix, &separator].iter().any(|s| {
                !s.bytes().all(|b| {
                    b.is_ascii_alphanumeric() || b == b'_' || (paths && b"/.-".contains(&b))
                })
            })
            || (!paths && prefix.as_bytes().first().is_some_and(u8::is_ascii_digit))
        {
            return Err("patterns must produce ASCII identifiers of at most 1023 bytes".into());
        }
        let total = (words.len() as u64)
            .checked_pow(parts)
            .ok_or("combination space exceeds u64")?;
        let plan = Self {
            words,
            parts,
            prefix,
            suffix,
            separator,
            total,
        };
        if paths && !super::asset_path(plan.candidate(0).as_bytes()) {
            return Err(
                "pattern must produce a relative asset path without empty or dot components".into(),
            );
        }
        Ok(plan)
    }

    pub fn candidate(&self, mut index: u64) -> String {
        let mut indices = [0usize; 8];
        for i in (0..self.parts as usize).rev() {
            indices[i] = (index % self.words.len() as u64) as usize;
            index /= self.words.len() as u64;
        }
        let mut name = self.prefix.clone();
        for (i, &word) in indices[..self.parts as usize].iter().enumerate() {
            if i != 0 {
                name.push_str(&self.separator);
            }
            name.push_str(&self.words[word]);
        }
        name.push_str(&self.suffix);
        name
    }
}

pub fn cpu(
    plan: &Plan,
    targets: &BTreeSet<u64>,
    range: Range<u64>,
    emit: &mut impl FnMut(String) -> Result<()>,
) -> Result<()> {
    for index in range {
        let name = plan.candidate(index);
        if targets.contains(&hvk_tool::hash::xhash(name.as_bytes())) {
            emit(name)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_indexing_and_patterns() -> Result<()> {
        let paths = Plan::paths(
            vec!["menu".into(), "player".into()],
            2,
            "ui\\pc\\".into(),
            ".lua".into(),
            "_".into(),
        )?;
        assert_eq!(paths.candidate(1), "ui/pc/menu_player.lua");
        let targets = BTreeSet::from([hvk_tool::hash::xhash(b"ui/pc/menu_player.lua")]);
        let mut hits = vec![];
        cpu(&paths, &targets, 0..4, &mut |s| {
            hits.push(s);
            Ok(())
        })?;
        assert_eq!(hits, ["ui/pc/menu_player.lua"]);
        let plan = Plan::new(
            vec!["loadout".into(), "player".into()],
            2,
            "get".into(),
            "id".into(),
            "_".into(),
        )?;
        assert_eq!(plan.total, 4);
        assert_eq!(plan.candidate(0), "getloadout_loadoutid");
        assert_eq!(plan.candidate(3), "getplayer_playerid");
        let targets = BTreeSet::from([hvk_tool::hash::xhash(b"getplayer_loadoutid")]);
        let mut found = vec![];
        cpu(&plan, &targets, 1..3, &mut |s| {
            found.push(s);
            Ok(())
        })?;
        assert_eq!(found, ["getplayer_loadoutid"]);
        assert!(
            Plan::new(
                vec!["a".into()],
                4,
                "1".into(),
                String::new(),
                String::new()
            )
            .is_err()
        );
        Ok(())
    }
}
