//! Reproduce target function hashes with valid aliases, not claimed original names.
//! Port of T6Decompiler.cs name constraints; search has a shared work budget.
use super::ast::{Variable, VariableId};
use crate::{Error, Result, bytecode::Target, hash};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Constraint {
    pub suffix: String,
    pub target: u32,
    pub method_suffix: Option<String>,
}

pub(crate) fn named_hash(source: &str, name: &str, target: Target) -> u32 {
    // Compiler debug function names are truncated before hashing.
    hash::function_hash_for_target(source, Some(&name[..name.len().min(511)]), target)
}

fn power(n: usize) -> u32 {
    33u32.wrapping_pow(n as u32)
}
fn inverse(a: u32) -> u32 {
    let mut x = a;
    for _ in 0..5 {
        x = x.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(x)));
    }
    x
}
fn fold(mut h: u32, bytes: impl IntoIterator<Item = u8>) -> u32 {
    for b in bytes {
        h = h.wrapping_mul(33).wrapping_add(b as i8 as i32 as u32);
    }
    h
}
fn charge(work: &mut usize) -> Result<()> {
    *work = work
        .checked_sub(1)
        .ok_or_else(|| Error::new("function-name solver work limit exceeded"))?;
    Ok(())
}
const ALNUM: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

// Recover a short, unwrapped base-33 contribution. Remaining-character bounds
// prune each digit, so T7 can enumerate three suffix bytes instead of five or
// six prefix bytes. Six digits still fit in u64 even when they wrap u32.
fn prefix_digits(value: u64, digits: &mut [u8], work: &mut usize) -> Result<bool> {
    if digits.is_empty() {
        return Ok(value == 0);
    }
    let factor = 33u64.pow((digits.len() - 1) as u32);
    let remaining_sum = (factor - 1) / 32;
    for &byte in ALNUM {
        charge(work)?;
        let Some(rest) = value.checked_sub(u64::from(byte) * factor) else {
            continue;
        };
        if !(48 * remaining_sum..=122 * remaining_sum).contains(&rest) {
            continue;
        }
        digits[0] = byte;
        if prefix_digits(rest, &mut digits[1..], work)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn solve(
    variables: &mut [Variable],
    source: &str,
    constraints: &BTreeMap<VariableId, Vec<Constraint>>,
    globals: &BTreeSet<String>,
    work: &mut usize,
    platform: Target,
) -> Result<()> {
    let stride = if platform.generation() == crate::bytecode::Generation::T7 {
        1
    } else {
        2
    };
    let mut forbidden = globals.clone();
    forbidden.extend(variables.iter().map(|v| v.name.clone()));
    for (&id, cons) in constraints {
        let v = &mut variables[id];
        let cons = cons.clone();
        let mut ordinary = BTreeMap::new();
        for c in &cons {
            charge(work)?;
            if c.method_suffix.is_none()
                && ordinary
                    .insert(c.suffix.clone(), c.target)
                    .is_some_and(|old| old != c.target)
            {
                return Err(Error::new(format!(
                    "conflicting function-name hashes for {}",
                    v.name
                )));
            }
        }
        let matches = |name: &str, c: &Constraint| {
            std::iter::once(c.suffix.as_str())
                .chain(c.method_suffix.as_deref())
                .any(|suffix| named_hash(source, &format!("{name}{suffix}"), platform) == c.target)
        };
        if cons.iter().all(|c| matches(&v.name, c)) {
            continue;
        }
        if v.fixed {
            return Err(Error::new(format!(
                "fixed name {} cannot reproduce its function hashes",
                v.name
            )));
        }
        let prefix = format!("{}_", v.name);
        let mut found = None;
        let lengths = if stride == 1 { 8..=9 } else { 12..=15 };
        for len in lengths {
            let end = source.len() + prefix.len() + len;
            if prefix.len() + len > 511 {
                break;
            }
            let mut possible: Option<BTreeSet<u32>> = None;
            for c in &cons {
                charge(work)?;
                let targets: BTreeSet<_> = std::iter::once(c.suffix.as_str())
                    .chain(c.method_suffix.as_deref())
                    .map(|suffix| {
                        let suffix =
                            &suffix.as_bytes()[..suffix.len().min(511 - prefix.len() - len)];
                        let hashed: Vec<_> = suffix
                            .iter()
                            .copied()
                            .enumerate()
                            .filter(|(index, _)| (end + index).is_multiple_of(stride))
                            .map(|(_, b)| b)
                            .collect();
                        c.target
                            .wrapping_sub(fold(0, hashed.iter().copied()))
                            .wrapping_mul(inverse(power(hashed.len())))
                    })
                    .collect();
                possible = Some(match possible {
                    None => targets,
                    Some(previous) => previous.intersection(&targets).copied().collect(),
                });
            }
            for target in possible.into_iter().flatten() {
                if found.is_some() {
                    break;
                }
                let start = source.len() + prefix.len();
                let slots: Vec<_> = (0..len)
                    .filter(|i| (start + i).is_multiple_of(stride))
                    .collect();
                let h0 =
                    hash::cod_hash_for_target(format!("{source}{prefix}").as_bytes(), platform);
                let k = slots.len();
                let first_len = k - 3;
                let base = h0.wrapping_mul(power(k));
                if platform.generation() == crate::bytecode::Generation::T7 {
                    let max_prefix = 122 * (33u64.pow(first_len as u32) - 1) / 32;
                    for index in 0..62usize.pow(3) {
                        charge(work)?;
                        let mut index = index;
                        let mut tail = [0; 3];
                        for b in &mut tail {
                            *b = ALNUM[index % 62];
                            index /= 62;
                        }
                        let required = target
                            .wrapping_sub(base)
                            .wrapping_sub(fold(0, tail))
                            .wrapping_mul(inverse(power(3)));
                        let mut lifted = u64::from(required);
                        while lifted <= max_prefix {
                            let mut first = [0; 6];
                            if prefix_digits(lifted, &mut first[..first_len], work)? {
                                let name = format!(
                                    "{prefix}{}{}",
                                    String::from_utf8_lossy(&first[..first_len]),
                                    String::from_utf8_lossy(&tail)
                                );
                                if !forbidden.contains(&name)
                                    && cons.iter().all(|c| matches(&name, c))
                                {
                                    found = Some(name);
                                    break;
                                }
                            }
                            lifted += 1u64 << 32;
                        }
                        if found.is_some() {
                            break;
                        }
                    }
                    continue;
                }
                let total = 62usize.pow(first_len as u32);
                let mut first = vec![0u8; first_len];
                for index in 0..total {
                    charge(work)?;
                    let mut index = index;
                    let mut a = 0u32;
                    for b in &mut first {
                        *b = ALNUM[index % 62];
                        index /= 62;
                        a = a.wrapping_mul(33).wrapping_add(u32::from(*b));
                    }
                    let rest = target
                        .wrapping_sub(base)
                        .wrapping_sub(a.wrapping_mul(power(3)));
                    if !(48 * 1089 + 48 * 33 + 48..=122 * 1089 + 122 * 33 + 122).contains(&rest) {
                        continue;
                    }
                    for &b0 in ALNUM {
                        for &b1 in ALNUM {
                            charge(work)?;
                            let b2 = i64::from(rest) - i64::from(b0) * 1089 - i64::from(b1) * 33;
                            if !(0..=127).contains(&b2) || !ALNUM.contains(&(b2 as u8)) {
                                continue;
                            }
                            let chars = first.iter().copied().chain([b0, b1, b2 as u8]);
                            let mut bytes = vec![b'_'; len];
                            for (slot, b) in slots.iter().copied().zip(chars) {
                                bytes[slot] = b;
                            }
                            let name = format!("{prefix}{}", String::from_utf8(bytes).unwrap());
                            if forbidden.contains(&name) {
                                continue;
                            }
                            if cons.iter().all(|c| matches(&name, c)) {
                                found = Some(name);
                                break;
                            }
                        }
                        if found.is_some() {
                            break;
                        }
                    }
                    if found.is_some() {
                        break;
                    }
                }
            }
            if found.is_some() {
                break;
            }
        }
        let name = found.ok_or_else(|| {
            Error::new(format!(
                "could not reproduce function-name hashes for {}",
                v.name
            ))
        })?;
        forbidden.insert(name.clone());
        v.name = name;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn t7_many_named_functions_fit_the_shared_search_budget() {
        let source = "@ui/large_script.lua";
        let mut variables: Vec<_> = (0..100)
            .map(|i| Variable {
                name: format!("f0_local{i}"),
                register: i,
                fixed: false,
            })
            .collect();
        let constraints: BTreeMap<_, _> = (0..100)
            .map(|i| {
                let original = format!("OriginalFunction{i}");
                (
                    i,
                    [".field", ".other"]
                        .map(|suffix| Constraint {
                            suffix: suffix.into(),
                            target: named_hash(
                                source,
                                &format!("{original}{suffix}"),
                                Target::T7Pc,
                            ),
                            method_suffix: None,
                        })
                        .to_vec(),
                )
            })
            .collect();
        let mut work = 1_000_000;
        solve(
            &mut variables,
            source,
            &constraints,
            &BTreeSet::new(),
            &mut work,
            Target::T7Pc,
        )
        .unwrap();
        for (&id, cons) in &constraints {
            for c in cons {
                assert_eq!(
                    named_hash(
                        source,
                        &format!("{}{}", variables[id].name, c.suffix),
                        Target::T7Pc
                    ),
                    c.target
                );
            }
        }
    }

    #[test]
    fn prefix_digit_search_rejects_exhausted_work() {
        let mut budget = 0;
        assert!(
            prefix_digits(100_000, &mut [0; 3], &mut budget)
                .unwrap_err()
                .message
                .contains("work limit")
        );
    }
    #[test]
    fn contradictory_or_exhausted_hash_search_fails_explicitly() {
        let variables = vec![Variable {
            name: "local_name".into(),
            register: 0,
            fixed: false,
        }];
        let conflicting = BTreeMap::from([(
            0,
            vec![
                Constraint {
                    suffix: String::new(),
                    target: 1,
                    method_suffix: None,
                },
                Constraint {
                    suffix: String::new(),
                    target: 2,
                    method_suffix: None,
                },
            ],
        )]);
        let err = solve(
            &mut variables.clone(),
            "@test.lua",
            &conflicting,
            &BTreeSet::new(),
            &mut 1_000,
            Target::Pc,
        )
        .unwrap_err();
        assert!(err.to_string().contains("conflicting"));
        let constraint = BTreeMap::from([(
            0,
            vec![Constraint {
                suffix: String::new(),
                target: 1,
                method_suffix: None,
            }],
        )]);
        let err = solve(
            &mut variables.clone(),
            "@test.lua",
            &constraint,
            &BTreeSet::new(),
            &mut 0,
            Target::Pc,
        )
        .unwrap_err();
        assert!(err.to_string().contains("work limit"));
        let mut fixed = variables;
        fixed[0].fixed = true;
        let err = solve(
            &mut fixed,
            "@test.lua",
            &constraint,
            &BTreeSet::new(),
            &mut 1_000,
            Target::Pc,
        )
        .unwrap_err();
        assert!(err.to_string().contains("fixed name"));
    }
}
