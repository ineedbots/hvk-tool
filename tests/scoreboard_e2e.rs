use hvk_tool::{assembly, bytecode};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::process::Command;

const EXPECTED: &str = "1B003BB3A4BA24EBC3CEBFD22B07931F283E7D6DF12B54DC2B72AA4A935438DA";

fn fixture() -> Option<Vec<u8>> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/scoreboard/scoreboard_target.luac");
    match std::fs::read(path) {
        Ok(bytes) => {
            assert_eq!(bytes.len(), 37947);
            assert_eq!(format!("{:X}", Sha256::digest(&bytes)), EXPECTED);
            Some(bytes)
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::env::var_os("HVK_REQUIRE_SCOREBOARD").is_none() =>
        {
            eprintln!(
                "SKIP: private scoreboard fixture absent; set HVK_REQUIRE_SCOREBOARD=1 to require it."
            );
            None
        }
        Err(e) => panic!("required scoreboard fixture unavailable: {e}"),
    }
}

#[test]
fn scoreboard_binary_and_assembly_are_exact() {
    let Some(bytes) = fixture() else { return };
    let chunk = bytecode::read(&bytes).unwrap();
    assert_eq!(chunk.main.hash, Some(0xc14e50d1));
    assert_eq!(chunk.main.code.len(), 275);
    assert_eq!(chunk.main.children.len(), 27);
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
    let text = assembly::disassemble(&chunk).unwrap();
    let restored = assembly::assemble(&text).unwrap();
    assert_eq!(bytecode::write(&restored).unwrap(), bytes);
    assert_eq!(assembly::disassemble(&restored).unwrap(), text);
}

#[test]
fn scoreboard_native_decompile_compile_is_exact() {
    let Some(bytes) = fixture() else { return };
    let chunk = bytecode::read(&bytes).unwrap();
    let path = "ui_mp/t6/hud/scoreboard.lua";
    let source = hvk_tool::decompiler::decompile(&chunk, path).unwrap();
    let rebuilt = hvk_tool::compiler::codegen::compile(source.as_bytes(), path).unwrap();
    assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes);
}

#[test]
fn scoreboard_cli_roundtrip_and_output_protection() {
    let Some(bytes) = fixture() else { return };
    let root = std::env::temp_dir().join(format!("hvk-scoreboard-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let input = root.join("input.luac");
    let asm = root.join("output.hvka");
    let output = root.join("output.luac");
    std::fs::write(&input, &bytes).unwrap();
    let exe = env!("CARGO_BIN_EXE_hvk-tool");
    let status = Command::new(exe)
        .arg("disassemble")
        .arg("--editable")
        .arg(&input)
        .arg("-o")
        .arg(&asm)
        .status()
        .unwrap();
    assert!(status.success());
    let status = Command::new(exe)
        .arg("assemble")
        .arg("--check")
        .arg(&asm)
        .arg("-o")
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    let duplicate = Command::new(exe)
        .arg("assemble")
        .arg(&asm)
        .arg("-o")
        .arg(&output)
        .output()
        .unwrap();
    assert_eq!(duplicate.status.code(), Some(1));
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    assert!(
        Command::new(exe)
            .arg("assemble")
            .arg(&asm)
            .arg("-o")
            .arg(&output)
            .arg("--force")
            .status()
            .unwrap()
            .success()
    );
    let same = Command::new(exe)
        .arg("disassemble")
        .arg(&input)
        .arg("-o")
        .arg(&input)
        .arg("--force")
        .output()
        .unwrap();
    assert_eq!(same.status.code(), Some(1));
    assert_eq!(std::fs::read(&input).unwrap(), bytes);
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/scoreboard/scoreboard.lua");
    let compiled = root.join("compiled.luac");
    assert!(
        Command::new(exe)
            .arg("compile")
            .arg(source)
            .args(["--chunk-path", "ui_mp/t6/hud/scoreboard.lua", "-o"])
            .arg(&compiled)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(std::fs::read(compiled).unwrap(), bytes);
    let recovered = root.join("recovered.lua");
    let rebuilt = root.join("rebuilt.luac");
    assert!(
        Command::new(exe)
            .arg("decompile")
            .arg(&input)
            .args(["--chunk-path", "ui_mp/t6/hud/scoreboard.lua", "-o"])
            .arg(&recovered)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(exe)
            .arg("compile")
            .arg(&recovered)
            .args(["--chunk-path", "ui_mp/t6/hud/scoreboard.lua", "-o"])
            .arg(&rebuilt)
            .status()
            .unwrap()
            .success()
    );
    assert_eq!(std::fs::read(rebuilt).unwrap(), bytes);
    std::fs::remove_dir_all(root).unwrap();
}
