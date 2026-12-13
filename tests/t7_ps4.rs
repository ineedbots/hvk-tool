use hvk_tool::{
    bytecode::{self, Generation, Target},
    compiler::codegen,
};
#[allow(dead_code)]
mod common;

#[test]
fn ps4_profile_and_shared_header_are_explicit() {
    assert_eq!(Target::parse("t7-ps4").unwrap(), Target::T7Ps4);
    assert_eq!(Target::T7Ps4.generation(), Generation::T7);
    assert_eq!(Target::T7Ps4.size_width(), 8);
    assert_eq!(
        hvk_tool::hash::function_hash_for_target(
            "@ui/ffotd.lua",
            Some("(main chunk)"),
            Target::T7Ps4Hash2
        ),
        0x9908ce29
    );
    assert!(!Target::T7Ps4.is_big_endian());
    assert_eq!(Target::T7Ps4.header(), Target::T7Pc.header());
    for target in [Target::T7Ps4, Target::T7Ps4Hash2] {
        for source in [
            "return 1",
            "return function(a,b) return (a << b) | (a & b) end",
            "local t={1,2}; function t:f(x) return self[1] >> x end; return t",
        ] {
            let chunk = common::recovery::assert_exact(source, "test.lua", target);
            let bytes = bytecode::write(&chunk).unwrap();
            assert_eq!(bytecode::read_for_target(&bytes, target).unwrap(), chunk);
            let detected = bytecode::read(&bytes).unwrap();
            assert_eq!(detected.target, Target::T7Pc);
            let candidates = detected.matching_targets("test.lua").unwrap();
            if target == Target::T7Ps4Hash2 {
                assert_eq!(candidates, [Target::T7Ps4Hash2]);
            } else {
                assert_eq!(candidates, [Target::T7Pc, Target::T7Ps4]);
            }
            assert!(detected.matching_targets("wrong.lua").unwrap().is_empty());
            assert!(bytecode::read_for_target(&bytes, Target::Ps4).is_err());
            let pc =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T7Pc)
                    .unwrap();
            assert_eq!(pc.main.code, chunk.main.code);
            assert_eq!(pc.main.constants, chunk.main.constants);
        }
    }
}

#[test]
fn ps4_cli_roundtrips() {
    common::cli(Target::T7Ps4);
    common::cli(Target::T7Ps4Hash2);
}

#[test]
#[cfg_attr(not(hvk_corpus = "T7_PS4"), ignore = "requires HVK_T7_PS4_ROOT")]
fn shipping_roundtrips() {
    let hash2: std::collections::BTreeSet<_> =
        include_str!("fixtures/t7-ps4/hash2.txt").lines().collect();
    for (target, count, unique) in [(Target::T7Ps4, 6585, 3569), (Target::T7Ps4Hash2, 470, 470)] {
        let inputs = include_str!("fixtures/t7-ps4/manifest.tsv")
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
            .filter(|line| {
                hash2.contains(line.split('\t').next().unwrap()) == (target == Target::T7Ps4Hash2)
            })
            .map(|line| {
                let fields: Vec<_> = line.split('\t').collect();
                assert_eq!(fields.len(), 3);
                common::CorpusInput {
                    hash: fields[0],
                    file: fields[1],
                    logical: fields[2],
                }
            });
        common::corpus_inputs(
            target,
            "HVK_T7_PS4_ROOT",
            "HVK_REQUIRE_T7_PS4",
            inputs,
            count,
            Some(unique),
        );
    }
}

#[test]
fn manifest_preserves_versions_and_duplicate_identities() {
    use std::collections::{BTreeMap, BTreeSet};
    let mut unique = BTreeMap::new();
    let mut paths = BTreeSet::new();
    let mut logicals = BTreeSet::new();
    let mut fastfiles = BTreeSet::new();
    for line in include_str!("fixtures/t7-ps4/manifest.tsv").lines().skip(1) {
        let f: Vec<_> = line.split('\t').collect();
        assert_eq!(f.len(), 3);
        assert_eq!(f[0].len(), 64);
        assert!(f[0].bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(f[1].split('/').all(|part| !part.is_empty() && part != ".."));
        assert!(paths.insert(f[1]));
        let (fastfile, logical) = f[1].split_once('/').unwrap();
        assert_eq!(logical, f[2]);
        assert!(logical.ends_with(".lua"));
        fastfiles.insert(fastfile);
        logicals.insert(logical);
        if let Some(previous) = unique.insert(f[0], logical) {
            assert_eq!(previous, logical);
        }
    }
    let hash2: BTreeSet<_> = include_str!("fixtures/t7-ps4/hash2.txt").lines().collect();
    assert_eq!(hash2.len(), 470);
    assert!(hash2.iter().all(|hash| unique.contains_key(hash)));
    assert_eq!(paths.len(), 7055);
    assert_eq!(unique.len(), 4039);
    assert_eq!(logicals.len(), 3597);
    assert_eq!(fastfiles.len(), 12);
}
