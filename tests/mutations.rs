use hvk_tool::{assembly, bytecode, compiler::codegen, decompiler};

#[test]
fn deterministic_bytecode_and_assembly_mutations_do_not_panic() {
    // Small seeds and bounded mutations keep malformed-input coverage repeatable
    // in ordinary CI; this complements, rather than replaces, coverage fuzzing.
    use bytecode::Target::*;
    for (target, source) in [
        (Pc, "return 42"),
        (Xbox360, "return 0x10hl"),
        (T7Pc, "return x << 2"),
        (T8Ps4, "return @Engine, 0x12xh"),
        (T8Pc, "require 'ui.foo'"),
        (Pc, "local t={1,x=2}; return t"),
        (Pc, "local x=1; return function() return x end"),
    ] {
        let chunk =
            codegen::compile_for_target(source.as_bytes(), "test.lua", true, target).unwrap();
        let original = bytecode::write(&chunk).unwrap();
        for position in 0..original.len() {
            for mask in [1, 0x80, 0xff] {
                let mut bytes = original.clone();
                bytes[position] ^= mask;
                if let Ok(chunk) = bytecode::read_for_target(&bytes, target) {
                    let _ = decompiler::analyze(&chunk);
                    let _ = decompiler::decompile(&chunk, "test.lua");
                }
            }
        }
        let original = assembly::disassemble(&chunk).unwrap();
        for position in 0..original.len() {
            let mut bytes = original.as_bytes().to_vec();
            bytes[position] = b'!';
            let text = std::str::from_utf8(&bytes).unwrap();
            let _ = assembly::assemble(text);
        }
    }
}
