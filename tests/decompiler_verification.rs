use hvk_tool::{
    bytecode::{self, Target},
    compiler::codegen::compile_for_target,
    decompiler::{self, DecompileOptions, XHashNames},
};
use std::{fs, process::Command};
#[allow(dead_code)]
mod common;

fn noncanonical(target: Target) -> bytecode::Chunk {
    let mut chunk = compile_for_target(b"return 42", "test.lua", false, target).unwrap();
    // A legal reordered type table preserves semantics but cannot be reproduced
    // by source compilation, which always writes the canonical table order.
    chunk.types.swap(0, 1);
    bytecode::read_for_target(&bytecode::write(&chunk).unwrap(), target).unwrap()
}

#[test]
fn verification_defaults_on_and_can_be_skipped() {
    for target in [
        Target::Pc,
        Target::Xbox360,
        Target::T7Pc,
        Target::T8Pc,
        Target::T8Ps4,
    ] {
        let chunk = noncanonical(target);
        let error = decompiler::decompile(&chunk, "test.lua").unwrap_err();
        assert!(error.message.contains("not byte-identical"), "{error}");
        assert!(DecompileOptions::default().verify);
        assert!(
            decompiler::decompile_with_options(&chunk, "test.lua", &Default::default()).is_err()
        );
        assert!(decompiler::decompile_with_hash_names(&chunk, "test.lua", &[]).is_err());
        let options = DecompileOptions {
            verify: false,
            ..Default::default()
        };
        let source = decompiler::decompile_with_options(&chunk, "test.lua", &options).unwrap();
        let rebuilt = compile_for_target(source.as_bytes(), "test.lua", true, target).unwrap();
        assert_ne!(
            bytecode::write(&rebuilt).unwrap(),
            bytecode::write(&chunk).unwrap()
        );
        assert_eq!(rebuilt.main, chunk.main);
        // Skipping verification does not skip path or instruction validation.
        assert!(decompiler::decompile_with_options(&chunk, "wrong.lua", &options).is_err());
        let mut bad = chunk.clone();
        bad.main.code[0] = u32::MAX;
        assert!(decompiler::decompile_with_options(&bad, "test.lua", &options).is_err());
        if target.generation() == bytecode::Generation::T8 {
            let map = XHashNames::default();
            assert!(decompiler::decompile_with_mappings(&chunk, "test.lua", &[], &map).is_err());
            assert!(
                decompiler::decompile_with_options(
                    &chunk,
                    "test.lua",
                    &DecompileOptions {
                        mappings: Some(&map),
                        ..options
                    }
                )
                .is_ok()
            );
        }
    }
}

#[test]
fn cli_no_verify_returns_source_only_when_requested() {
    let dir = common::TempDir::new();
    let input = dir.0.join("chunk.lua");
    let output = dir.0.join("recovered.lua");
    fs::write(&input, bytecode::write(&noncanonical(Target::Pc)).unwrap()).unwrap();
    let run = |skip: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hvk-tool"));
        command
            .arg("decompile")
            .arg(&input)
            .args(["--chunk-path", "test.lua", "-o"])
            .arg(&output);
        if skip {
            command.arg("--no-verify");
        }
        command.output().unwrap()
    };
    let checked = run(false);
    assert!(!checked.status.success());
    assert!(String::from_utf8_lossy(&checked.stderr).contains("not byte-identical"));
    assert!(!output.exists());
    let unchecked = run(true);
    assert!(
        unchecked.status.success(),
        "{}",
        String::from_utf8_lossy(&unchecked.stderr)
    );
    let source = fs::read(output).unwrap();
    assert!(compile_for_target(&source, "test.lua", true, Target::Pc).is_ok());
}
