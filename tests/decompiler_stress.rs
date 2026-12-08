use hvk_tool::{bytecode, compiler::codegen, decompiler};
use sha2::{Digest, Sha256};

#[test]
fn generated_sources_match_independent_compilers_and_decompile_exactly() {
    let Some(root) = std::env::var_os("HVK_DECOMPILER_STRESS_ROOT") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_DECOMPILER_STRESS").is_none(),
            "HVK_REQUIRE_DECOMPILER_STRESS requires HVK_DECOMPILER_STRESS_ROOT"
        );
        eprintln!("SKIP: set HVK_DECOMPILER_STRESS_ROOT to the generated stress sources");
        return;
    };
    let root = std::path::PathBuf::from(root);
    let mut count = 0;
    for entry in include_str!("fixtures/decompiler-stress/manifest.tsv")
        .lines()
        .skip(1)
    {
        let columns: Vec<_> = entry.split('\t').collect();
        assert_eq!(columns.len(), 3);
        let source = std::fs::read(root.join(columns[0])).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&source)),
            columns[1],
            "{} source",
            columns[0]
        );
        let chunk = codegen::compile(&source, "test.lua").unwrap();
        let expected = bytecode::write(&chunk).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&expected)),
            columns[2],
            "{} canonical bytes",
            columns[0]
        );
        let recovered = decompiler::decompile(&chunk, "test.lua")
            .unwrap_or_else(|error| panic!("{}: {error}", columns[0]));
        let actual =
            bytecode::write(&codegen::compile(recovered.as_bytes(), "test.lua").unwrap()).unwrap();
        assert_eq!(actual, expected, "{} round trip", columns[0]);
        count += 1;
    }
    assert_eq!(count, 309);
}
