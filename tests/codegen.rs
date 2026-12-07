use hvk_tool::{
    bytecode::{self, Constant, opcode::Instruction},
    compiler::codegen::{self, Constants, Registers},
};

#[test]
fn native_literal_return_compiles() {
    let chunk = codegen::compile(
        b"return 0.7, .5, 1e-2, 0x151",
        "artifacts/literals/input.lua",
    )
    .unwrap();
    assert_eq!(chunk.main.max_stack, 4);
    assert_eq!(chunk.main.code.len(), 6);
    assert_eq!(
        bytecode::read(&bytecode::write(&chunk).unwrap()).unwrap(),
        chunk
    );
    if let Some(path) = std::env::var_os("HVK_LITERAL_REFERENCE") {
        let expected = std::fs::read(path).unwrap();
        assert_eq!(bytecode::write(&chunk).unwrap(), expected);
    } else {
        eprintln!("SKIP: HVK_LITERAL_REFERENCE is unset; optional C byte comparison was not run");
    }
    assert!(codegen::compile(b"return f()", "test.lua").is_ok());
    assert!(codegen::compile(b"local x=1", "test.lua").is_ok());
}
#[test]
fn register_constant_and_jump_invariants() {
    let mut r = Registers::default();
    assert_eq!(r.reserve(3).unwrap(), 0);
    r.release_to(1).unwrap();
    assert_eq!(r.reserve(1).unwrap(), 1);
    assert_eq!(r.max_stack(), 3);
    assert!(r.release_to(3).is_err());
    assert!(r.reserve(248).is_err());
    let mut k = Constants::default();
    assert_eq!(k.intern(Constant::Number(0)).unwrap(), 0);
    assert_eq!(k.intern(Constant::Number(0x80000000)).unwrap(), 0);
    assert_eq!(
        k.intern(Constant::String(Some(b"x\0".to_vec()))).unwrap(),
        1
    );
    let mut code = vec![Instruction::abx(28, 0, 65535).unwrap().0; 3];
    codegen::patch_jump(&mut code, 0, 3).unwrap();
    assert_eq!(Instruction(code[0]).sbx(), 2);
    codegen::patch_jump(&mut code, 2, 0).unwrap();
    assert_eq!(Instruction(code[2]).sbx(), -3);
    assert!(codegen::patch_jump(&mut code, 0, 65537).is_err());
}
