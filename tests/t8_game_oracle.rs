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
