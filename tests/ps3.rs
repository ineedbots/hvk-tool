use hvk_tool::{
    assembly,
    bytecode::{self, Target},
    compiler::codegen,
    decompiler,
};
use sha2::{Digest, Sha256};

#[test]
fn independent_big_endian_fixture() {
    let bytes = [
        0x1b, b'L', b'u', b'a', 0x51, 13, 0, 4, 4, 4, 4, 0, 0, 0, 0, 0, 0, 0, // types
        0, 0, 0, 0, // upvalues
        0, 0, 0, 0, // parameters
        2, 0, 0, 0, 2, // vararg, stack
        0, 0, 0, 1, b'_', // code count, alignment
        0x12, 2, 0, 0, // RETURN
        0, 0, 0, 2, // constants
        3, 0x3f, 0x80, 0, 0, // float32 1.0
        11, 1, 2, 3, 4, 5, 6, 7, 8, // ui64
        0, 0, 0, 1, 0x12, 0x34, 0x56, 0x78, // hash
        0, 0, 0, 0, // children
    ];
    let chunk = bytecode::read_for_target(&bytes, Target::Ps3).unwrap();
    assert_eq!(chunk.target, Target::Ps3);
    assert_eq!(chunk.main.code, [0x12020000]);
    assert_eq!(
        chunk.main.constants,
        [
            bytecode::Constant::Number(0x3f800000),
            bytecode::Constant::Ui64(0x0102030405060708)
        ]
    );
    assert_eq!(chunk.main.hash, Some(0x12345678));
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
    assert_eq!(
        assembly::assemble(&assembly::disassemble(&chunk).unwrap()).unwrap(),
        chunk
    );
    for n in 0..bytes.len() {
        assert!(bytecode::read_for_target(&bytes[..n], Target::Ps3).is_err());
    }
}

#[test]
fn target_compilation_and_exact_recovery() {
    let source = b"local t = {1, 2}; function t:foo(x) return x + self[1] end; return t";
    let pc = codegen::compile(source, "test.lua").unwrap();
    let xbox = codegen::compile_for_target(source, "test.lua", false, Target::Ps3).unwrap();
    assert_eq!(pc.main, xbox.main);
    let recovered = decompiler::decompile(&xbox, "test.lua").unwrap();
    let rebuilt =
        codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, Target::Ps3).unwrap();
    assert_eq!(
        bytecode::write(&rebuilt).unwrap(),
        bytecode::write(&xbox).unwrap()
    );
}

#[test]
fn supplied_ps3_corpus_is_lossless_and_recovers_exactly() {
    let Some(root) = std::env::var_os("HVK_PS3_ROOT") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_PS3").is_none(),
            "HVK_REQUIRE_PS3 requires HVK_PS3_ROOT"
        );
        eprintln!("SKIP: HVK_PS3_ROOT is unset; private corpus checks were not run");
        return;
    };
    let root = std::path::PathBuf::from(root);
    let mut count = 0;
    let mut failures = Vec::new();
    for row in include_str!("fixtures/ps3/manifest.tsv").lines().skip(1) {
        let (file, hash) = row.split_once('\t').unwrap();
        let bytes = std::fs::read(root.join(file)).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), hash, "{file}");
        let chunk = bytecode::read_for_target(&bytes, Target::Ps3)
            .unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(chunk.target, Target::Ps3);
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
                    codegen::compile_for_target(source.as_bytes(), logical, false, Target::Ps3)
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
    assert_eq!(count, 1033);
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn ps3_cli_and_target_mismatch() {
    use std::process::Command;
    let root = std::env::temp_dir().join(format!("hvk-ps3-{}", std::process::id()));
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
        &["--target", "t6-ps3", "compile", "--chunk-path", "test.lua"],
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
            &["--target", "t6-ps3", "disassemble", "--editable"],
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
            &["--target", "t6-ps3", "assemble", "--check"],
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
                "t6-ps3",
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
            &["--target", "t6-ps3", "compile", "--chunk-path", "test.lua"],
            &source,
            &binary
        )
        .status
        .success()
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn shared_big_endian_header_requires_external_platform_identity() {
    let chunk = codegen::compile_for_target(b"return 1", "test.lua", false, Target::Ps3).unwrap();
    let bytes = bytecode::write(&chunk).unwrap();
    assert_eq!(Target::Ps3.header(), Target::Xbox360.header());
    assert_eq!(bytecode::read(&bytes).unwrap().target, Target::Xbox360);
    assert_eq!(
        bytecode::read_for_target(&bytes, Target::Ps3).unwrap(),
        chunk
    );
    assert_eq!(
        bytecode::read_for_target(&bytes, Target::Xbox360)
            .unwrap()
            .main,
        chunk.main
    );
    assert!(bytecode::read_for_target(&bytes, Target::Pc).is_err());
    assert!(bytecode::read_for_target(&bytes, Target::Ps4).is_err());
    let text = assembly::disassemble(&chunk).unwrap();
    assert!(text.starts_with(".hvk 1 t6-ps3\n"));
    assert_eq!(assembly::assemble(&text).unwrap().target, Target::Ps3);
}
