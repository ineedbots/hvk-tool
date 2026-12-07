//! T6's final opcode specialization and previous-result (R1) pass.
use crate::{
    Result,
    bytecode::{
        Constant, Prototype,
        opcode::{self as op, Instruction},
    },
};

pub fn specialize(p: &mut Prototype) -> Result<()> {
    for word in &mut p.code {
        let i = Instruction(*word);
        let replacement = match i.opcode() {
            op::GETTABLE => {
                let c = i.c() as usize;
                if c >= 256 && matches!(p.constants.get(c - 256), Some(Constant::String(_))) {
                    Some(Instruction::abc(op::GETFIELD, i.a(), i.b(), (c - 256) as u16)?.0)
                } else {
                    Some((i.0 & 0x1ffffff) | (u32::from(op::GETTABLE_S) << 25))
                }
            }
            op::SETTABLE | op::SETTABLE_BK => {
                let b = i.b() as usize
                    + if i.opcode() == op::SETTABLE_BK {
                        256
                    } else {
                        0
                    };
                if b >= 256 && matches!(p.constants.get(b - 256), Some(Constant::String(_))) {
                    Some(Instruction::abc(op::SETFIELD, i.a(), (b - 256) as u8, i.c())?.0)
                } else {
                    Some(
                        (i.0 & 0x1ffffff)
                            | ((if i.opcode() == op::SETTABLE_BK {
                                u32::from(op::SETTABLE_S_BK)
                            } else {
                                u32::from(op::SETTABLE_S)
                            }) << 25),
                    )
                }
            }
            op::CALL => Some((i.0 & 0x1ffffff) | (u32::from(op::CALL_I) << 25)),
            op::TAILCALL => Some((i.0 & 0x1ffffff) | (u32::from(op::TAILCALL_I) << 25)),
            _ => None,
        };
        if let Some(replacement) = replacement {
            *word = replacement;
        }
    }
    let mut leaders = vec![false; p.code.len()];
    for (pc, &word) in p.code.iter().enumerate() {
        let i = Instruction(word);
        if matches!(
            i.opcode(),
            op::TEST
                | op::EQ
                | op::EQ_BK
                | op::TFORLOOP
                | op::LT
                | op::LT_BK
                | op::LE
                | op::LE_BK
                | op::TESTSET
                | op::TEST_R1
        ) || (i.opcode() == op::LOADBOOL && i.c() != 0)
        {
            for index in [pc + 1, pc + 2] {
                if let Some(l) = leaders.get_mut(index) {
                    *l = true;
                }
            }
        } else if matches!(i.opcode(), op::JMP | op::FORPREP | op::FORLOOP) {
            if let Some(l) = leaders.get_mut(pc + 1) {
                *l = true;
            }
            let target = pc as i64 + 1 + i64::from(i.sbx());
            if target >= 0
                && let Some(l) = leaders.get_mut(target as usize)
            {
                *l = true;
            }
        }
    }
    for pc in 1..p.code.len() {
        if leaders[pc] {
            continue;
        }
        let mut prev = pc - 1;
        while prev > 0 && Instruction(p.code[prev]).opcode() == op::DATA {
            prev -= 1;
        }
        let previous = Instruction(p.code[prev]);
        let current = Instruction(p.code[pc]);
        if !matches!(
            previous.opcode(),
            op::GETFIELD
                | op::GETGLOBAL
                | op::MOVE
                | op::SELF
                | op::GETUPVAL
                | op::NEWTABLE
                | op::SETUPVAL_R1
                | op::GETFIELD_R1
                | op::NEWSTRUCT
        ) {
            continue;
        }
        let (op, register) = match current.opcode() {
            op::TAILCALL_I => (op::TAILCALL_I_R1, current.a()),
            op::CALL_I => (op::CALL_I_R1, current.a()),
            op::SETUPVAL => (op::SETUPVAL_R1, current.a()),
            op::TEST => (op::TEST_R1, current.a()),
            op::NOT => (op::NOT_R1, current.b()),
            op::GETFIELD => (op::GETFIELD_R1, current.b()),
            op::SETFIELD => (op::SETFIELD_R1, current.a()),
            _ => continue,
        };
        if previous.a() == register {
            p.code[pc] = (current.0 & 0x1ffffff) | (u32::from(op) << 25);
        }
    }
    for child in &mut p.children {
        specialize(child)?;
    }
    Ok(())
}
