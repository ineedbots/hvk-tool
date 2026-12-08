use hvk_tool::{
    assembly,
    bytecode::{self, Target},
    compiler::codegen,
    decompiler,
};
use sha2::{Digest, Sha256};

#[test]
fn independent_ps5_fixture() {
    let bytes = [
        0x1b, b'L', b'u', b'a', 0x51, 13, 1, 4, 8, 4, 4, 0, 0, 0, 0, 0, 0, 0, // types: u32
        0, 0, 0, 0, // upvalues
        0, 0, 0, 0, // parameters
        2, 2, 0, 0, 0, // vararg, stack
        1, 0, 0, 0, 0, 0, 0, 0, b'_', // code count: u64, alignment
        0, 0, 2, 0x12, // RETURN
        4, 0, 0, 0, // constants: u32
        3, 0, 0, 0x80, 0x3f, // float32 1.0
        11, 8, 7, 6, 5, 4, 3, 2, 1, // ui64
        2, 0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, // lightuserdata
        4, 2, 0, 0, 0, 0, 0, 0, 0, b'a', 0, // string length: u64
        1, 0, 0, 0, 0x78, 0x56, 0x34, 0x12, // hash
        0, 0, 0, 0, // children
    ];
    let chunk = bytecode::read_for_target(&bytes, Target::Ps5).unwrap();
    assert_eq!(chunk.target, Target::Ps5);
    assert_eq!(chunk.main.code, [0x12020000]);
    assert_eq!(
        chunk.main.constants,
        [
            bytecode::Constant::Number(0x3f800000),
            bytecode::Constant::Ui64(0x0102030405060708),
            bytecode::Constant::LightUserData(0xfedcba9876543210),
            bytecode::Constant::String(Some(b"a\0".to_vec()))
        ]
    );
    assert_eq!(chunk.main.hash, Some(0x12345678));
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
    assert_eq!(
        assembly::assemble(&assembly::disassemble(&chunk).unwrap()).unwrap(),
        chunk
    );
    for n in 0..bytes.len() {
        assert!(bytecode::read_for_target(&bytes[..n], Target::Ps5).is_err());
    }
}

#[test]
fn target_compilation_and_exact_recovery() {
    let source = b"local t = {1, 2}; function t:foo(x) return x + self[1] end; return t";
    let pc = codegen::compile(source, "test.lua").unwrap();
    let ps5 = codegen::compile_for_target(source, "test.lua", false, Target::Ps5).unwrap();
    assert_eq!(pc.main, ps5.main);
    let recovered = decompiler::decompile(&ps5, "test.lua").unwrap();
    let rebuilt =
        codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, Target::Ps5).unwrap();
    assert_eq!(
        bytecode::write(&rebuilt).unwrap(),
        bytecode::write(&ps5).unwrap()
    );
}

