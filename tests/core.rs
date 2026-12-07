use hvk_tool::assembly;
use hvk_tool::bytecode::opcode::{Instruction, NAMES};
use hvk_tool::bytecode::{self, Chunk, Constant, Prototype, TypeEntry};

// Independent hand-authored chunk, including absolute alignment at byte 35.
fn golden() -> Vec<u8> {
    vec![
        0x1b, b'L', b'u', b'a', 0x51, 13, 1, 4, 4, 4, 4, 0, 0, 0, 0, 0, 0, 0, // types
        0, 0, 0, 0, // upvalues
        0, 0, 0, 0, // parameters
        2, 2, 0, 0, 0, // vararg, stack
        1, 0, 0, 0, b'_', // count, alignment
        0, 0, 2, 0x12, // RETURN 0 1 0
        0, 0, 0, 0, // constants
        0, 0, 0, 0, // hash marker
        0, 0, 0, 0, // children
    ]
}

#[test]
fn independent_binary_and_assembly_fixture() {
    let bytes = golden();
    let chunk = bytecode::read(&bytes).unwrap();
    assert_eq!(chunk.main.code, [0x12020000]);
    assert_eq!(bytecode::write(&chunk).unwrap(), bytes);
    let text = ".hvk 1 t6-pc\n.prototype 0 0 2 2\n.padding 5f\n.code\nRETURN 0 1 0\n.constants\n.hash none\n.children\n.end\n";
    assert_eq!(
        bytecode::write(&assembly::assemble(text).unwrap()).unwrap(),
        bytes
    );
}

#[test]
fn all_constant_payloads_preserve_bits() {
    let mut chunk = bytecode::read(&golden()).unwrap();
    chunk.main.constants = vec![
        Constant::Nil,
        Constant::Boolean(0xff),
        Constant::LightUserData(u64::from(u32::MAX)),
        Constant::Number(0x80000000),
        Constant::Number(0x7fc01234),
        Constant::Number(0x7f800000),
        Constant::String(None),
        Constant::String(Some(vec![0])),
        Constant::String(Some(vec![255, 0, b'#', 0])),
        Constant::Ui64(u64::MAX),
        Constant::Number(0x80000000),
    ];
    assert_eq!(
        bytecode::read(&bytecode::write(&chunk).unwrap()).unwrap(),
        chunk
    );
    assert_eq!(
        assembly::assemble(&assembly::disassemble(&chunk).unwrap()).unwrap(),
        chunk
    );
}

#[test]
fn labels_and_operand_limits() {
    let text = ".hvk 1 t6-pc\n.prototype 0 0 0 2\n.padding 5f\n.code\nstart: JMP 0 @end\nJMP 0 @start\nend: RETURN 0 1 0\n.constants\n.hash none\n.children\n.end\n";
    let chunk = assembly::assemble(text).unwrap();
    assert_eq!(Instruction(chunk.main.code[0]).sbx(), 1);
    assert_eq!(Instruction(chunk.main.code[1]).sbx(), -2);
    for bad in [
        text.replace("@end", "@missing"),
        text.replace("end: RETURN", "start: RETURN"),
        text.replace("RETURN 0 1 0", "RETURN 0 1 512"),
        text.replace("JMP 0 @end", "JMP 0 -65536"),
    ] {
        assert!(assembly::assemble(&bad).is_err());
    }
    for op in 0..NAMES.len() as u8 {
        for (a, b, c) in [(0, 0, 0), (255, 255, 511), (17, 123, 257)] {
            let i = Instruction::abc(op, a, b, c).unwrap();
            assert_eq!((i.opcode(), i.a(), i.b(), i.c()), (op, a, b, c));
        }
    }
}

#[test]
fn malformed_inputs_do_not_panic() {
    let bytes = golden();
    for end in 0..bytes.len() {
        assert!(bytecode::read(&bytes[..end]).is_err());
    }
    let mut trailing = bytes.clone();
    trailing.push(0);
    assert!(bytecode::read(&trailing).is_err());
    let mut count = bytes.clone();
    count[14..18].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(bytecode::read(&count).is_err());
    let mut debug = bytes.clone();
    debug[44..48].copy_from_slice(&32u32.to_le_bytes());
    assert!(bytecode::read(&debug).is_err());
    for bad in ["", ".hvk 2 t6-pc", ".hvk 1 t7", ".hvk 1 t6-pc\n.prototype"] {
        assert!(assembly::assemble(bad).is_err());
    }
}

