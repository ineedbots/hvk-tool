#[path = "common/temp_dir.rs"]
mod temp_dir;
use hvk_tool::{
    assembly,
    bytecode::{
        self, Target,
        opcode::{self, Instruction, Mode},
    },
    compiler, decompiler,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[test]
fn t7_physical_opcode_layout_and_unknown_words_roundtrip() {
    let mut chunk =
        compiler::codegen::compile_for_target(b"", "test.lua", false, Target::Pc64).unwrap();
    chunk.target = Target::T7Pc;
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
            .contains("chunk path")
    );
    assert_eq!(opcode::mode_for_target(70, Target::T7Pc), Mode::Asbx);
    assert_eq!(opcode::mode_for_target(74, Target::T7Pc), Mode::Abx);
    assert_eq!(opcode::mode_for_target(60, Target::T7Pc), Mode::Abc);
    assert_eq!(opcode::mode_for_target(60, Target::Pc64), Mode::Abc);
    assert_eq!(opcode::names_for_target(Target::Pc64)[60], "CONCAT");
}

#[test]
fn shipping_corpus_lossless_roundtrip() {
    let Some(root) = std::env::var_os("HVK_T7_PC_ROOT") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_T7_PC").is_none(),
            "HVK_T7_PC_ROOT required"
        );
        println!("SKIP: set HVK_T7_PC_ROOT to the export containing ui and ui_mp");
        return;
    };
    let root = PathBuf::from(root);
    let entries: Vec<_> = include_str!("fixtures/t7-pc/manifest.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split_once('\t').unwrap())
        .collect();
    assert_eq!(entries.len(), 2318);
    let mut histogram = BTreeMap::new();
    fn count(p: &bytecode::Prototype, counts: &mut BTreeMap<u8, usize>) {
        for &word in &p.code {
            *counts.entry(Instruction(word).opcode()).or_default() += 1;
        }
        for child in &p.children {
            count(child, counts);
        }
    }
    let mut failures = Vec::new();
    for (hash, relative) in &entries {
        let path = root.join(relative);
        let bytes = fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            *hash,
            "{}",
            path.display()
        );
        let result = (|| -> hvk_tool::Result<()> {
            let chunk = bytecode::read_for_target(&bytes, Target::T7Pc)?;
            // Independent observed T7 rule, separate from native hashing helpers.
            let logical = relative.strip_suffix('c').unwrap();
            let main_hash = format!("@{logical}(main chunk)")
                .bytes()
                .fold(5381u32, |h, byte| {
                    h.wrapping_mul(33).wrapping_add(u32::from(byte))
                });
            assert_eq!(chunk.main.hash, Some(main_hash), "{}", path.display());
            assert_eq!(bytecode::write(&chunk)?, bytes, "{}", path.display());
            count(&chunk.main, &mut histogram);
            let text = assembly::disassemble(&chunk)?;
            let restored = assembly::assemble(&text)?;
            assert_eq!(restored, chunk, "{}", path.display());
            assert_eq!(bytecode::write(&restored)?, bytes, "{}", path.display());
            decompiler::analyze(&chunk)?;
            let editable = assembly::disassemble_editable(&chunk)?;
            let edited = assembly::assemble_checked(&editable)?;
            assert_eq!(bytecode::write(&edited)?, bytes, "{}", path.display());
            Ok(())
        })();
        if let Err(e) = result {
            failures.push(format!("{}: {e}", path.display()));
        }
    }
    println!(
        "T7 PC: {} inputs, {} failures; physical word histogram: {histogram:?}",
        entries.len(),
        failures.len()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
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
    let chunk = bytecode::read(&bytes).unwrap();
    assert_eq!(chunk.target, Target::T7Pc);
    assert_eq!(
        chunk.main.constants,
        [
            bytecode::Constant::Number(0x3f800000),
            bytecode::Constant::LightUserData(0xfedcba9876543210),
            bytecode::Constant::Ui64(0x0102030405060708),
            bytecode::Constant::String(Some(b"a\0".to_vec())),
        ]
    );
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
    assert_eq!(
        assembly::assemble(&assembly::disassemble(&chunk).unwrap()).unwrap(),
        chunk
    );
    for end in 0..bytes.len() {
        assert!(bytecode::read(&bytes[..end]).is_err(), "prefix {end}");
        assert!(bytecode::read_for_target(&bytes[..end], Target::T7Pc).is_err());
    }
    let mut bad = bytes.to_vec();
    bad.push(0);
    assert!(bytecode::read(&bad).is_err());
    bad = bytes.to_vec();
    bad[31..39].copy_from_slice(&u64::MAX.to_le_bytes());
    assert!(bytecode::read(&bad).is_err());
}

#[test]
fn t7_cli_checked_and_source_roundtrips_preserve_outputs_on_failure() {
    let dir = temp_dir::TempDir::new();
    let input = dir.0.join("input.luac");
    let text = dir.0.join("script.hvka");
    let output = dir.0.join("output.luac");
    let source = dir.0.join("source.lua");
    let chunk =
        compiler::codegen::compile_for_target(b"", "test.lua", false, Target::T7Pc).unwrap();
    let bytes = bytecode::write(&chunk).unwrap();
    fs::write(&input, &bytes).unwrap();
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_hvk-tool"))
            .args(args)
            .output()
            .unwrap()
    };
    let result = run(&[
        "--target",
        "t7-pc",
        "disassemble",
        input.to_str().unwrap(),
        "-o",
        text.to_str().unwrap(),
    ]);
    assert!(result.status.success(), "{:?}", result);
    let result = run(&[
        "--target",
        "t7-pc",
        "assemble",
        text.to_str().unwrap(),
        "-o",
        output.to_str().unwrap(),
    ]);
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(fs::read(&output).unwrap(), bytes);

    let editable = dir.0.join("editable.hvka");
    let checked = dir.0.join("checked.luac");
    let result = run(&[
        "--target",
        "t7-pc",
        "disassemble",
        input.to_str().unwrap(),
        "--editable",
        "-o",
        editable.to_str().unwrap(),
    ]);
    assert!(result.status.success(), "{:?}", result);
    let result = run(&[
        "--target",
        "t7-pc",
        "assemble",
        editable.to_str().unwrap(),
        "--check",
        "-o",
        checked.to_str().unwrap(),
    ]);
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(fs::read(checked).unwrap(), bytes);
    let result = run(&[
        "--target",
        "t7-pc",
        "decompile",
        input.to_str().unwrap(),
        "-o",
        source.to_str().unwrap(),
        "--chunk-path",
        "test.lua",
    ]);
    assert!(result.status.success(), "{:?}", result);
    assert!(source.exists());
    fs::write(&source, "return 1").unwrap();
    let missing = dir.0.join("missing.luac");
    let result = run(&[
        "--target",
        "t7-pc",
        "compile",
        source.to_str().unwrap(),
        "-o",
        missing.to_str().unwrap(),
        "--chunk-path",
        "test.lua",
    ]);
    assert!(result.status.success(), "{:?}", result);
    let compiled = bytecode::read(&fs::read(&missing).unwrap()).unwrap();
    assert_eq!(compiled.target, Target::T7Pc);
    fs::remove_file(&missing).unwrap();
    fs::write(&source, "return a <<").unwrap();
    let result = run(&[
        "--target",
        "t7-pc",
        "compile",
        source.to_str().unwrap(),
        "-o",
        missing.to_str().unwrap(),
    ]);
    assert!(!result.status.success());
    assert!(!missing.exists());
}
