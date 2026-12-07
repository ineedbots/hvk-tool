use hvk_tool::{assembly, bytecode, compiler::codegen, decompiler};

#[test]
fn deterministic_bytecode_and_assembly_mutations_do_not_panic() {
    // Small seeds and bounded mutations keep malformed-input coverage repeatable
    // in ordinary CI; this complements, rather than replaces, coverage fuzzing.
    for source in [
        "return 42",
        "local t={1,x=2}; return t",
        "local x=1; return function() return x end",
    ] {
        let chunk = codegen::compile(source.as_bytes(), "test.lua").unwrap();
        let original = bytecode::write(&chunk).unwrap();
        for position in 0..original.len() {
            for mask in [1, 0x80, 0xff] {
                let mut bytes = original.clone();
                bytes[position] ^= mask;
                if let Ok(chunk) = bytecode::read(&bytes) {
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
