use hvk_tool::{
    bytecode::{self, Constant, Target, opcode::Instruction},
    compiler::{
        codegen,
        parser::{self, Expr, Statement},
    },
    decompiler, hash,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, path::PathBuf};

fn compile(source: &str) -> bytecode::Chunk {
    codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T7Pc).unwrap()
}

fn shape(expression: &Expr) -> String {
    match expression {
        Expr::Binary(op, l, r) => format!("({} {op} {})", shape(l), shape(r)),
        Expr::Unary(op, value) => format!("({op} {})", shape(value)),
        Expr::Name(name) => String::from_utf8(name.clone()).unwrap(),
        _ => panic!("unexpected expression {expression:?}"),
    }
}

#[test]
fn beta_operator_precedence_and_associativity_are_target_specific() {
    // Independent transcription of beta Parser::c_opPriority at 0x22fed60.
    // AND and OR share precedence; shifts share CONCAT's left priority only.
    for (source, expected) in [
        ("a | b & c", "((a | b) & c)"),
        ("a & b | c", "((a & b) | c)"),
        ("a << b >> c", "((a << b) >> c)"),
        ("a | b << c + d * e", "(a | (b << (c + (d * e))))"),
        ("a .. b << c", "(a .. (b << c))"),
        ("a << b .. c", "((a << b) .. c)"),
        ("a == b & c and d", "((a == (b & c)) and d)"),
        ("-a ^ b << c", "((- (a ^ b)) << c)"),
    ] {
        let source = format!("return {source}");
        let tree = parser::parse_for_target(source.as_bytes(), false, Target::T7Pc).unwrap();
        let Statement::Return(values) = &tree[0] else {
            panic!()
        };
        assert_eq!(shape(&values[0]), expected, "{source}");
    }
    for source in [
        "return a << b",
        "return a >> b",
        "return a & b",
        "return a | b",
    ] {
        for target in [
            Target::Pc,
            Target::Pc64,
            Target::Xbox360,
            Target::Ps3,
            Target::WiiU,
            Target::Ps4,
            Target::Ps5,
        ] {
            assert!(
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).is_err()
            );
        }
    }
    for source in [
        "return a <<< b",
        "return a >>> b",
        "return a && b",
        "return a || b",
        "return ~a",
    ] {
        assert!(parser::parse_for_target(source.as_bytes(), false, Target::T7Pc).is_err());
    }
}

#[test]
fn bitwise_register_and_constant_operands_emit_physical_t7_words() {
    for (operator, opcode) in [("<<", 60u8), (">>", 62), ("&", 64), ("|", 66)] {
        for (expression, word) in [
            (
                format!("a {operator} b"),
                (u32::from(opcode) << 25) | 2 | (1 << 8),
            ),
            (
                format!("a {operator} 3"),
                (u32::from(opcode) << 25) | 2 | (256 << 8),
            ),
            (
                format!("3 {operator} b"),
                (u32::from(opcode + 1) << 25) | 2 | (1 << 8),
            ),
        ] {
            let chunk = compile(&format!("return function(a,b) return {expression} end"));
            let child = &chunk.main.children[0];
            assert_eq!(child.code[0], word, "{expression}");
            assert_eq!(child.max_stack, 3);
            assert_eq!(child.code[1], 0x12040002); // RETURN R2, one result
            assert_eq!(child.code[2], 0x12020000); // implicit RETURN, no results
            assert_eq!(Instruction(chunk.main.code[0]).opcode(), 74); // CLOSURE
            decompiler::analyze(&chunk).unwrap();
            let source = decompiler::decompile(&chunk, "test.lua").unwrap();
            assert!(source.contains(operator));
        }
    }
}

