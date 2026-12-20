//! Public authored-source fingerprints captured from the pinned game compiler.
//! The game image is needed only to regenerate them, not to run this test.
use hvk_tool::{
    bytecode::{self, Target},
    compiler::codegen,
    decompiler,
};
use sha2::{Digest, Sha256};

#[test]
fn dedicated_server_compiler_fingerprints_and_recovery() {
    for line in include_str!("fixtures/t7-oracle.tsv")
        .lines()
        .filter(|l| !l.starts_with('#'))
    {
        let fields: Vec<_> = line.split('\t').collect();
        assert_eq!(fields.len(), 3);
        let source = fields[0];
        let integers = fields[1].parse::<bool>().unwrap();
        let chunk =
            codegen::compile_for_target(source.as_bytes(), "ui/oracle.lua", integers, Target::T7Pc)
                .unwrap();
        let bytes = bytecode::write(&chunk).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            fields[2],
            "{source}"
        );
        let recovered = decompiler::decompile(&chunk, "ui/oracle.lua").unwrap();
        let rebuilt = codegen::compile_for_target(
            recovered.as_bytes(),
            "ui/oracle.lua",
            integers,
            Target::T7Pc,
        )
        .unwrap();
        assert_eq!(bytes, bytecode::write(&rebuilt).unwrap(), "{source}");
    }
}
