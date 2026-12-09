#[path = "common/recovery.rs"]
mod recovery;
use hvk_tool::{
    bytecode::{self, Constant, Target, opcode::Instruction},
    compiler::{
        codegen,
        parser::{self, Expr, Statement},
    },
    decompiler, hash,
};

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
            let source = recovery::exact_source(&chunk, "test.lua").unwrap();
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
            let original = recovery::assert_exact(source, path, Target::T7Pc);
            assert!(decompiler::decompile(&original, "wrong.lua").is_err());
        }
    }
}

#[test]
fn t7_closures_support_more_than_sixty_upvalues() {
    let names: Vec<_> = (0..88).map(|i| format!("v{i}")).collect();
    let values: Vec<_> = (0..88).map(|i| i.to_string()).collect();
    let source = format!(
        "local {}={} return function() return {} end",
        names.join(","),
        values.join(","),
        names.join(",")
    );
    let chunk = compile(&source);
    assert_eq!(chunk.main.children[0].upvalues, 88);
    assert_eq!(chunk.main.children[0].code.len(), 90); // 88 reads and two returns
    assert_eq!(
        chunk
            .main
            .code
            .iter()
            .filter(|w| Instruction(**w).opcode() == 84)
            .count(),
        88
    );
    decompiler::analyze(&chunk).unwrap();
    recovery::exact_source(&chunk, "test.lua").unwrap();
    assert!(
        codegen::compile(source.as_bytes(), "test.lua")
            .unwrap_err()
            .message
            .contains("upvalue limit")
    );

    // Tool's supported metadata bound: accumulate captures from two lexical
    // levels, avoiding the separate 200-local and 250-register limits.
    for count in [255, 256] {
        let outer: Vec<_> = (0..127).map(|i| format!("a{i}")).collect();
        let inner: Vec<_> = (0..count - 127).map(|i| format!("b{i}")).collect();
        let uses: String = outer
            .iter()
            .chain(&inner)
            .map(|n| format!("out={n};"))
            .collect();
        let source = format!(
            "local {} return function() local {} return function() {uses} end end",
            outer.join(","),
            inner.join(",")
        );
        let result =
            codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T7Pc);
        if count == 255 {
            let c = result.unwrap();
            assert_eq!(c.main.children[0].children[0].upvalues, 255);
            decompiler::analyze(&c).unwrap();
            bytecode::write(&c).unwrap();
        } else {
            assert!(result.unwrap_err().message.contains("upvalue limit"));
        }
    }
}
