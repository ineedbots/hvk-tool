//! Public profile checks and optional exact verification of the BO4 PC corpus.
use hvk_tool::{
    assembly,
    bytecode::{self, Generation, Target},
    compiler::codegen,
};
#[allow(dead_code)]
mod common;

#[test]
fn explicit_pc_identity_preserves_shared_wire_format() {
    let target = Target::T8Pc;
    assert_eq!(Target::parse("t8-pc").unwrap(), target);
    assert_ne!(target, Target::T8Ps4);
    assert_eq!(target.generation(), Generation::T8);
    assert_eq!(target.size_width(), 8);
    assert!(!target.is_big_endian());
    assert_eq!(target.hash_stride(), 1);
    for source in [
        "return 0xffffffffffffffffxh",
        "local t={[@Engine]=1}; return t, function(x) return (x << 2) | 3 end",
        "require 'ui.example'",
        "function Registry.KnownMember(x) return x+1 end",
    ] {
        let chunk = common::recovery::assert_exact(source, "test.lua", target);
        let bytes = bytecode::write(&chunk).unwrap();
        let ps4 = codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T8Ps4)
            .unwrap();
        assert_eq!(bytes, bytecode::write(&ps4).unwrap());
        assert_eq!(bytecode::read_for_target(&bytes, target).unwrap(), chunk);
        // Shared bytes cannot distinguish PC from PS4: preserve the established default.
        assert_eq!(bytecode::read(&bytes).unwrap().target, Target::T8Ps4);
        for older in [Target::Pc64, Target::T7Pc, Target::T7Ps4] {
            assert!(bytecode::read_for_target(&bytes, older).is_err());
        }
        let text = assembly::disassemble_editable(&chunk).unwrap();
        assert!(text.starts_with(".hvk 1 t8-pc"));
        let rebuilt = assembly::assemble_checked(&text).unwrap();
        assert_eq!(rebuilt.target, target);
        assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes);
    }
    let old = codegen::compile_for_target(b"return 1", "test.lua", false, Target::T7Pc).unwrap();
    assert!(bytecode::read_for_target(&bytecode::write(&old).unwrap(), target).is_err());
}

#[test]
fn pc_external_preimages_keep_the_complete_byte_gate() {
    let name = "qxvHiddenPcIdentifierOpaque";
    let source = format!("function Registry.@{name}(x) return x+1 end");
    let chunk =
        codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T8Pc).unwrap();
    common::recovery::exact_source_with_hash_names(&chunk, "test.lua", &[name.into()]).unwrap();
    assert!(
        hvk_tool::decompiler::decompile_with_hash_names(&chunk, "wrong.lua", &[name.into()])
            .is_err()
    );
}

#[test]
fn cli_roundtrips() {
    common::cli(Target::T8Pc);
}

#[test]
fn manifest_preserves_every_occurrence() {
    let mut hashes = std::collections::BTreeSet::new();
    let mut files = std::collections::BTreeSet::new();
    let mut fastfiles = std::collections::BTreeSet::new();
    for line in include_str!("fixtures/t8-pc/manifest.tsv").lines().skip(1) {
        let f: Vec<_> = line.split('\t').collect();
        assert_eq!(f.len(), 3);
        assert_eq!(f[0].len(), 64);
        assert!(f[0].bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(
            f[1].split('/')
                .all(|s| !s.is_empty() && s != "." && s != "..")
        );
        assert!(files.insert(f[1]));
        let (fastfile, logical) = f[1].split_once('/').unwrap();
        assert_eq!(logical, f[2]);
        assert!(!logical.starts_with("hashed/"));
        hashes.insert(f[0]);
        fastfiles.insert(fastfile);
    }
    assert_eq!(files.len(), 4793);
    assert_eq!(hashes.len(), 4447);
    assert_eq!(fastfiles.len(), 6);
}

/// Verify each occurrence, including duplicates, without skipping source checks.
#[test]
#[cfg_attr(not(hvk_corpus = "T8_PC"), ignore = "requires HVK_T8_PC_ROOT")]
fn shipping_roundtrips() {
    let inputs = include_str!("fixtures/t8-pc/manifest.tsv")
        .lines()
        .skip(1)
        .map(|line| {
            let f: Vec<_> = line.split('\t').collect();
            common::CorpusInput {
                hash: f[0],
                file: f[1],
                logical: f[2],
            }
        });
    common::corpus_inputs(
        Target::T8Pc,
        "HVK_T8_PC_ROOT",
        "HVK_REQUIRE_T8_PC",
        inputs,
        4793,
        None,
    );
}
