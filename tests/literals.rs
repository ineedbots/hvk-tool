use hvk_tool::{bytecode::Constant, compiler::literal::parse};

#[test]
fn float32_bits_and_decimal_validation() {
    for (s, bits) in [
        (b"0.7".as_slice(), 0x3f333333),
        (b".5", 0x3f000000),
        (b"1e-2", 0x3c23d70a),
        (b"0x151", 0x43a88000),
    ] {
        assert_eq!(parse(s, false).unwrap(), Constant::Number(bits));
    }
    for s in [
        b"1..2".as_slice(),
        b"1e",
        b"1e+",
        b"inf",
        b"nan",
        b"-1",
        b"1_2",
        b"0x",
    ] {
        assert!(parse(s, false).is_err());
    }
}

#[test]
fn t6_integer_suffixes_and_target_width() {
    assert_eq!(
        parse(b"0xffffffffhi", true).unwrap(),
        Constant::LightUserData(u64::from(u32::MAX))
    );
    assert_eq!(
        parse(b"0x123456789abcdef0HL", true).unwrap(),
        Constant::Ui64(0x123456789abcdef0)
    );
    for s in [b"0x1hl".as_slice(), b"0x100000000hi", b"0xhl", b"0xggHi"] {
        assert!(parse(s, true).is_err());
    }
    assert!(parse(b"0x10hl", false).is_err());
}

#[test]
fn decimal_constants_match_optional_c_reference() {
    let Some(path) = std::env::var_os("HVK_LITERAL_REFERENCE") else {
        eprintln!("SKIP: HVK_LITERAL_REFERENCE is unset; optional reference checks were not run");
        return;
    };
    let bytes = std::fs::read(path).expect("configured C reference must exist");
    let chunk = hvk_tool::bytecode::read(&bytes).unwrap();
    let expected: Vec<_> = [b"0.7".as_slice(), b".5", b"1e-2", b"0x151"]
        .into_iter()
        .map(|s| parse(s, false).unwrap())
        .collect();
    assert_eq!(chunk.main.constants, expected);
}

#[test]
fn integer_recovery_preserves_width_and_alignment() {
    use clap::ValueEnum;
    use hvk_tool::{
        bytecode::{self, Target},
        compiler::codegen::compile_for_target,
        decompiler::decompile,
    };
    for &target in Target::value_variants() {
        let literal = if target.size_width() == 8 {
            "0xffffffffffffffffhi"
        } else {
            "0xffffffffhi"
        };
        let source = format!("return {literal}, 0xfffffffffffffff0hl");
        let mut chunk = compile_for_target(source.as_bytes(), "test.lua", true, target).unwrap();
        let recovered = decompile(&chunk, "test.lua").unwrap();
        assert!(recovered.contains(literal));
        let rebuilt = compile_for_target(recovered.as_bytes(), "test.lua", true, target).unwrap();
        assert_eq!(
            bytecode::write(&rebuilt).unwrap(),
            bytecode::write(&chunk).unwrap()
        );
        chunk.main.constants[1] = Constant::Ui64(1);
        assert!(decompile(&chunk, "test.lua").is_err());
    }
}
