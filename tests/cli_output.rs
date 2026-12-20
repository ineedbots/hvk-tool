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

#[test]
fn display_map_coexists_with_function_names_and_is_protected() {
    let dir = common::TempDir::new();
    let input = dir.0.join("input.lua");
    let dict = dir.0.join("names.txt");
    let map = dir.0.join("display.csv");
    let output = dir.0.join("output.lua");
    let chunk = hvk_tool::compiler::codegen::compile_for_target(
        b"return Engine[@OtherName]",
        "test.lua",
        false,
        hvk_tool::bytecode::Target::T8Pc,
    )
    .unwrap();
    fs::write(&input, hvk_tool::bytecode::write(&chunk).unwrap()).unwrap();
    fs::write(&dict, b"OtherName\n").unwrap();
    let record = format!("{:x},OtherName\n", hvk_tool::hash::xhash(b"OtherName"));
    fs::write(&map, &record).unwrap();
    let run = |dest: &std::path::Path| {
        Command::new(env!("CARGO_BIN_EXE_hvk-tool"))
            .args([
                "decompile",
                "--target",
                "t8-pc",
                "--force",
                "--chunk-path",
                "test.lua",
                "--hash-names",
            ])
            .arg(&dict)
            .arg("--hash-map")
            .arg(&map)
            .arg("-o")
            .arg(dest)
            .arg(&input)
            .output()
            .unwrap()
    };
    for path in [&dict, &map] {
        let result = run(path);
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("different files"));
    }
    assert_eq!(fs::read_to_string(&map).unwrap(), record);
    assert!(run(&output).status.success());
    let source = fs::read_to_string(&output).unwrap();
    assert!(source.contains("Engine[@\"OtherName\"]"));
    fs::write(&map, b"123,OtherName").unwrap();
    let result = run(&output);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("mismatch on hash map line 1"));
    assert_eq!(fs::read_to_string(&output).unwrap(), source);
}

#[test]
fn numeric_hashes_roundtrip_without_dictionaries() {
    for target in ["t8-pc", "t8-ps4"] {
        let dir = common::TempDir::new();
        let run = |operation: &str, input: &str, output: &str, flags: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_hvk-tool"))
                .current_dir(&dir.0)
                .args([
                    operation,
                    "--target",
                    target,
                    "--chunk-path",
                    "test.lua",
                    input,
                    "-o",
                    output,
                ])
                .args(flags)
                .output()
                .unwrap()
        };
        fs::write(
            dir.0.join("source.lua"),
            r#"return Engine[@GetModel](), Dvar[@g_gametype], 0x0000000000000000xh, """#,
        )
        .unwrap();
        for result in [
            run("compile", "source.lua", "original", &[]),
            run("decompile", "original", "mapped.lua", &[]),
            run("decompile", "original", "raw.lua", &["--no-hash-map"]),
            run("compile", "raw.lua", "rebuilt", &[]),
        ] {
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
        let mapped = fs::read_to_string(dir.0.join("mapped.lua")).unwrap();
        assert!(mapped.contains(r#"@"", """#), "{mapped}");
        let text = fs::read_to_string(dir.0.join("raw.lua")).unwrap();
        assert!(text.contains(r#"0x0000000000000000xh, """#), "{text}");
        assert!(text.contains("Engine[0x440e824fe270e174xh]"));
        assert!(text.contains("Dvar[0x1ff54369d6573b91xh]"));
        assert_eq!(
            fs::read(dir.0.join("original")).unwrap(),
            fs::read(dir.0.join("rebuilt")).unwrap()
        );
        assert_eq!(
            run(
                "decompile",
                "original",
                "bad.lua",
                &["--no-hash-map", "--hash-map", "map.csv"]
            )
            .status
            .code(),
            Some(2)
        );
    }
}

#[test]
fn compiler_diagnostics_are_distinct_from_operational_errors() {
    let dir = common::TempDir::new();
    let input = dir.0.join("input.lua");
    let output = dir.0.join("output.luac");
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_hvk-tool"))
            .args([
                "compile",
                "--target",
                "t8-pc",
                "--chunk-path",
                "ui/test.lua",
            ])
            .arg(&input)
            .arg("-o")
            .arg(&output)
            .output()
            .unwrap()
    };
    let missing = run();
    assert_eq!(missing.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&missing.stderr).contains("source compilation failed:"));
    for source in ["local =", "return 0x123hi"] {
        fs::write(&input, source).unwrap();
        let rejected = run();
        assert_eq!(rejected.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&rejected.stderr)
                .starts_with("hvk-tool: source compilation failed: ")
        );
        assert!(!output.exists());
    }
    fs::write(&input, "return 1").unwrap();
    fs::write(&output, "protected").unwrap();
    let protected = run();
    assert_eq!(protected.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&protected.stderr).contains("source compilation failed:"));
    assert_eq!(fs::read_to_string(&output).unwrap(), "protected");
}
