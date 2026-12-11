use hvk_tool::{
    assembly,
    bytecode::{self, Target, opcode::Instruction as Raw},
    decompiler::{
        self,
        instruction::{Instruction, Op},
    },
};

fn source(code: &str, constants: &str) -> String {
    format!(
        ".hvk 1 t7-pc\n.prototype 0 0 2 4\n.padding auto\n.code\n{code}\n.constants\n{constants}\n.hash none\n.children\n.end\n"
    )
}

#[test]
fn bitwise_rk_fields_and_def_use_are_target_specific() {
    for (base, name, semantic) in [
        (60, "SHIFT_LEFT", Op::ShiftLeft),
        (62, "SHIFT_RIGHT", Op::ShiftRight),
        (64, "BITWISE_AND", Op::BitwiseAnd),
        (66, "BITWISE_OR", Op::BitwiseOr),
    ] {
        for constant_b in [false, true] {
            for constant_c in [false, true] {
                let b = if constant_b { "K0" } else { "R0" };
                let c = if constant_c { "K1" } else { "R1" };
                let text = source(
                    &format!("LOADK R0 K0\nLOADK R1 K1\n{name} R2 {b} {c}\nRETURN R2 2 0"),
                    "number 0x3f800000\nnumber 0x40000000",
                );
                let chunk = assembly::assemble_checked(&text).unwrap();
                let raw = chunk.main.code[2];
                let decoded = Instruction::decode_for_target(raw, Target::T7Pc).unwrap();
                assert_eq!(decoded.raw, raw);
                assert_eq!(decoded.raw_opcode, base + u8::from(constant_b));
                assert_eq!(decoded.op, semantic);
                assert_eq!(decoded.a, 2);
                assert_eq!(decoded.b, if constant_b { 256 } else { 0 });
                assert_eq!(decoded.c, if constant_c { 257 } else { 1 });
                let facts = decompiler::analyze(&chunk).unwrap();
                let mut expected_reads = Vec::new();
                if !constant_b {
                    expected_reads.push(0);
                }
                if !constant_c {
                    expected_reads.push(1);
                }
                assert_eq!(facts.reads[2], expected_reads);
                assert_eq!(facts.writes[2], [2]);
                assert_eq!(facts.successors[2], [3]);
                assert_eq!(facts.use_count(0, 0), usize::from(!constant_b));
                assert_eq!(facts.use_count(1, 1), usize::from(!constant_c));
                assert_eq!(facts.use_count(2, 2), 1);
                let editable = assembly::disassemble_editable(&chunk).unwrap();
                let restored = assembly::assemble_checked(&editable).unwrap();
                assert_eq!(
                    bytecode::write(&restored).unwrap(),
                    bytecode::write(&chunk).unwrap()
                );
            }
        }
    }
    let raw = Raw::abc(60, 2, 0, 1).unwrap().0;
    assert_eq!(Instruction::decode(raw).unwrap().op, Op::Concat);
    assert_eq!(
        Instruction::decode_for_target(raw, Target::T7Pc)
            .unwrap()
            .op,
        Op::ShiftLeft
    );
}

#[test]
fn field_cache_words_and_memory_global_alias_keep_physical_bits() {
    let text = source(
        "GETGLOBAL R0 K0\nGETFIELD_MM R1 R0 K1\nDATA 0 0\nDATA 0 0\nGETTABLE_S R2 R0 K1\nDATA 0 0\nDATA 0 0\nGETGLOBAL_MEM R3 K0\nRETURN R0 1 0",
        "string 456e67696e6500\nstring 7800",
    );
    let chunk = assembly::assemble_checked(&text).unwrap();
    let facts = decompiler::analyze(&chunk).unwrap();
    assert_eq!(facts.code[1].op, Op::GetField);
    assert_eq!(facts.code[1].raw_opcode, 96);
    assert_eq!(facts.code[7].op, Op::GetGlobal);
    assert_eq!(facts.code[7].raw_opcode, 99);
    assert_eq!(facts.code[1].raw, chunk.main.code[1]);
    assert_eq!(facts.next(1), 4);
    assert_eq!(facts.next(4), 7);
    assert_eq!(facts.successors[1], [4]);
    for pc in [2, 3, 5, 6] {
        assert!(facts.successors[pc].is_empty());
        assert!(!facts.reachable[pc]);
    }
    let editable = assembly::disassemble_editable(&chunk).unwrap();
    assert!(editable.contains("GETFIELD_MM R1 R0 K1"));
    assert!(editable.contains("GETGLOBAL_MEM R3 K0"));
    assert_eq!(assembly::assemble_checked(&editable).unwrap(), chunk);
}

