//! Recover T8 hash-field spellings from independently checked preimages.
//! Case aliases preserve FNV-1a keys while satisfying stripped function hashes.
use super::*;

struct Part {
    name: Vec<u8>,
    hash: Option<u64>,
}

/// Use only hash-verified identifier words already present in this chunk.
/// Diagnostic strings in descendants can retain a parent's hashed field name.
pub(super) fn collect_preimages(
    p: &Prototype,
    names: &mut BTreeMap<u64, Vec<u8>>,
    work: &mut usize,
) -> Result<Vec<Vec<u8>>> {
    fn targets(p: &Prototype, hashes: &mut BTreeSet<u64>) {
        for c in &p.constants {
            if let Constant::XHash(h) = c {
                hashes.insert(*h);
            }
        }
        for child in &p.children {
            targets(child, hashes);
        }
    }
    fn strings(
        p: &Prototype,
        hashes: &BTreeSet<u64>,
        names: &mut BTreeMap<u64, Vec<u8>>,
        words: &mut BTreeMap<Vec<u8>, usize>,
        work: &mut usize,
    ) -> Result<()> {
        for c in &p.constants {
            if let Constant::String(Some(s)) = c {
                *work = work
                    .checked_sub(s.len().saturating_mul(3).saturating_add(1))
                    .ok_or_else(|| Error::new("hash preimage search work limit exceeded"))?;
                for word in s.split(|b| !b.is_ascii_alphanumeric() && *b != b'_') {
                    if !crate::decompiler::writer::is_hash_identifier(word) {
                        continue;
                    }
                    let hash = crate::hash::xhash(word);
                    if hashes.contains(&hash) {
                        names.entry(hash).or_insert_with(|| word.to_vec());
                    }
                    let mut start = 0;
                    for i in 0..=word.len() {
                        let boundary = i == word.len()
                            || !word[i].is_ascii_alphabetic()
                            || (i > start
                                && word[i].is_ascii_uppercase()
                                && (word[i - 1].is_ascii_lowercase()
                                    || (word[i - 1].is_ascii_uppercase()
                                        && word.get(i + 1).is_some_and(u8::is_ascii_lowercase))));
                        if boundary {
                            if (2..=24).contains(&(i - start))
                                && word[start..i].iter().all(u8::is_ascii_alphabetic)
                            {
                                *words
                                    .entry(word[start..i].to_ascii_lowercase())
                                    .or_default() += 1;
                            }
                            start = if i < word.len() && word[i].is_ascii_alphabetic() {
                                i
                            } else {
                                i + 1
                            };
                        }
                    }
                }
            }
        }
        for child in &p.children {
            strings(child, hashes, names, words, work)?;
        }
        Ok(())
    }
    let mut hashes = BTreeSet::new();
    targets(p, &mut hashes);
    let mut words = BTreeMap::new();
    strings(p, &hashes, names, &mut words, work)?;
    let mut words: Vec<_> = words.into_iter().collect();
    words.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(words.into_iter().take(400).map(|(word, _)| word).collect())
}