#[test]
fn supplied_ps5_corpus_is_lossless_and_recovers_exactly() {
    let Some(root) = std::env::var_os("HVK_PS5_ROOT") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_PS5").is_none(),
            "HVK_REQUIRE_PS5 requires HVK_PS5_ROOT"
        );
        eprintln!("SKIP: HVK_PS5_ROOT is unset; private corpus checks were not run");
        return;
    };
    let root = std::path::PathBuf::from(root);
    let mut count = 0;
    let mut failures = Vec::new();
    for row in include_str!("fixtures/ps5/manifest.tsv").lines().skip(1) {
        let (file, hash) = row.split_once('\t').unwrap();
        let bytes = std::fs::read(root.join(file)).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), hash, "{file}");
        let chunk = bytecode::read_for_target(&bytes, Target::Ps5)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(chunk.target, Target::Ps5);
        assert_eq!(bytecode::write(&chunk).unwrap(), bytes, "{file} codec");
        let text = assembly::disassemble(&chunk).unwrap();
        assert_eq!(
            bytecode::write(&assembly::assemble(&text).unwrap()).unwrap(),
            bytes,
            "{file} assembly"
        );
        let editable = assembly::disassemble_editable(&chunk).unwrap();
        assert_eq!(
            bytecode::write(&assembly::assemble_checked(&editable).unwrap()).unwrap(),
            bytes,
            "{file} editable assembly"
        );
        let logical = file.split_once('/').unwrap().1;
        match decompiler::decompile(&chunk, logical) {
            Ok(source) => {
                let rebuilt =
                    codegen::compile_for_target(source.as_bytes(), logical, false, Target::Ps5)
                        .unwrap();
                assert_eq!(
                    bytecode::write(&rebuilt).unwrap(),
                    bytes,
                    "{file} recompile"
                );
            }
            Err(e) => failures.push(format!("{file}: {e}")),
        }
        count += 1;
    }
    assert_eq!(count, 1034);
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn ps5_cli_and_target_mismatch() {
    use std::process::Command;
    let root = std::env::temp_dir().join(format!("hvk-ps5-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let exe = env!("CARGO_BIN_EXE_hvk-tool");
    let source = root.join("source.lua");
    let binary = root.join("compiled.lua");
    let assembly = root.join("script.hvka");
    let restored = root.join("restored.lua");
    let recovered = root.join("recovered.lua");
    std::fs::write(&source, "return 1").unwrap();
    let run = |args: &[&str], input: &std::path::Path, output: &std::path::Path| {
        Command::new(exe)
            .args(args)
            .arg(input)
            .arg("-o")
            .arg(output)
            .output()
            .unwrap()
    };
    let result = run(
        &["--target", "t6-ps5", "compile", "--chunk-path", "test.lua"],
        &source,
        &binary,
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!run(&["disassemble"], &binary, &assembly).status.success());
    assert!(!assembly.exists());
    assert!(
        run(
            &["--target", "t6-ps5", "disassemble", "--editable"],
            &binary,
            &assembly
        )
        .status
        .success()
    );
    assert!(!run(&["assemble"], &assembly, &restored).status.success());
    assert!(!restored.exists());
    assert!(
        run(
            &["--target", "t6-ps5", "assemble", "--check"],
            &assembly,
            &restored
        )
        .status
        .success()
    );
    assert_eq!(
        std::fs::read(&binary).unwrap(),
        std::fs::read(&restored).unwrap()
    );
    assert!(
        run(
            &[
                "--target",
                "t6-ps5",
                "decompile",
                "--chunk-path",
                "test.lua"
            ],
            &binary,
            &recovered
        )
        .status
        .success()
    );
    assert!(
        !run(
            &["--target", "t6-ps5", "compile", "--chunk-path", "test.lua"],
            &source,
            &binary
        )
        .status
        .success()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn ps5_wide_lightuserdata_and_size_limits() {
    let source = b"return 0xfedcba9876543210hi";
    let chunk = codegen::compile_for_target(source, "test.lua", true, Target::Ps5).unwrap();
    assert_eq!(
        chunk.main.constants,
        [bytecode::Constant::LightUserData(0xfedcba9876543210)]
    );
    let bytes = bytecode::write(&chunk).unwrap();
    assert_eq!(
        bytecode::read_for_target(&bytes, Target::Ps5).unwrap(),
        chunk
    );
    assert!(codegen::compile_for_target(source, "test.lua", true, Target::Pc).is_err());
    let mut narrow = chunk.clone();
    narrow.target = Target::Pc;
    assert!(bytecode::write(&narrow).is_err());
    narrow.target = Target::Xbox360;
    assert!(bytecode::write(&narrow).is_err());
    let text = assembly::disassemble(&chunk).unwrap();
    assert_eq!(assembly::assemble(&text).unwrap(), chunk);
    // Type names use u32 lengths; the instruction count following the main
    // metadata uses size_t. Reject values before allocating or truncating.
    let code_offset = 18 + chunk.types.iter().map(|t| 8 + t.name.len()).sum::<usize>() + 13;
    for value in [u64::MAX, 0x1_0000_0001, i32::MAX as u64] {
        let mut bad = bytes.clone();
        bad[code_offset..code_offset + 8].copy_from_slice(&value.to_le_bytes());
        assert!(bytecode::read_for_target(&bad, Target::Ps5).is_err());
    }
}

#[test]
fn ps5_identity_is_distinct_from_pc_and_ps4() {
    let source = b"return 'hello', 1";
    let pc = codegen::compile(source, "test.lua").unwrap();
    let ps5 = codegen::compile_for_target(source, "test.lua", false, Target::Ps5).unwrap();
    let bytes = bytecode::write(&ps5).unwrap();
    assert_ne!(bytes, bytecode::write(&pc).unwrap());
    assert_eq!(Target::Ps5.header(), Target::Ps4.header());
    assert_eq!(Target::Ps5.header(), Target::Pc64.header());
    assert_eq!(
        bytecode::read_for_target(&bytes, Target::Pc64)
            .unwrap()
            .target,
        Target::Pc64
    );
    assert_eq!(bytecode::read(&bytes).unwrap().target, Target::Ps4);
    assert_eq!(bytecode::read_for_target(&bytes, Target::Ps5).unwrap(), ps5);
    for incompatible in [Target::Pc, Target::Xbox360, Target::Ps3, Target::WiiU] {
        assert!(bytecode::read_for_target(&bytes, incompatible).is_err());
    }
    let text = assembly::disassemble(&ps5).unwrap();
    assert!(text.starts_with(".hvk 1 t6-ps5\n"));
    assert_eq!(assembly::assemble(&text).unwrap().target, Target::Ps5);
}