#[test]
fn assembly_diagnostics_point_to_the_offending_line() {
    let base = ".hvk 1 t6-pc\n.prototype 0 0 2 2\n.padding 5f\n.code\nRETURN 0 1 0\n.constants\n.hash none\n.children\n.end\n";
    for (text, line) in [
        (base.replace(".prototype 0 0 2 2", ".prototype 0"), 2),
        (
            base.replace(".prototype 0 0 2 2", ".prototype nope 0 2 2"),
            2,
        ),
        (base.replace(".padding 5f", ".padding zz"), 3),
        (base.replace("RETURN 0 1 0", "BOGUS 0 1 0"), 5),
        (base.replace("RETURN 0 1 0", "RETURN 0 1 512"), 5),
        (base.replace("RETURN 0 1 0", "JMP 0 @missing"), 5),
        (base.replace(".constants", ".constants\nnumber nope"), 7),
        (format!("{base}\n# comment\n.trailing\n"), 12),
    ] {
        let error = assembly::assemble(&text).unwrap_err().to_string();
        assert!(
            error.starts_with(&format!("assembly line {line}:")),
            "{error}"
        );
    }
}

#[test]
fn nesting_limit_diagnostic_points_to_the_unconsumed_prototype() {
    // Isolate diagnostic behavior from the separate small-stack hardening work.
    std::thread::Builder::new()
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            let prototype =
                ".prototype 0 0 0 2\n.padding auto\n.code\n.constants\n.hash none\n.children\n";
            let text = format!(
                ".hvk 1 t6-pc\n{}{}",
                prototype.repeat(bytecode::MAX_DEPTH + 1),
                ".end\n".repeat(bytecode::MAX_DEPTH + 1)
            );
            let error = assembly::assemble(&text).unwrap_err().to_string();
            let line = 2 + 6 * bytecode::MAX_DEPTH;
            assert_eq!(
                error,
                format!("assembly line {line}: prototype nesting limit exceeded")
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn oversized_disassembly_is_rejected_instead_of_emitting_unreadable_text() {
    let mut chunk = bytecode::read(&golden()).unwrap();
    chunk.main.code = vec![0x12020000; 500_001];
    assert!(bytecode::write(&chunk).is_ok());
    assert!(assembly::disassemble(&chunk).is_err());
    chunk.main.code.truncate(1);
    chunk.main.constants = vec![Constant::String(Some(vec![0; bytecode::MAX_BYTES / 2]))];
    assert!(bytecode::write(&chunk).is_ok());
    assert!(assembly::disassemble(&chunk).is_err());
    chunk.main.constants.clear();
    chunk.types = vec![TypeEntry {
        id: 4,
        name: vec![0; bytecode::MAX_BYTES / 2],
    }];
    chunk.main.code_padding = vec![b'_'; 1];
    assert!(bytecode::write(&chunk).is_ok());
    assert!(assembly::disassemble(&chunk).is_err());
}

#[test]
fn nested_alignment_and_type_table() {
    let mut child = bytecode::read(&golden()).unwrap().main;
    child.code_padding = vec![0x11, 0x22, 0x33];
    let chunk = Chunk {
        target: Default::default(),
        types: vec![TypeEntry {
            id: 4,
            name: b"STRING\0".to_vec(),
        }],
        main: Prototype {
            code_padding: vec![0x99, 0x88],
            children: vec![child],
            ..bytecode::read(&golden()).unwrap().main
        },
    };
    let bytes = bytecode::write(&chunk).unwrap();
    assert_eq!(bytecode::read(&bytes).unwrap(), chunk);
    assert_eq!(
        assembly::assemble(&assembly::disassemble(&chunk).unwrap()).unwrap(),
        chunk
    );
}

#[test]
fn differences_identify_nested_instructions_constants_and_hashes() {
    use bytecode::compare::first_difference;
    let original = bytecode::read(&golden()).unwrap();
    assert!(first_difference(&original, &original).is_none());
    let mut changed = original.clone();
    changed.main.code[0] ^= 1;
    let diff = first_difference(&original, &changed).unwrap();
    assert_eq!(diff.path, "main.code[0]");
    assert_eq!(diff.expected, "0x12020000");
    changed = original.clone();
    changed.main.hash = Some(123);
    assert_eq!(
        first_difference(&original, &changed).unwrap().path,
        "main.hash"
    );
    let mut parent = original.clone();
    parent.main.children.push(original.main.clone());
    changed = parent.clone();
    changed.main.children[0].code[0] ^= 1;
    assert_eq!(
        first_difference(&parent, &changed).unwrap().path,
        "main.children[0].code[0]"
    );
    parent.main.constants.push(Constant::Number(0));
    changed = parent.clone();
    changed.main.constants[0] = Constant::Number(0x80000000);
    assert_eq!(
        first_difference(&parent, &changed).unwrap().path,
        "main.constants[0]"
    );
}