impl Engine<'_, '_> {
    pub(super) fn resolve_hash_function_target(
        &mut self,
        target: &mut Expr,
        expected: u32,
    ) -> Result<()> {
        if self.context.target.generation() != crate::bytecode::Generation::T8 {
            return Ok(());
        }
        let mut cursor = &*target;
        let mut unknown = 0usize;
        let mut hashed = false;
        while let Expr::Index(base, key) = cursor {
            if let Expr::XHash(hash) = &**key {
                hashed = true;
                unknown += usize::from(!self.context.hash_names.contains_key(hash));
            } else if matches!(&**key, Expr::HashName(_)) {
                hashed = true;
            }
            cursor = base;
        }
        if !hashed {
            return Ok(());
        }
        let mut candidates = BTreeSet::new();
        if let Some(stem) = self
            .context
            .identity
            .rsplit('/')
            .next()
            .and_then(|s| s.strip_suffix(".lua"))
        {
            candidates.insert(stem.as_bytes().to_vec());
        }
        if unknown != 0 {
            let work = self
                .prototype
                .constants
                .iter()
                .map(|c| match c {
                    Constant::String(Some(s)) => s.len(),
                    _ => 1,
                })
                .sum::<usize>()
                .saturating_mul(unknown);
            self.charge(work)?;
            for constant in &self.prototype.constants {
                if let Constant::String(Some(bytes)) = constant
                    && crate::decompiler::writer::is_hash_identifier(&bytes[..bytes.len() - 1])
                {
                    candidates.insert(bytes[..bytes.len() - 1].to_vec());
                }
            }
        }
        let mut cursor = &*target;
        let mut missing = Vec::new();
        while let Expr::Index(base, key) = cursor {
            if let Expr::XHash(hash) = &**key
                && !self.context.hash_names.contains_key(hash)
            {
                if let Some(name) = candidates.iter().find(|n| crate::hash::xhash(n) == *hash) {
                    self.context.hash_names.insert(*hash, name.clone());
                } else {
                    missing.push(*hash);
                }
            }
            cursor = base;
        }
        for hash in missing {
            if let Some(name) = self.word_preimage(hash)? {
                self.context.hash_names.insert(hash, name);
            }
        }
        let mut parts = Vec::new();
        fn flatten<'a>(
            e: &'a Expr,
            parts: &mut Vec<Part>,
            candidates: &BTreeSet<Vec<u8>>,
            cache: &BTreeMap<u64, Vec<u8>>,
        ) -> Option<&'a Expr> {
            if let Expr::Index(base, key) = e {
                let head = flatten(base, parts, candidates, cache)?;
                let part = match &**key {
                    Expr::String(name) => Part {
                        name: name.clone(),
                        hash: None,
                    },
                    Expr::HashName(name) => Part {
                        name: name.clone(),
                        hash: Some(crate::hash::xhash(name)),
                    },
                    Expr::XHash(hash) => {
                        let name = cache.get(hash).cloned().or_else(|| {
                            candidates
                                .iter()
                                .find(|s| {
                                    crate::decompiler::writer::is_hash_identifier(s)
                                        && crate::hash::xhash(s) == *hash
                                })
                                .cloned()
                        })?;
                        Part {
                            name,
                            hash: Some(*hash),
                        }
                    }
                    _ => return None,
                };
                parts.push(part);
                Some(head)
            } else {
                Some(e)
            }
        }
        let Some(head) = flatten(target, &mut parts, &candidates, &self.context.hash_names) else {
            return Ok(());
        };
        if !parts.iter().any(|p| p.hash.is_some()) {
            return Ok(());
        }
        let (head, fixed) = match head {
            Expr::Global(name) => (name.clone(), true),
            Expr::Local(id) | Expr::Upvalue(id) => {
                let id = *id;
                let v = &self.context.variables[id];
                let current = (v.name.clone(), v.fixed);
                // Ordinary function fields establish the local table's name
                // hash independently of hashed-field case. Solve those first:
                // lowercased external preimages must not impose inconsistent
                // root-name constraints before their case aliases are solved.
                let ordinary: Vec<_> = self
                    .context
                    .constraints
                    .get(&id)
                    .into_iter()
                    .flatten()
                    .filter(|c| {
                        !c.suffix.contains('@')
                            && !c.method_suffix.as_deref().is_some_and(|s| s.contains('@'))
                    })
                    .cloned()
                    .collect();
                if !v.fixed && !ordinary.is_empty() {
                    self.charge(self.context.variables.len())?;
                    let mut variables = self.context.variables.clone();
                    names::solve(
                        &mut variables,
                        &self.context.identity,
                        &BTreeMap::from([(id, ordinary)]),
                        &self.context.globals,
                        &mut self.context.work,
                        self.context.target,
                    )?;
                    self.context.variables[id].name = variables[id].name.clone();
                    self.context.used_names.insert(variables[id].name.clone());
                    (variables[id].name.clone(), true)
                } else {
                    current
                }
            }
            _ => return Ok(()),
        };
        if fixed {
            let mut solved = None;
            for method in [false, true] {
                let mut name = head.clone();
                let mut ranges = Vec::new();
                for (i, p) in parts.iter().enumerate() {
                    name.push(if method && i + 1 == parts.len() {
                        ':'
                    } else {
                        '.'
                    });
                    if p.hash.is_some() {
                        name.push('@');
                    }
                    let start = name.len();
                    name.push_str(
                        std::str::from_utf8(&p.name)
                            .map_err(|_| Error::new("non-ASCII hash name"))?,
                    );
                    ranges.push((start, name.len()));
                }
                if names::named_hash(&self.context.identity, &name, self.context.target) == expected
                {
                    solved = Some((name, ranges));
                    break;
                }
                let mut bytes = name.into_bytes();
                let mut slots = Vec::new();
                for (p, &(start, end)) in parts.iter().zip(&ranges) {
                    if p.hash.is_some() {
                        for (i, b) in bytes.iter_mut().enumerate().take(end).skip(start) {
                            *b = b.to_ascii_lowercase();
                            if b.is_ascii_lowercase() && i < 511 {
                                slots.push(i);
                            }
                        }
                    }
                }
                let name = String::from_utf8(bytes.clone())
                    .map_err(|_| Error::new("invalid UTF-8 in recovered identifier"))?;
                let base = names::named_hash(&self.context.identity, &name, self.context.target);
                let delta = expected.wrapping_sub(base);
                if delta & 31 != 0 {
                    continue;
                }
                // 36 adjustable case bits keep both halves within 262,144 entries.
                // Longer identifiers retain lowercase outside the bounded window.
                slots.truncate(36);
                let len = bytes.len().min(511);
                let weights: Vec<_> = slots
                    .iter()
                    .map(|&i| {
                        0u32.wrapping_sub(
                            32u32.wrapping_mul(33u32.wrapping_pow((len - 1 - i) as u32)),
                        )
                    })
                    .collect();
                let split = weights.len() / 2;
                let sums = |weights: &[u32]| {
                    let mut sums = vec![0u32; 1usize << weights.len()];
                    for mask in 1..sums.len() {
                        let bit = mask.trailing_zeros() as usize;
                        sums[mask] = sums[mask & (mask - 1)].wrapping_add(weights[bit]);
                    }
                    sums
                };
                self.charge((1usize << split) + (1usize << (weights.len() - split)))?;
                let left = sums(&weights[..split]);
                let right = sums(&weights[split..]);
                let left: std::collections::HashMap<_, _> = left
                    .into_iter()
                    .enumerate()
                    .map(|(mask, sum)| (sum, mask))
                    .collect();
                if let Some((r, l)) = right
                    .iter()
                    .enumerate()
                    .find_map(|(r, &sum)| left.get(&delta.wrapping_sub(sum)).map(|&l| (r, l)))
                {
                    let mask = (r << split) | l;
                    for (i, &slot) in slots.iter().enumerate() {
                        if mask >> i & 1 != 0 {
                            bytes[slot] = bytes[slot].to_ascii_uppercase();
                        }
                    }
                    let name = String::from_utf8(bytes)
                        .map_err(|_| Error::new("invalid UTF-8 in recovered identifier"))?;
                    if names::named_hash(&self.context.identity, &name, self.context.target)
                        == expected
                    {
                        solved = Some((name, ranges));
                        break;
                    }
                }
            }
            let Some((name, ranges)) = solved else {
                return Ok(());
            };
            for (p, (start, end)) in parts.iter_mut().zip(ranges) {
                if p.hash.is_some() {
                    p.name = name.as_bytes()[start..end].to_vec();
                }
            }
        }
        for p in &parts {
            if let Some(hash) = p.hash {
                if crate::hash::xhash(&p.name) != hash {
                    return Err(Error::new("hash-name recovery changed the key"));
                }
                self.context.hash_names.insert(hash, p.name.clone());
            }
        }
        fn apply(e: &mut Expr, parts: &[Part], next: &mut usize) {
            if let Expr::Index(base, key) = e {
                apply(base, parts, next);
                if parts[*next].hash.is_some() {
                    **key = Expr::HashName(parts[*next].name.clone());
                }
                *next += 1;
            }
        }
        apply(target, &parts, &mut 0);
        Ok(())
    }

    // A meet-in-the-middle search combines at most four identifier words
    // already present in this chunk. No game-specific name dictionary is used.
    fn word_preimage(&mut self, target: u64) -> Result<Option<Vec<u8>>> {
        const MASK: u64 = 0x7fff_ffff_ffff_ffff;
        const PRIME: u64 = 0x100000001b3;
        const INVERSE: u64 = {
            let mut x = 1u64;
            let mut i = 0;
            while i < 6 {
                x = x.wrapping_mul(2u64.wrapping_sub(PRIME.wrapping_mul(x)));
                i += 1;
            }
            x & MASK
        };
        fn fold(mut state: u64, word: &[u8]) -> u64 {
            for &b in word {
                state = (state ^ u64::from(b)).wrapping_mul(PRIME) & MASK;
            }
            state
        }
        fn undo(mut state: u64, word: &[u8]) -> u64 {
            for &b in word.iter().rev() {
                state = (state.wrapping_mul(INVERSE) & MASK) ^ u64::from(b);
            }
            state
        }
        if target > MASK {
            return Ok(None);
        }
        let words = std::sync::Arc::clone(&self.context.hash_words);
        if self.context.hash_prefixes.is_none() {
            let mut prefixes = std::collections::HashMap::new();
            for a in &*words {
                self.charge(a.len() + 1)?;
                let first = fold(0xcbf29ce484222325 & MASK, a);
                prefixes.insert(first, a.clone());
                for b in &*words {
                    self.charge(b.len() + 1)?;
                    prefixes.insert(fold(first, b), [a.as_slice(), b].concat());
                }
            }
            self.context.hash_prefixes = Some(std::sync::Arc::new(prefixes));
        }
        let prefixes = std::sync::Arc::clone(
            self.context
                .hash_prefixes
                .as_ref()
                .ok_or_else(|| Error::new("missing hash prefixes"))?,
        );
        for last in &*words {
            self.charge(last.len() + 1)?;
            if let Some(prefix) = prefixes.get(&undo(target, last)) {
                let name = [prefix.as_slice(), last].concat();
                if crate::hash::xhash(&name) == target {
                    return Ok(Some(name));
                }
            }
        }
        for last in &*words {
            self.charge(last.len() + 1)?;
            let state = undo(target, last);
            for before in &*words {
                self.charge(before.len() + 1)?;
                if let Some(prefix) = prefixes.get(&undo(state, before)) {
                    let name = [prefix.as_slice(), before, last].concat();
                    if crate::hash::xhash(&name) == target {
                        return Ok(Some(name));
                    }
                }
            }
        }
        Ok(None)
    }
}
