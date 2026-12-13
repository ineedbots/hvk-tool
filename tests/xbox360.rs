use hvk_tool::bytecode::{self, Target};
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
        Target::Xbox360,
        &[
            bytecode::Constant::Number(0x3f800000),
            bytecode::Constant::Ui64(0x0102030405060708),
        ],
    );
}

#[test]
fn target_compilation_and_exact_recovery() {
    common::exact_recovery(Target::Xbox360);
}

#[test]
#[cfg_attr(not(hvk_corpus = "XBOX360"), ignore = "requires HVK_XBOX360_ROOT")]
fn supplied_xbox360_corpus_is_lossless_and_recovers_exactly() {
    common::corpus(
        Target::Xbox360,
        "HVK_XBOX360_ROOT",
        "HVK_REQUIRE_XBOX360",
        include_str!("fixtures/xbox360/manifest.tsv"),
        1033,
    );
}

#[test]
fn xbox360_cli_and_target_mismatch() {
    common::cli(Target::Xbox360);
}
