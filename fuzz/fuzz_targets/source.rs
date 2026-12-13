#![no_main]
use hvk_tool::{bytecode, compiler::codegen, decompiler};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    for target in [
        bytecode::Target::Pc,
        bytecode::Target::T7Pc,
        bytecode::Target::T8Pc,
        bytecode::Target::T8Ps4,
    ] {
        for integers in [false, true] {
            if let Ok(chunk) = codegen::compile_for_target(data, "test.lua", integers, target) {
                let bytes = bytecode::write(&chunk).unwrap();
                assert_eq!(bytecode::read_for_target(&bytes, target).unwrap(), chunk);
                if let Ok(source) = decompiler::decompile(&chunk, "test.lua") {
                    let rebuilt = codegen::compile_for_target(
                        source.as_bytes(),
                        "test.lua",
                        integers,
                        target,
                    )
                    .unwrap();
                    assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes);
                }
            }
        }
    }
});
