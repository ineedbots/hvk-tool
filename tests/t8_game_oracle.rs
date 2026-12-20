//! Public authored-source fingerprints from the pinned shipping T8 PC compiler.
use hvk_tool::{
    bytecode::{self, Target},
    compiler::codegen,
    decompiler::{self, XHashNames},
};
use sha2::{Digest, Sha256};

#[test]
fn shipping_compiler_fingerprints_and_recovery() {
    let mappings = XHashNames::parse(include_bytes!("fixtures/t8-oracle-hashes.csv")).unwrap();
    for line in include_str!("fixtures/t8-game-oracle.tsv")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 3);
        let source = fields[0];
        let integers = fields[1].parse::<bool>().unwrap();
        let compile = |source: &str| {
            codegen::compile_for_target(source.as_bytes(), "ui/oracle.lua", integers, Target::T8Pc)
                .unwrap()
        };
        let chunk = compile(source);
        let bytes = bytecode::write(&chunk).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            fields[2],
            "{source}"
        );
        let recovered =
            decompiler::decompile_with_mappings(&chunk, "ui/oracle.lua", &[], &mappings).unwrap();
        assert_eq!(
            bytes,
            bytecode::write(&compile(&recovered)).unwrap(),
            "{source}"
        );
    }
}

#[test]
fn unverified_profiles_retain_double_product_modulo_folding() {
    let a = 1.0_f32;
    let b = 1e-30_f32;
    let retained = (f64::from(a) - f64::from((a / b).floor()) * f64::from(b)) as f32;
    assert_ne!(retained.to_bits(), 0);
    for target in [Target::T8Ps4, Target::Xbox360, Target::Ps4] {
        let chunk =
            codegen::compile_for_target(b"return 1 % 1e-30", "ui/oracle.lua", false, target)
                .unwrap();
        assert!(
            chunk
                .main
                .constants
                .contains(&bytecode::Constant::Number(retained.to_bits())),
            "{target:?}"
        );
    }
}
