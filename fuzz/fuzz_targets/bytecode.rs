#![no_main]
use hvk_tool::{assembly, bytecode, compiler::codegen, decompiler};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(chunk) = bytecode::read(data) {
        assert_eq!(bytecode::write(&chunk).unwrap(), data);
        if let Ok(text) = assembly::disassemble(&chunk) {
            assert_eq!(assembly::assemble(&text).unwrap(), chunk);
        }
        let _ = decompiler::analyze(&chunk);
        if let Ok(source) = decompiler::decompile(&chunk, "test.lua") {
            let rebuilt =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, chunk.target)
                    .unwrap();
            assert_eq!(bytecode::write(&rebuilt).unwrap(), data);
        }
    }
});