#[test]
fn closure_capture_payloads_validate_registers_and_parent_upvalues() {
    let text = ".hvk 1 t7-pc\n.prototype 1 0 2 4\n.padding auto\n.code\nCLOSURE R1 P0\nDATA 1 0\nDATA 2 0\nRETURN R1 2 0\n.constants\n.hash none\n.children\n.prototype 2 0 0 2\n.padding auto\n.code\nGETUPVAL R0 U0 0\nGETUPVAL R1 U1 0\nRETURN R0 1 0\n.constants\n.hash none\n.children\n.end\n.end\n";
    let chunk = assembly::assemble_checked(text).unwrap();
    let facts = decompiler::analyze(&chunk).unwrap();
    assert_eq!(facts.code[0].op, Op::Closure);
    assert_eq!(facts.reads[0], [0]);
    assert_eq!(facts.writes[0], [1]);
    assert_eq!(facts.next(0), 3);
    assert_eq!(facts.successors[0], [3]);
    assert_eq!(facts.children.len(), 1);
    for (old, new, error) in [
        ("DATA 1 0", "DATA 0 0", "invalid closure capture"),
        ("DATA 1 0", "DATA 1 4", "register index 4"),
        ("DATA 2 0", "DATA 2 1", "upvalue index 1"),
        ("DATA 2 0\n", "", "missing inline DATA"),
        ("RETURN R1", "DATA 0 0\nRETURN R1", "unowned DATA"),
    ] {
        let raw = assembly::assemble(&text.replacen(old, new, 1)).unwrap();
        assert!(
            decompiler::analyze(&raw)
                .unwrap_err()
                .message
                .contains(error),
            "{error}"
        );
    }
}

#[test]
fn malformed_payloads_edges_and_disabled_opcodes_are_rejected() {
    let constants = "string 7800\nnumber 0x3f800000";
    for (code, error) in [
        ("DATA 0 0\nRETURN 0 1 0", "unowned DATA"),
        ("GETFIELD 0 0 0\nRETURN 0 1 0", "missing inline DATA"),
        ("GETFIELD 0 0 0\nDATA 0 0", "missing inline DATA"),
        (
            "LOADBOOL 0 1 1\nGETFIELD 0 0 0\nDATA 0 0\nDATA 0 0\nRETURN 0 1 0",
            "execution edge outside code or into DATA",
        ),
        (
            "JMP 0 1\nGETFIELD 0 0 0\nDATA 0 0\nDATA 0 0\nRETURN 0 1 0",
            "jump targets DATA",
        ),
        ("SHIFT_LEFT 0 4 0\nRETURN 0 1 0", "register index 4"),
        ("SHIFT_LEFT_BK 0 2 0\nRETURN 0 1 0", "constant index 2"),
        ("BITWISE_OR 0 0 258\nRETURN 0 1 0", "constant index 2"),
        (
            "GETFIELD_MM 0 0 256\nDATA 0 0\nDATA 0 0\nRETURN 0 1 0",
            "field constant index exceeds 8 bits",
        ),
        ("SETLIST 0 1 0\nRETURN 0 1 0", "missing inline DATA"),
    ] {
        let text = source(code, constants);
        let raw = assembly::assemble(&text).unwrap();
        let result = decompiler::analyze(&raw).unwrap_err().message;
        assert!(result.contains(error), "{code}: {result}");
        assert!(assembly::assemble_checked(&text).is_err());
        assert!(assembly::disassemble_editable(&raw).is_err());
        assert_eq!(
            assembly::assemble(&assembly::disassemble(&raw).unwrap()).unwrap(),
            raw
        );
    }
    for op in [
        31, 32, 33, 34, 35, 36, 83, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 97, 98, 100, 101,
        102, 103, 127,
    ] {
        let raw = Raw::abc(op, 0, 0, 0).unwrap().0;
        assert!(
            Instruction::decode_for_target(raw, Target::T7Pc).is_err(),
            "{op}"
        );
        let text = source(&format!(".word 0x{raw:08x}\nRETURN 0 1 0"), "");
        assert!(assembly::assemble_checked(&text).is_err(), "{op}");
        assert!(assembly::assemble(&text).is_ok(), "{op}");
    }
}

#[test]
fn shifted_loop_and_extended_setlist_data_have_valid_edges() {
    let text = source(
        "FORPREP R0 @loop\nbody: SETLIST R0 1 0\nDATA 0 512\nloop: FORLOOP R0 @body\nRETURN R0 1 0",
        "",
    );
    let chunk = assembly::assemble_checked(&text).unwrap();
    let facts = decompiler::analyze(&chunk).unwrap();
    assert_eq!(facts.code[0].op, Op::ForPrep);
    assert_eq!(facts.code[0].raw_opcode, 70);
    assert_eq!(facts.code[3].op, Op::ForLoop);
    assert_eq!(facts.code[3].raw_opcode, 71);
    assert_eq!(facts.jump_target(0), Some(3));
    assert_eq!(facts.successors[3], [1, 4]);
    assert_eq!(facts.next(1), 3);
    assert!(facts.successors[2].is_empty());
    assert_eq!(
        assembly::assemble_checked(&assembly::disassemble_editable(&chunk).unwrap()).unwrap(),
        chunk
    );
}
