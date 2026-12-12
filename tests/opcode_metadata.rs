use clap::ValueEnum;
use hvk_tool::{
    bytecode::{
        Target,
        opcode::{self, Instruction as Raw, Mode},
    },
    decompiler::instruction::{Instruction, Op},
};

#[test]
fn physical_opcode_abi_and_normalization_remain_fixed() {
    // Pinned physical order and semantic IDs, independent of the metadata helpers.
    let names = "GETFIELD TEST CALL_I CALL_C EQ EQ_BK GETGLOBAL MOVE SELF RETURN
        GETTABLE_S GETTABLE_N GETTABLE LOADBOOL TFORLOOP SETFIELD SETTABLE_S
        SETTABLE_S_BK SETTABLE_N SETTABLE_N_BK SETTABLE SETTABLE_BK TAILCALL_I
        TAILCALL_C TAILCALL_M LOADK LOADNIL SETGLOBAL JMP CALL_M CALL
        INTRINSIC_INDEX INTRINSIC_NEWINDEX INTRINSIC_SELF INTRINSIC_INDEX_LITERAL
        INTRINSIC_NEWINDEX_LITERAL INTRINSIC_SELF_LITERAL TAILCALL GETUPVAL SETUPVAL
        ADD ADD_BK SUB SUB_BK MUL MUL_BK DIV DIV_BK MOD MOD_BK POW POW_BK NEWTABLE
        UNM NOT LEN LT LT_BK LE LE_BK CONCAT TESTSET FORPREP FORLOOP SETLIST CLOSE
        CLOSURE VARARG TAILCALL_I_R1 CALL_I_R1 SETUPVAL_R1 TEST_R1 NOT_R1 GETFIELD_R1
        SETFIELD_R1 NEWSTRUCT DATA";
    assert_eq!(
        opcode::NAMES.as_slice(),
        names.split_whitespace().collect::<Vec<_>>()
    );
    let semantic_ids = [
        0, 1, 30, 30, 4, 4, 6, 7, 8, 9, 12, 12, 12, 13, 14, 15, 20, 20, 20, 20, 20, 20, 37, 37, 37,
        25, 26, 27, 28, 30, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 40, 42, 42, 44, 44, 46, 46,
        48, 48, 50, 50, 52, 53, 54, 55, 56, 56, 58, 58, 60, 61, 62, 63, 64, 65, 66, 67, 37, 30, 39,
        1, 54, 0, 15, 75, 76,
    ];
    for raw_op in 0..=127 {
        let raw = Raw::abc(raw_op, 7, 255, 511).unwrap().0;
        let expected_bk = [5, 17, 19, 21, 41, 43, 45, 47, 49, 51, 57, 59].contains(&raw_op);
        assert_eq!(opcode::is_bk(raw_op), expected_bk, "opcode {raw_op}");
        let expected_mode = if [6, 25, 27, 66, 76].contains(&raw_op) {
            Mode::Abx
        } else if [28, 62, 63].contains(&raw_op) {
            Mode::Asbx
        } else {
            Mode::Abc
        };
        assert_eq!(opcode::mode(raw_op), expected_mode);
        if raw_op >= 77 {
            assert!(Instruction::decode(raw).is_err());
            assert!(!opcode::is_call(raw_op));
            assert!(!opcode::is_tail_call(raw_op));
            continue;
        }
        let decoded = Instruction::decode(raw).unwrap();
        assert_eq!(decoded.op as u8, semantic_ids[raw_op as usize]);
        assert_eq!(decoded.raw, raw);
        assert_eq!(decoded.raw_opcode, raw_op);
        assert_eq!(decoded.a, 7);
        assert_eq!(decoded.b, if expected_bk { 511 } else { 255 });
        assert_eq!(decoded.c, 511);
        assert_eq!(
            opcode::is_call(raw_op),
            matches!(decoded.op, Op::Call | Op::TailCall)
        );
        assert_eq!(opcode::is_tail_call(raw_op), decoded.op == Op::TailCall);
    }
}

#[test]
fn canonical_targets_keep_their_names_headers_and_widths() {
    let expected = [
        (Target::Pc, "t6-pc", false, 4),
        (Target::Xbox360, "t6-xbox360", true, 4),
        (Target::Ps4, "t6-ps4", false, 8),
        (Target::Ps3, "t6-ps3", true, 4),
        (Target::WiiU, "t6-wiiu", true, 4),
        (Target::Pc64, "t6-pc64", false, 8),
        (Target::Ps5, "t6-ps5", false, 8),
        (Target::T7Pc, "t7-pc", false, 8),
        (Target::T7Ps4, "t7-ps4", false, 8),
        (Target::T7Ps4Hash2, "t7-ps4-hash2", false, 8),
        (Target::T8Ps4, "t8-ps4", false, 8),
        (Target::T8Pc, "t8-pc", false, 8),
    ];
    assert_eq!(Target::value_variants().len(), expected.len());
    for (target, name, big_endian, width) in expected {
        assert!(Target::value_variants().contains(&target));
        assert_eq!(target.name(), name);
        assert_eq!(target.to_possible_value().unwrap().get_name(), name);
        assert_eq!(Target::parse(name).unwrap(), target);
        assert_eq!(target.is_big_endian(), big_endian);
        assert_eq!(target.size_width(), width);
        assert_eq!(target.header()[6], u8::from(!big_endian));
        assert_eq!(target.header()[8], width as u8);
    }
    for invalid in ["pc", "t6-PC", "T6-PC", "t6-xenon", "t6-pc ", "", "t7-PC"] {
        assert!(Target::parse(invalid).is_err(), "{invalid}");
    }
}
