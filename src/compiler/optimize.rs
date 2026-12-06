//! T6's final opcode specialization and previous-result (R1) pass.
use crate::{
    Result,
    bytecode::{Constant, Prototype, opcode::Instruction},
};

pub fn specialize(p: &mut Prototype) -> Result<()> {
    for word in &mut p.code {
        let i = Instruction(*word);
        let replacement = match i.opcode() {
            12 => {
                let c = i.c() as usize;
                if c >= 256 && matches!(p.constants.get(c - 256), Some(Constant::String(_))) {
                    Some(Instruction::abc(0, i.a(), i.b(), (c - 256) as u16)?.0)
                } else {
                    Some((i.0 & 0x1ffffff) | (10 << 25))
                }
            }
            20 | 21 => {
                let b = i.b() as usize + if i.opcode() == 21 { 256 } else { 0 };
                if b >= 256 && matches!(p.constants.get(b - 256), Some(Constant::String(_))) {
                    Some(Instruction::abc(15, i.a(), (b - 256) as u8, i.c())?.0)
                } else {
                    Some((i.0 & 0x1ffffff) | ((if i.opcode() == 21 { 17 } else { 16 }) << 25))
                }
            }
            30 => Some((i.0 & 0x1ffffff) | (2 << 25)),
            37 => Some((i.0 & 0x1ffffff) | (22 << 25)),
            _ => None,
        };
        if let Some(replacement) = replacement {
            *word = replacement;
        }
    }
    let mut leaders = vec![false; p.code.len()];
    for (pc, &word) in p.code.iter().enumerate() {
        let i = Instruction(word);
        if matches!(i.opcode(), 1 | 4 | 5 | 14 | 56 | 57 | 58 | 59 | 61 | 71)
            || (i.opcode() == 13 && i.c() != 0)
        {
            for index in [pc + 1, pc + 2] {
                if let Some(l) = leaders.get_mut(index) {
                    *l = true;
                }
            }
        } else if matches!(i.opcode(), 28 | 62 | 63) {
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
        while prev > 0 && Instruction(p.code[prev]).opcode() == 76 {
            prev -= 1;
        }
        let previous = Instruction(p.code[prev]);
        let current = Instruction(p.code[pc]);
        if !matches!(previous.opcode(), 0 | 6 | 7 | 8 | 38 | 52 | 70 | 73 | 75) {
            continue;
        }
        let (op, register) = match current.opcode() {
            22 => (68, current.a()),
            2 => (69, current.a()),
            39 => (70, current.a()),
            1 => (71, current.a()),
            54 => (72, current.b()),
            0 => (73, current.b()),
            15 => (74, current.a()),
            _ => continue,
        };
        if previous.a() == register {
            p.code[pc] = (current.0 & 0x1ffffff) | (op << 25);
        }
    }
    for child in &mut p.children {
        specialize(child)?;
    }
    Ok(())
}
