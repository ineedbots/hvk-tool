use hvk_tool::{
    assembly,
    bytecode::{self, opcode::Instruction},
    compiler::codegen,
};

fn program(code: &str, constants: &str) -> String {
    format!(
        ".hvk 1 t6-pc\n.prototype 0 0 2 8\n.padding auto\n.code\n{code}\n.constants\n{constants}\n.hash none\n.children\n.end\n"
    )
}

#[test]
fn symbolic_operands_choose_rk_variants_and_check_references() {
    let text = program(
        "LOADK R0 K0\nADD R1 K1 R0\nADD_BK R2 R0 K1\nRETURN R1 2 0",
        "number 0x3f800000\nnumber 0x40000000",
    );
    let chunk = assembly::assemble_checked(&text).unwrap();
    let a = Instruction(chunk.main.code[1]);
    assert_eq!((a.opcode(), a.b(), a.c()), (41, 1, 0));
    let b = Instruction(chunk.main.code[2]);
    assert_eq!((b.opcode(), b.b(), b.c()), (40, 0, 257));
    for (from, to, message) in [
        ("R0 K0", "R0 K2", "constant index 2"),
        ("ADD R1", "ADD R8", "register index 8"),
        ("R0 K0", "R0 U0", "not valid"),
        ("K1 R0", "K256 R0", "RK index exceeds"),
    ] {
        let err = assembly::assemble(&text.replace(from, to)).unwrap_err();
        assert!(err.to_string().contains(message), "{err}");
    }
}

#[test]
fn automatic_padding_tracks_parent_constant_edits_and_nested_functions() {
    let original = codegen::compile(
        b"y='x' return function() return function() return 1 end end",
        "test.lua",
    )
    .unwrap();
    let expected = codegen::compile(
        b"y='xx' return function() return function() return 1 end end",
        "test.lua",
    )
    .unwrap();
    let text = assembly::disassemble(&original).unwrap();
    let edited = text.replace("string 7800 #", "string 787800 #");
    assert_ne!(edited, text);
    assert!(
        assembly::assemble(&edited)
            .unwrap_err()
            .to_string()
            .contains("padding")
    );
    let automatic = edited
        .lines()
        .map(|line| {
            if line.starts_with(".padding ") {
                ".padding auto"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let actual = assembly::assemble_checked(&automatic).unwrap();
    assert_eq!(
        bytecode::write(&actual).unwrap(),
        bytecode::write(&expected).unwrap()
    );
    assert_eq!(assembly::assemble(&text).unwrap(), original);
}

#[test]
fn checked_mode_reports_numeric_reference_and_register_span_errors() {
    for (code, message) in [
        ("LOADK 0 9", "constant index 9"),
        ("GETUPVAL 0 0 0", "upvalue index 0"),
        ("CLOSURE 0 0", "child prototype index 0"),
        ("CALL 7 3 1", "register index 9"),
        ("LOADNIL 3 1 0", "reversed LOADNIL"),
        ("JMP 0 -2", "jump target outside"),
        ("JMP 0 0\nDATA 0 0", "jump targets DATA"),
        ("GETGLOBAL 0 0", "must be a string"),
        (".word 0xfe000000", "unknown opcode"),
    ] {
        let text = program(code, "number 0x3f800000");
        assembly::assemble(&text).unwrap();
        let err = assembly::assemble_checked(&text).unwrap_err();
        assert!(err.to_string().contains(message), "{code}: {err}");
        assert!(err.to_string().contains("main instruction"));
    }
}

#[test]
fn symbolic_closures_and_capture_validation() {
    let original = codegen::compile(
        b"local x=1 return function() return function() return x end end",
        "test.lua",
    )
    .unwrap();
    let text = assembly::disassemble(&original)
        .unwrap()
        .replace("CLOSURE 1 0", "CLOSURE R1 P0")
        .replace("GETUPVAL 0 0 0", "GETUPVAL R0 U0 0");
    assert_eq!(assembly::assemble_checked(&text).unwrap(), original);
    let bad = text.replacen("DATA 1 0", "DATA 1 200", 1);
    assert_ne!(bad, text);
    assert!(
        assembly::assemble_checked(&bad)
            .unwrap_err()
            .to_string()
            .contains("register index 200")
    );
}

#[test]
fn editable_output_uses_symbols_and_preserves_default_raw_padding() {
    let mut chunk =
        codegen::compile(b"local x=1 return function() return x+2 end", "test.lua").unwrap();
    let editable = assembly::disassemble_editable(&chunk).unwrap();
    assert!(editable.contains(".padding auto"));
    assert!(editable.contains("LOADK R0 K0"));
    assert!(editable.contains("P0"));
    assert!(editable.contains("GETUPVAL R0 U0"));
    assert_eq!(assembly::assemble_checked(&editable).unwrap(), chunk);
    assert!(!chunk.main.code_padding.is_empty());
    chunk.main.code_padding.fill(0xaa);
    let raw = assembly::disassemble(&chunk).unwrap();
    assert_eq!(assembly::assemble(&raw).unwrap(), chunk);
    let normalized =
        assembly::assemble_checked(&assembly::disassemble_editable(&chunk).unwrap()).unwrap();
    assert!(normalized.main.code_padding.iter().all(|&b| b == b'_'));
}
