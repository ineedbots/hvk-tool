use hvk_tool::{assembly, bytecode, compiler::codegen};

#[test]
fn annotated_disassembly_preserves_binary_and_identifies_functions() {
    let source = b"local x='a\\n\\000\\255' local function f(y) return x+y end return f(2)";
    let chunk = codegen::compile(source, "test.lua").unwrap();
    let text = assembly::disassemble(&chunk).unwrap();
    assert!(text.contains("# Function main:"));
    assert!(text.contains("# Function main.0:"));
    assert!(text.contains("raw=0x"));
    assert!(text.contains("K0=\"a\\n\\x00\\xff\""));
    assert!(text.contains("DATA local capture R0"));
    assert_eq!(assembly::assemble(&text).unwrap(), chunk);
    assert_eq!(assembly::disassemble(&chunk).unwrap(), text);
}

#[test]
fn annotations_do_not_require_valid_vm_references() {
    use bytecode::opcode::Instruction;
    let mut chunk = codegen::compile(b"return 1", "test.lua").unwrap();
    chunk.main.code = vec![
        Instruction::abx(25, 0, 999).unwrap().0,
        Instruction::abx(66, 0, 999).unwrap().0,
        0xfeabcdef,
        Instruction::abc(41, 0, 7, 257).unwrap().0,
    ];
    let text = assembly::disassemble(&chunk).unwrap();
    assert!(text.contains("K999=<out of bounds>"));
    assert!(text.contains("main.999 <out of bounds>"));
    assert!(text.contains(".word 0xfeabcdef"));
    assert!(text.contains("B=K7=<out of bounds>; C=K1=<out of bounds>"));
    assert_eq!(assembly::assemble(&text).unwrap(), chunk);
}

#[test]
fn external_dump_disassembly_roundtrip() {
    let Some(root) = std::env::var_os("HVK_DUMP_ROOT") else {
        eprintln!("SKIP: HVK_DUMP_ROOT is unset; optional reference checks were not run");
        return;
    };
    let mut dirs = vec![std::path::PathBuf::from(root)];
    let mut count = 0;
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if !path.extension().is_some_and(|ext| ext == "lua") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            if !bytes.starts_with(b"\x1bLua") {
                continue;
            }
            let chunk =
                bytecode::read(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let text = assembly::disassemble(&chunk).unwrap();
            let rebuilt = assembly::assemble_checked(&text)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(
                bytecode::write(&rebuilt).unwrap(),
                bytes,
                "{}",
                path.display()
            );
            let editable = assembly::disassemble_editable(&chunk).unwrap();
            assert_eq!(
                bytecode::write(&assembly::assemble_checked(&editable).unwrap()).unwrap(),
                bytes,
                "editable {}",
                path.display()
            );
            count += 1;
        }
    }
    assert!(count > 0, "no compiled Lua files found");
    println!("Disassembled and reassembled {count} game chunks byte for byte");
}
