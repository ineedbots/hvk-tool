use hvk_tool::{bytecode, compiler::codegen, decompiler};
use sha2::{Digest, Sha256};

#[test]
fn every_pinned_c_golden_recovers_and_recompiles_exactly() {
    let Some(root) = std::env::var_os("HVK_GOLDEN_DIR") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_DECOMPILER_GOLDENS").is_none(),
            "HVK_REQUIRE_DECOMPILER_GOLDENS requires HVK_GOLDEN_DIR"
        );
        eprintln!("SKIP: set HVK_GOLDEN_DIR to the 144 C golden fixtures");
        return;
    };
    let root = std::path::PathBuf::from(root);
    let mut count = 0;
    for entry in include_str!("fixtures/decompiler-goldens/manifest.tsv")
        .lines()
        .skip(1)
    {
        let (file, sha256) = entry.split_once('\t').unwrap();
        let bytes = std::fs::read(root.join(file)).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            sha256,
            "{file} identity"
        );
        let chunk = bytecode::read(&bytes).unwrap();
        let source = decompiler::decompile(&chunk, "test.lua")
            .unwrap_or_else(|error| panic!("{file}: {error}"));
        let rebuilt = codegen::compile(source.as_bytes(), "test.lua").unwrap();
        assert_eq!(
            bytecode::write(&rebuilt).unwrap(),
            bytes,
            "{file} round trip"
        );
        count += 1;
    }
    assert_eq!(count, 144);
}
