//! Shared platform verification. Expected manifests and byte fixtures stay independent.
use hvk_tool::{
    assembly,
    bytecode::{self, Target},
    compiler::codegen,
    decompiler,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

struct TempDir(PathBuf);
impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        loop {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("hvk-platform-{}-{stamp}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot create temporary directory {}: {e}", path.display()),
            }
        }
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn fixture(bytes: &[u8], target: Target, constants: &[bytecode::Constant]) {
    let chunk = bytecode::read_for_target(bytes, target).unwrap();
    if matches!(target, Target::Xbox360 | Target::Ps4) {
        assert_eq!(bytecode::read(bytes).unwrap(), chunk);
    }
    assert_eq!(chunk.target, target);
    assert_eq!(chunk.main.code, [0x12020000]);
    assert_eq!(chunk.main.constants, constants);
    assert_eq!(chunk.main.hash, Some(0x12345678));
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
    assert_eq!(
        assembly::assemble(&assembly::disassemble(&chunk).unwrap()).unwrap(),
        chunk
    );
    for n in 0..bytes.len() {
        assert!(bytecode::read_for_target(&bytes[..n], target).is_err());
    }
}

pub fn exact_recovery(target: Target) {
    let source = b"local t = {1, 2}; function t:foo(x) return x + self[1] end; return t";
    let pc = codegen::compile(source, "test.lua").unwrap();
    let chunk = codegen::compile_for_target(source, "test.lua", false, target).unwrap();
    assert_eq!(pc.main, chunk.main);
    let recovered = decompiler::decompile(&chunk, "test.lua").unwrap();
    let rebuilt =
        codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, target).unwrap();
    assert_eq!(
        bytecode::write(&rebuilt).unwrap(),
        bytecode::write(&chunk).unwrap()
    );
}

pub fn corpus(
    target: Target,
    root_env: &str,
    require_env: &str,
    manifest: &str,
    expected_count: usize,
) {
    let Some(root) = std::env::var_os(root_env) else {
        assert!(
            std::env::var_os(require_env).is_none(),
            "{require_env} requires {root_env}"
        );
        eprintln!("SKIP: {root_env} is unset; private corpus checks were not run");
        return;
    };
    let root = PathBuf::from(root);
    let mut count = 0;
    let mut failures = Vec::new();
    for row in manifest.lines().skip(1) {
        let (file, hash) = row.split_once('\t').unwrap();
        let bytes = fs::read(root.join(file)).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), hash, "{file}");
        let chunk =
            bytecode::read_for_target(&bytes, target).unwrap_or_else(|e| panic!("{file}: {e}"));
        assert_eq!(chunk.target, target);
        if matches!(target, Target::Xbox360 | Target::Ps4) {
            assert_eq!(
                bytecode::read(&bytes).unwrap(),
                chunk,
                "{file} detected profile"
            );
        }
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
                    codegen::compile_for_target(source.as_bytes(), logical, false, target).unwrap();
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
    assert_eq!(count, expected_count);
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

pub fn cli(target: Target) {
    let directory = TempDir::new();
    let root = &directory.0;
    let source = root.join("source.lua");
    let binary = root.join("compiled.lua");
    let assembly = root.join("script.hvka");
    let restored = root.join("restored.lua");
    let recovered = root.join("recovered.lua");
    let recompiled = root.join("recompiled.lua");
    fs::write(&source, "return 1").unwrap();
    let run = |args: &[&str], input: &Path, output: &Path| {
        Command::new(env!("CARGO_BIN_EXE_hvk-tool"))
            .args(args)
            .arg(input)
            .arg("-o")
            .arg(output)
            .output()
            .unwrap()
    };
    let assert_success = |result: std::process::Output| {
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    let target = target.name();
    assert_success(run(
        &["--target", target, "compile", "--chunk-path", "test.lua"],
        &source,
        &binary,
    ));
    assert!(!run(&["disassemble"], &binary, &assembly).status.success());
    assert!(!assembly.exists());
    assert_success(run(
        &["--target", target, "disassemble", "--editable"],
        &binary,
        &assembly,
    ));
    assert!(!run(&["assemble"], &assembly, &restored).status.success());
    assert!(!restored.exists());
    assert_success(run(
        &["--target", target, "assemble", "--check"],
        &assembly,
        &restored,
    ));
    let expected = fs::read(&binary).unwrap();
    assert_eq!(fs::read(&restored).unwrap(), expected);
    assert_success(run(
        &["--target", target, "decompile", "--chunk-path", "test.lua"],
        &binary,
        &recovered,
    ));
    assert_success(run(
        &["--target", target, "compile", "--chunk-path", "test.lua"],
        &recovered,
        &recompiled,
    ));
    assert_eq!(fs::read(&recompiled).unwrap(), expected);
    assert!(
        !run(
            &["--target", target, "compile", "--chunk-path", "test.lua"],
            &source,
            &binary
        )
        .status
        .success()
    );
    assert_eq!(fs::read(&binary).unwrap(), expected);
}

#[test]
fn temporary_directories_are_unique_and_cleaned_up_during_unwind() {
    let first = TempDir::new();
    let second = TempDir::new();
    assert_ne!(first.0, second.0);
    let path = first.0.clone();
    let first_path = path.clone();
    let result = std::panic::catch_unwind(move || {
        let _directory = first;
        fs::create_dir(path.join("nested")).unwrap();
        fs::write(path.join("nested/file"), b"temporary").unwrap();
        panic!("exercise cleanup");
    });
    assert!(result.is_err());
    assert!(!first_path.exists());
    // The second directory must survive cleanup of its neighbor.
    assert!(second.0.is_dir());
    let second_path = second.0.clone();
    drop(second);
    assert!(!second_path.exists());
}
