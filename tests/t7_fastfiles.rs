use hvk_tool::bytecode::Target;
#[allow(dead_code)]
mod common;
use std::collections::BTreeMap;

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
    for line in include_str!("fixtures/t7-pc/manifest.tsv").lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let (hash, path) = line.split_once('\t').unwrap();
        assert_eq!(unique.get(hash), Some(&path.strip_suffix('c').unwrap()));
    }
}

#[test]
#[cfg_attr(
    not(hvk_corpus = "T7_PC_FASTFILES"),
    ignore = "requires HVK_T7_PC_FASTFILES_ROOT"
)]
fn expanded_shipping_roundtrips() {
    let inputs = entries()
        .into_iter()
        .map(|(hash, file, logical)| common::CorpusInput {
            file,
            hash,
            logical,
        });
    common::corpus_inputs(
        Target::T7Pc,
        "HVK_T7_PC_FASTFILES_ROOT",
        "HVK_REQUIRE_T7_PC_FASTFILES",
        inputs,
        8149,
        Some(3788),
    );
}
