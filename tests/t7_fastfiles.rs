use hvk_tool::{assembly, bytecode, compiler::codegen, decompiler};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::PathBuf};

fn entries() -> Vec<(&'static str, &'static str, &'static str)> {
    include_str!("fixtures/t7-pc-fastfiles/manifest.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            assert_eq!(fields.len(), 3);
            (fields[0], fields[1], fields[2])
        })
        .collect()
}

#[test]
fn expanded_manifest_preserves_duplicates_and_previous_inputs() {
    let entries = entries();
    assert_eq!(entries.len(), 8149);
    let mut unique = BTreeMap::new();
    let mut logical_paths = BTreeMap::new();
    for (hash, path, logical) in entries {
        assert_eq!(hash.len(), 64);
        assert!(hash.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(!path.split('/').any(|s| s == ".." || s.is_empty()));
        let (_, suffix) = path.split_once('/').unwrap();
        assert_eq!(suffix.strip_suffix('c').unwrap(), logical);
        if let Some(previous) = unique.insert(hash, logical) {
            assert_eq!(previous, logical);
        }
        if let Some(previous) = logical_paths.insert(logical, hash) {
            assert_eq!(previous, hash);
        }
    }
    assert_eq!(unique.len(), 3788);
    assert_eq!(logical_paths.len(), 3788);
    let backlog: Vec<_> = include_str!("fixtures/t7-pc-fastfiles/source-unsupported.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split_once('\t').unwrap())
        .collect();
    assert_eq!(backlog.len(), 43);
    for (hash, diagnostic) in backlog {
        assert!(unique.contains_key(hash));
        assert!(!diagnostic.is_empty());
    }
    for line in include_str!("fixtures/t7-pc/manifest.tsv").lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let (hash, path) = line.split_once('\t').unwrap();
        assert_eq!(unique.get(hash), Some(&path.strip_suffix('c').unwrap()));
    }
}

#[test]
fn expanded_shipping_roundtrips() {
    let Some(root) = std::env::var_os("HVK_T7_PC_FASTFILES_ROOT") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_T7_PC_FASTFILES").is_none(),
            "HVK_T7_PC_FASTFILES_ROOT required"
        );
        println!("SKIP: set HVK_T7_PC_FASTFILES_ROOT to the fastfile-organized export");
        return;
    };
    let root = PathBuf::from(root);
    let backlog: BTreeMap<_, _> = include_str!("fixtures/t7-pc-fastfiles/source-unsupported.tsv")
        .lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| line.split_once('\t').unwrap())
        .collect();
    let mut seen = BTreeMap::new();
    let mut exact = 0;
    let mut unsupported = 0;
    for (hash, relative, logical) in entries() {
        let bytes = fs::read(root.join(relative)).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(&bytes)), hash, "{relative}");
        if seen.insert(hash, ()).is_some() {
            continue;
        }
        let chunk = bytecode::read_for_target(&bytes, bytecode::Target::T7Pc).unwrap();
        let main_hash = format!("@{logical}(main chunk)")
            .bytes()
            .fold(5381u32, |h, b| {
                h.wrapping_mul(33).wrapping_add(u32::from(b))
            });
        assert_eq!(chunk.main.hash, Some(main_hash), "{relative}");
        assert_eq!(bytecode::write(&chunk).unwrap(), bytes, "{relative}");
        let raw = assembly::disassemble(&chunk).unwrap();
        let restored = assembly::assemble(&raw).unwrap();
        assert_eq!(bytecode::write(&restored).unwrap(), bytes, "{relative}");
        let editable = assembly::disassemble_editable(&chunk).unwrap();
        let restored = assembly::assemble_checked(&editable).unwrap();
        assert_eq!(bytecode::write(&restored).unwrap(), bytes, "{relative}");
        decompiler::analyze(&chunk).unwrap();
        match (decompiler::decompile(&chunk, logical), backlog.get(hash)) {
            (Ok(source), None) => {
                let rebuilt = codegen::compile_for_target(
                    source.as_bytes(),
                    logical,
                    false,
                    bytecode::Target::T7Pc,
                )
                .unwrap();
                assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes, "{relative}");
                exact += 1;
            }
            (Err(error), Some(expected)) => {
                assert_eq!(error.to_string(), *expected, "{relative}");
                unsupported += 1;
            }
            (result, expected) => {
                panic!("{relative}: unexpected {result:?}; expected {expected:?}")
            }
        }
    }
    assert_eq!(seen.len(), 3788);
    assert_eq!(unsupported, backlog.len());
    assert_eq!(exact + unsupported, 3788);
    println!(
        "T7 fastfiles: 8149 hashes verified, 3788 unique structural roundtrips, {exact} exact source roundtrips, {unsupported} pinned source failures"
    );
}
