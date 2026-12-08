#![no_main]
use hvk_tool::{assembly, bytecode, decompiler};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        if let Ok(chunk) = assembly::assemble(text) {
            let bytes = bytecode::write(&chunk).unwrap();
            if let Ok(checked) = assembly::assemble_checked(text) {
                assert_eq!(bytecode::write(&checked).unwrap(), bytes);
            }
            assert_eq!(
                bytecode::read_for_target(&bytes, chunk.target).unwrap(),
                chunk
            );
            let _ = decompiler::analyze(&chunk);
            let _ = decompiler::decompile(&chunk, "test.lua");
        }
    }
});
