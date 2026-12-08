//! Stack overflows abort, so exercise each case in a separate test process.
use hvk_tool::{assembly, bytecode, compiler::codegen, decompiler};
use std::process::Command;

#[test]
fn constrained_stack_subprocesses() {
    for case in ["expressions", "functions", "prototypes"] {
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "stack_child", "--ignored", "--nocapture"])
            .env("HVK_STACK_CASE", case)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{case}: {}\n{}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
#[ignore = "only run by constrained_stack_subprocesses"]
fn stack_child() {
    let Ok(case) = std::env::var("HVK_STACK_CASE") else {
        eprintln!(
            "SKIP: HVK_STACK_CASE is unset; stack_child is driven by constrained_stack_subprocesses"
        );
        return;
    };
    std::thread::Builder::new()
        .name(format!("1MiB-{case}"))
        .stack_size(1024 * 1024)
        .spawn(move || match case.as_str() {
            "expressions" => {
                // Each shape has its own syntax/tree budget. Assert both sides
                // of the actual boundary instead of allowing arbitrary errors.
                for (shape, maximum, error) in [
                    (0, 126, "syntax nesting limit exceeded"),
                    (1, 128, "expression tree depth limit exceeded"),
                    (2, 127, "expression tree depth limit exceeded"),
                ] {
                    for depth in [8, maximum - 1, maximum, maximum + 1] {
                        let source = match shape {
                            0 => format!("return {}x{}", "(".repeat(depth), ")".repeat(depth)),
                            1 => format!("return {}", vec!["x"; depth].join("+")),
                            _ => format!("return x{}", ".x".repeat(depth)),
                        };
                        let result = codegen::compile(source.as_bytes(), "test.lua");
                        if depth > maximum {
                            assert!(result.unwrap_err().message.contains(error));
                        } else {
                            let chunk = result.unwrap();
                            if shape != 0 && depth == maximum {
                                assert_eq!(
                                    decompiler::decompile(&chunk, "test.lua")
                                        .unwrap_err()
                                        .message,
                                    "method resolution nesting limit exceeded"
                                );
                            } else {
                                exact_recovery(&chunk);
                            }
                        }
                    }
                }
            }
            "functions" => {
                for depth in [8, 32, 62, 63, 64] {
                    let source = format!(
                        "{}return x{}",
                        "return function() ".repeat(depth),
                        " end".repeat(depth)
                    );
                    let result = codegen::compile(source.as_bytes(), "test.lua");
                    if depth == 64 {
                        assert!(
                            result
                                .unwrap_err()
                                .message
                                .contains("syntax nesting limit exceeded")
                        );
                    } else {
                        exact_recovery(&result.unwrap());
                    }
                }
            }
            "prototypes" => {
                // Build directly to reach binary/assembly/analysis depth limits
                // independently of the source parser's nesting budget.
                for depth in [8, 64, 127, 128, 129] {
                    let chunk = codegen::compile(b"return x", "test.lua").unwrap();
                    // Raw padding of nested prototypes differs by absolute offset;
                    // assemble automatic padding rather than silently skipping it.
                    let identity = hvk_tool::hash::source_identity("test.lua").unwrap();
                    let anonymous = hvk_tool::hash::function_hash(&identity, None);
                    let main_hash = chunk.main.hash.unwrap();
                    let mut text = String::from(".hvk 1 t6-pc\n");
                    for level in 0..depth {
                        let hash = if level == 0 { main_hash } else { anonymous };
                        text.push_str(".prototype 0 0 2 2\n.padding auto\n.code\n");
                        if level + 1 < depth {
                            text.push_str("CLOSURE R0 P0\nRETURN R0 2 0\n");
                        } else {
                            text.push_str("RETURN R0 1 0\n");
                        }
                        text.push_str(&format!(".constants\n.hash 0x{hash:08x}\n.children\n"));
                    }
                    text.push_str(&".end\n".repeat(depth));
                    let result = assembly::assemble(&text);
                    if depth == 129 {
                        assert!(
                            result
                                .unwrap_err()
                                .message
                                .contains("nesting limit exceeded")
                        );
                    } else {
                        let chunk = result.unwrap();
                        let bytes = bytecode::write(&chunk).unwrap();
                        let chunk = bytecode::read(&bytes).unwrap();
                        decompiler::analyze(&chunk).unwrap();
                        assert_eq!(
                            decompiler::decompile(&chunk, "test.lua")
                                .unwrap_err()
                                .message,
                            "function must end with an implicit zero-value RETURN"
                        );
                    }
                }
            }
            _ => panic!("unknown stack case"),
        })
        .unwrap()
        .join()
        .unwrap();
}

fn exact_recovery(chunk: &bytecode::Chunk) {
    let source = decompiler::decompile(chunk, "test.lua").unwrap();
    let rebuilt = codegen::compile(source.as_bytes(), "test.lua").unwrap();
    assert_eq!(
        bytecode::write(&rebuilt).unwrap(),
        bytecode::write(chunk).unwrap()
    );
}
