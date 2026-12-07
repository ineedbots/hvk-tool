#![no_main]
use hvk_tool::{bytecode, compiler::codegen, decompiler};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(chunk) = codegen::compile(data, "test.lua") {
        let bytes = bytecode::write(&chunk).unwrap();
        assert_eq!(bytecode::read(&bytes).unwrap(), chunk);
        if let Ok(source) = decompiler::decompile(&chunk, "test.lua") {
            let rebuilt = codegen::compile(source.as_bytes(), "test.lua").unwrap();
            assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes);
        }
    }
});
