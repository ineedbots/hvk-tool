#![no_main]
use hvk_tool::{bytecode, compiler::codegen, decompiler};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    for target in [bytecode::Target::Pc, bytecode::Target::T7Pc] {
        if let Ok(chunk) = codegen::compile_for_target(data, "test.lua", false, target) {
            let bytes = bytecode::write(&chunk).unwrap();
            assert_eq!(bytecode::read(&bytes).unwrap(), chunk);
            if let Ok(source) = decompiler::decompile(&chunk, "test.lua") {
                let rebuilt =
                    codegen::compile_for_target(source.as_bytes(), "test.lua", false, target)
                        .unwrap();
                assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes);
            }
        }
    }
});
