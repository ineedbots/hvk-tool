use hvk_tool::{
    assembly,
    bytecode::{
        self, Target,
        opcode::{self, Instruction, Mode},
    },
    compiler, decompiler,
};
use std::fs;
#[allow(dead_code)]
mod common;

#[test]
fn t7_physical_opcode_layout_and_unknown_words_roundtrip() {
    let mut chunk =
        compiler::codegen::compile_for_target(b"", "test.lua", false, Target::T7Pc).unwrap();
    chunk.main.code = (0..128)
        .map(|op| Instruction::abc(op, 0, 0, 0).unwrap().0)
        .collect();
    // No constants or children change the original top-level code alignment.
    let bytes = bytecode::write(&chunk).unwrap();
    assert_eq!(
        &bytes[..14],
        &[27, 76, 117, 97, 81, 14, 1, 4, 8, 4, 4, 0, 0, 0]
    );
    assert_eq!(bytecode::read(&bytes).unwrap(), chunk);
    assert!(bytecode::read_for_target(&bytes, Target::Pc64).is_err());
    let text = assembly::disassemble(&chunk).unwrap();
    assert!(text.contains("L60: SHIFT_LEFT 0 0 0"));
    assert!(text.contains("L67: BITWISE_OR_BK 0 0 0"));
    assert!(text.contains("L68: CONCAT 0 0 0"));
    assert!(text.contains("L74: CLOSURE 0 0"));
    assert!(text.contains("L84: DATA 0 0"));
    assert!(text.contains("L96: GETFIELD_MM 0 0 0"));
    assert!(text.contains("L99: GETGLOBAL_MEM 0 0"));
    // Reference/beta-only instructions have no asserted shipping semantics.
    assert!(text.contains("L101: .word 0xca000000"));
    assert_eq!(
        bytecode::write(&assembly::assemble(&text).unwrap()).unwrap(),
        bytes
    );
    assert!(assembly::assemble_checked(&text).is_err());
    assert!(assembly::disassemble_editable(&chunk).is_err());
    assert!(decompiler::analyze(&chunk).is_err());
    assert!(
        decompiler::decompile(&chunk, "test.lua")
            .unwrap_err()
            .message
            .contains("missing inline DATA payload")
    );
    assert_eq!(opcode::mode_for_target(70, Target::T7Pc), Mode::Asbx);
    assert_eq!(opcode::mode_for_target(74, Target::T7Pc), Mode::Abx);
    assert_eq!(opcode::mode_for_target(60, Target::T7Pc), Mode::Abc);
    assert_eq!(opcode::mode_for_target(60, Target::Pc64), Mode::Abc);
    assert_eq!(opcode::names_for_target(Target::Pc64)[60], "CONCAT");
}

#[test]
fn independent_format14_fixture_and_truncation() {
    // Hand-authored fields, independent of the native compiler and game assets.
    let bytes = [
        27, 76, 117, 97, 81, 14, 1, 4, 8, 4, 4, 0, 0, 0, 0, 0, 0, 0, // type count
        0, 0, 0, 0, 0, 0, 0, 0, 2, 2, 0, 0, 0, // upvalues, parameters, vararg, stack
        1, 0, 0, 0, 0, 0, 0, 0, 0x5f, // 64-bit code count, alignment
        0, 0, 2, 0x12, // RETURN 0 1 0
        4, 0, 0, 0, // constant count
        3, 0, 0, 0x80, 0x3f, // float32 1
        2, 0x10, 0x32, 0x54, 0x76, 0x98, 0xba, 0xdc, 0xfe, // lightuserdata
        11, 8, 7, 6, 5, 4, 3, 2, 1, // ui64
        4, 2, 0, 0, 0, 0, 0, 0, 0, b'a', 0, // 64-bit string length
        1, 0, 0, 0, 0x78, 0x56, 0x34, 0x12, // hash
        0, 0, 0, 0, // child count
    ];
    common::fixture(
        &bytes,
        Target::T7Pc,
        &[
            bytecode::Constant::Number(0x3f800000),
            bytecode::Constant::LightUserData(0xfedcba9876543210),
            bytecode::Constant::Ui64(0x0102030405060708),
            bytecode::Constant::String(Some(b"a\0".to_vec())),
        ],
    );
    common::fixture(
        &bytes,
        Target::T7Ps4,
        &[
            bytecode::Constant::Number(0x3f800000),
            bytecode::Constant::LightUserData(0xfedcba9876543210),
            bytecode::Constant::Ui64(0x0102030405060708),
            bytecode::Constant::String(Some(b"a\0".to_vec())),
        ],
    );
    let mut bad = bytes.to_vec();
    bad.push(0);
    assert!(bytecode::read(&bad).is_err());
    bad = bytes.to_vec();
    bad[31..39].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(bytecode::read(&bad).is_err());
}

#[test]
fn t7_cli_checked_and_source_roundtrips_preserve_outputs_on_failure() {
    common::cli(Target::T7Pc);
}

#[test]
fn invalid_t7_source_reaches_the_parser_and_preserves_outputs() {
    let dir = common::TempDir::new();
    let source = dir.0.join("source.lua");
    let output = dir.0.join("missing.luac");
    fs::write(&source, "return a <<").unwrap();
    let result = common::command()
        .args(["--target", "t7-pc", "compile", "--chunk-path", "test.lua"])
        .arg(&source)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert!(!result.status.success());
    let error = String::from_utf8_lossy(&result.stderr);
    assert!(error.contains("expression"), "{error}");
    assert!(!error.contains("Usage:"), "{error}");
    assert!(!output.exists());
}
