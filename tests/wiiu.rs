use hvk_tool::{
    assembly,
    bytecode::{self, Target},
    compiler::codegen,
};
mod common;

#[test]
fn independent_big_endian_fixture() {
    let bytes = [
        0x1b, b'L', b'u', b'a', 0x51, 13, 0, 4, 4, 4, 4, 0, 0, 0, 0, 0, 0, 0, // types
        0, 0, 0, 0, // upvalues
        0, 0, 0, 0, // parameters
        2, 0, 0, 0, 2, // vararg, stack
        0, 0, 0, 1, b'_', // code count, alignment
        0x12, 2, 0, 0, // RETURN
        0, 0, 0, 2, // constants
        3, 0x3f, 0x80, 0, 0, // float32 1.0
        11, 1, 2, 3, 4, 5, 6, 7, 8, // ui64
        0, 0, 0, 1, 0x12, 0x34, 0x56, 0x78, // hash
        0, 0, 0, 0, // children
    ];
    common::fixture(
        &bytes,
        Target::WiiU,
        &[
            bytecode::Constant::Number(0x3f800000),
            bytecode::Constant::Ui64(0x0102030405060708),
        ],
    );
}

#[test]
fn target_compilation_and_exact_recovery() {
    common::exact_recovery(Target::WiiU);
}

#[test]
#[cfg_attr(not(hvk_corpus = "WIIU"), ignore = "requires HVK_WIIU_ROOT")]
fn supplied_wiiu_corpus_is_lossless_and_recovers_exactly() {
    common::corpus(
        Target::WiiU,
        "HVK_WIIU_ROOT",
        "HVK_REQUIRE_WIIU",
        include_str!("fixtures/wiiu/manifest.tsv"),
        1129,
    );
}

#[test]
fn wiiu_cli_and_target_mismatch() {
    common::cli(Target::WiiU);
}

#[test]
fn shared_big_endian_header_requires_external_platform_identity() {
    let chunk = codegen::compile_for_target(b"return 1", "test.lua", false, Target::WiiU).unwrap();
    let bytes = bytecode::write(&chunk).unwrap();
    assert_eq!(Target::WiiU.header(), Target::Xbox360.header());
    assert_eq!(bytecode::read(&bytes).unwrap().target, Target::Xbox360);
    assert_eq!(
        bytecode::read_for_target(&bytes, Target::WiiU).unwrap(),
        chunk
    );
    assert_eq!(
        bytecode::read_for_target(&bytes, Target::Xbox360)
            .unwrap()
            .main,
        chunk.main
    );
    assert!(bytecode::read_for_target(&bytes, Target::Pc).is_err());
    assert!(bytecode::read_for_target(&bytes, Target::Ps4).is_err());
    let text = assembly::disassemble(&chunk).unwrap();
    assert!(text.starts_with(".hvk 1 t6-wiiu\n"));
    assert_eq!(assembly::assemble(&text).unwrap().target, Target::WiiU);
}
