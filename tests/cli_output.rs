use std::{fs, process::Command};
#[allow(dead_code)]
mod common;

#[test]
fn force_protects_hash_dictionary() {
    let dir = common::TempDir::new();
    let dict = dir.0.join("names.txt");
    let input = dir.0.join("chunk.lua");
    fs::write(&dict, b"Engine\n").unwrap();
    let chunk = hvk_tool::compiler::codegen::compile_for_target(
        b"return @Engine",
        "test.lua",
        false,
        hvk_tool::bytecode::Target::T8Pc,
    )
    .unwrap();
    fs::write(&input, hvk_tool::bytecode::write(&chunk).unwrap()).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_hvk-tool"))
        .args([
            "decompile",
            "--target",
            "t8-pc",
            "--chunk-path",
            "test.lua",
            "--force",
            "--hash-names",
        ])
        .arg(&dict)
        .arg("-o")
        .arg(dir.0.join(".").join("names.txt"))
        .arg(input)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("different files"));
    assert_eq!(fs::read(dict).unwrap(), b"Engine\n");
}

#[test]
fn public_output_protection_and_force_replacement() {
    let dir = common::TempDir::new();
    let input = dir.0.join("input.lua");
    let output = dir.0.join("output.lua");
    fs::write(&input, b"return 42").unwrap();
    let run = |destination: &std::path::Path, force: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hvk-tool"));
        command
            .arg("compile")
            .arg(&input)
            .arg("--chunk-path")
            .arg("test.lua")
            .arg("-o")
            .arg(destination);
        if force {
            command.arg("--force");
        }
        command.output().unwrap()
    };
    assert!(run(&output, false).status.success());
    let expected = fs::read(&output).unwrap();
    fs::write(&output, b"preserve me").unwrap();
    let refused = run(&output, false);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("already exists"));
    assert_eq!(fs::read(&output).unwrap(), b"preserve me");
    let replaced = run(&output, true);
    assert!(
        replaced.status.success(),
        "{}",
        String::from_utf8_lossy(&replaced.stderr)
    );
    assert_eq!(fs::read(&output).unwrap(), expected);
    for force in [false, true] {
        let alias = dir.0.join(".").join("input.lua");
        let refused = run(&alias, force);
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("different files"));
        assert_eq!(fs::read(&input).unwrap(), b"return 42");
    }
    // These checks happen before parsing an invalid source file.
    fs::write(&input, b"invalid !!!").unwrap();
    assert!(String::from_utf8_lossy(&run(&output, false).stderr).contains("already exists"));
}
