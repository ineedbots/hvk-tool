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
};

pub mod recovery;
mod temp_dir;
pub use temp_dir::TempDir;

pub fn fixture(bytes: &[u8], target: Target, constants: &[bytecode::Constant]) {
    let chunk = bytecode::read_for_target(bytes, target).unwrap();
    if matches!(target, Target::Xbox360 | Target::Ps4 | Target::T7Pc) {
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
        if matches!(target, Target::Xbox360 | Target::Ps4 | Target::T7Pc) {
            assert!(bytecode::read(&bytes[..n]).is_err());
        }
    }
}

pub fn exact_recovery(target: Target) {
    let source = b"local t = {1, 2}; function t:foo(x) return x + self[1] end; return t";
    let pc = codegen::compile(source, "test.lua").unwrap();
    let chunk = recovery::assert_exact(std::str::from_utf8(source).unwrap(), "test.lua", target);
    assert_eq!(pc.main, chunk.main);
}

/// A manifest adapter keeps stored metadata layouts separate from verification.
pub struct CorpusInput<'a> {
    pub file: &'a str,
    pub hash: &'a str,
    pub logical: &'a str,
}

pub fn corpus(
    target: Target,
    root_env: &str,
    require_env: &str,
    manifest: &str,
    expected_count: usize,
) {
    let inputs = manifest.lines().skip(1).map(|line| {
        let (file, hash) = line.split_once('\t').unwrap();
        CorpusInput {
            file,
            hash,
            logical: file.split_once('/').unwrap().1,
        }
    });
    corpus_inputs(target, root_env, require_env, inputs, expected_count, None);
}

pub fn corpus_inputs<'a>(
    target: Target,
    root_env: &str,
    require_env: &str,
    inputs: impl Iterator<Item = CorpusInput<'a>>,
    expected_count: usize,
    expected_unique: Option<usize>,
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
    let hash_names: Vec<String> = if target.generation() == bytecode::Generation::T8
        && let Some(path) = std::env::var_os("HVK_T8_HASH_NAMES")
    {
        assert!(fs::metadata(&path).unwrap().len() <= bytecode::MAX_BYTES as u64);
        let bytes = fs::read(path).unwrap();
        println!(
            "External T8 preimages SHA-256: {:x}",
            Sha256::digest(&bytes)
        );
        String::from_utf8(bytes)
            .unwrap()
            .lines()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect()
    } else {
        Vec::new()
    };
    let mut seen = std::collections::BTreeMap::new();
    let mut count = 0;
    let mut unique = 0;
    let mut failures = Vec::new();
    for CorpusInput {
        file,
        hash,
        logical,
    } in inputs
    {
        let bytes = fs::read(root.join(file)).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), hash, "{file}");
        count += 1;
        if expected_unique.is_some()
            && let Some(previous) = seen.insert(hash, logical)
        {
            assert_eq!(
                previous, logical,
                "duplicate bytes with different logical identities"
            );
            continue;
        }
        let result = (|| -> hvk_tool::Result<()> {
            let chunk = bytecode::read_for_target(&bytes, target)?;
            assert_eq!(chunk.target, target);
            if matches!(target, Target::Xbox360 | Target::Ps4 | Target::T7Pc) {
                assert_eq!(bytecode::read(&bytes)?, chunk, "{file} detected profile");
            }
            if target.generation().has_bitwise() {
                // Independent observed shipping rule, not the native hash helper.
                let hash = format!("@{logical}(main chunk)")
                    .bytes()
                    .step_by(if target == Target::T7Ps4Hash2 { 2 } else { 1 })
                    .fold(5381u32, |h, b| {
                        h.wrapping_mul(33).wrapping_add(u32::from(b))
                    });
                assert_eq!(chunk.main.hash, Some(hash), "{file} main hash");
            }
            assert_eq!(bytecode::write(&chunk)?, bytes, "{file} codec");
            let raw = assembly::disassemble(&chunk)?;
            assert_eq!(
                bytecode::write(&assembly::assemble(&raw)?)?,
                bytes,
                "{file} raw assembly"
            );
            let editable = assembly::disassemble_editable(&chunk)?;
            assert_eq!(
                bytecode::write(&assembly::assemble_checked(&editable)?)?,
                bytes,
                "{file} editable assembly"
            );
            decompiler::analyze(&chunk)?;
            recovery::exact_source_with_hash_names(&chunk, logical, &hash_names)?;
            Ok(())
        })();
        if let Err(e) = result {
            failures.push(format!("{file}: {e}"));
        }
        unique += 1;
    }
    assert_eq!(count, expected_count);
    assert_eq!(unique, expected_unique.unwrap_or(expected_count));
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    println!(
        "{} corpus: {count} file hashes verified; {unique} exact codec/assembly/source roundtrips",
        target.name()
    );
}

/// Construct the integration-test CLI once, preserving native path arguments.
pub fn command() -> Command {
    Command::new(env!("CARGO_BIN_EXE_hvk-tool"))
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
        command()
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