#[test]
fn bitwise_folding_matches_signed_x64_conversion_and_masked_shifts() {
    // Values follow beta constantFold's actual CVTTSS2SI/SHL/SAR/AND/OR
    // instructions, not Rust's saturating casts or host-sized integer shifts.
    for (expression, expected) in [
        ("-3.75 >> 1.9", -2.0f32),
        ("1 << 31", -2147483648.0),
        ("1 << 32", 1.0),
        ("1 << -1", -2147483648.0),
        ("-4 >> 33", -2.0),
        ("16777215 << 8", -256.0),
        ("2147483648 & 1", 0.0),
        ("-2147483648 >> 31", -1.0),
        ("1e40 & 1", 0.0),
        ("-1e40 >> 31", -1.0),
        ("5.9 & 3.1", 1.0),
        ("4.9 | 1.9", 5.0),
        ("1 | 2 & 4", 0.0),
        ("1 | 2 << 3 + 1", 33.0),
    ] {
        let chunk = compile(&format!("return {expression}"));
        assert_eq!(
            chunk.main.constants,
            [Constant::Number(expected.to_bits())],
            "{expression}"
        );
        assert_eq!(chunk.main.code, [0x32000000, 0x12040000, 0x12020000]);
    }
}

#[test]
fn t7_hashes_and_recovered_named_closures_use_every_byte() {
    assert_eq!(
        hash::function_hash_for_target("@ui/ffotd.lua", Some("(main chunk)"), Target::T7Pc),
        0x221866c4
    );
    assert_eq!(
        hash::function_hash("@ui/ffotd.lua", Some("(main chunk)")),
        0x9908ce29
    );
    for path in ["test.lua", "ui/test.lua"] {
        for source in [
            "local function OriginalName(a,b) return a << b end return OriginalName",
            "local x=3 local function Recursive(a) if a then return Recursive(x & a) end return x end return Recursive",
            "local t={} function t:m(a) return self.x | a end function t.f(a,b) return a >> b end return t",
            "function Global.Method(a,b) return a & b end",
            "return function(a) return function(b) return a | b end end",
        ] {
            let original =
                codegen::compile_for_target(source.as_bytes(), path, false, Target::T7Pc).unwrap();
            let recovered =
                decompiler::decompile(&original, path).unwrap_or_else(|e| panic!("{source}: {e}"));
            let rebuilt =
                codegen::compile_for_target(recovered.as_bytes(), path, false, Target::T7Pc)
                    .unwrap();
            assert_eq!(
                bytecode::write(&original).unwrap(),
                bytecode::write(&rebuilt).unwrap()
            );
            assert!(decompiler::decompile(&original, "wrong.lua").is_err());
        }
    }
}

#[test]
fn shipping_source_recovery_matches_originals_or_pinned_backlog() {
    let Some(root) = std::env::var_os("HVK_T7_PC_ROOT") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_T7_PC").is_none(),
            "HVK_T7_PC_ROOT required"
        );
        println!("SKIP: set HVK_T7_PC_ROOT to the export containing ui and ui_mp");
        return;
    };
    let root = PathBuf::from(root);
    let rows = |text: &'static str| {
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| l.split_once('\t').unwrap())
    };
    let mut backlog: BTreeMap<_, _> =
        rows(include_str!("fixtures/t7-pc/source-unsupported.tsv")).collect();
    assert_eq!(backlog.len(), 32);
    let mut exact = 0;
    let mut unsupported = 0;
    for (digest, relative) in rows(include_str!("fixtures/t7-pc/manifest.tsv")) {
        let bytes = fs::read(root.join(relative)).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            digest,
            "{relative}"
        );
        let original = bytecode::read_for_target(&bytes, Target::T7Pc).unwrap();
        let logical = relative.strip_suffix('c').unwrap();
        match (
            decompiler::decompile(&original, logical),
            backlog.remove(relative),
        ) {
            (Ok(source), None) => {
                let rebuilt =
                    codegen::compile_for_target(source.as_bytes(), logical, false, Target::T7Pc)
                        .unwrap();
                assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes, "{relative}");
                exact += 1;
            }
            (Err(error), Some(expected)) => {
                assert!(error.message.contains(expected), "{relative}: {error}");
                unsupported += 1;
            }
            (result, expected) => panic!(
                "unexpected recovery result for {relative}: {result:?}; backlog: {expected:?}"
            ),
        }
    }
    assert!(backlog.is_empty());
    assert_eq!((exact, unsupported), (2286, 32));
    println!(
        "T7 source: {exact}/2318 complete byte matches; {unsupported} pinned explicit failures"
    );
}
