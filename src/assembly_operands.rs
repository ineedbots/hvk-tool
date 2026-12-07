//! Operand roles for the shared T6 instruction set.
use crate::{
    Error, Result,
    bytecode::{
        Constant, Prototype,
        opcode::{self as op, Instruction, NAMES},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Register,
    Constant,
    Rk,
    Upvalue,
    Prototype,
    Scalar,
}

pub(crate) fn role(op: u8, field: usize) -> Role {
    use Role::*;
    match field {
        0 => {
            if matches!(
                op,
                op::EQ | op::EQ_BK | op::JMP | op::LT..=op::LE_BK | op::DATA
            ) {
                Scalar
            } else {
                Register
            }
        }
        1 => match op {
            op::GETGLOBAL | op::SETFIELD | op::LOADK | op::SETGLOBAL | op::SETFIELD_R1 => Constant,
            op::CLOSURE => Prototype,
            op::GETUPVAL | op::SETUPVAL | op::SETUPVAL_R1 => Upvalue,
            op::EQ
            | op::EQ_BK
            | op::SETTABLE_S..=op::SETTABLE_BK
            | op::ADD..=op::POW_BK
            | op::LT..=op::LE_BK => Rk,
            op::GETFIELD
            | op::MOVE
            | op::SELF
            | op::GETTABLE_S..=op::GETTABLE
            | op::LOADNIL
            | op::UNM..=op::LEN
            | op::TESTSET
            | op::NOT_R1
            | op::GETFIELD_R1 => Register,
            _ => Scalar,
        },
        _ => match op {
            op::GETFIELD | op::GETFIELD_R1 => Constant,
            op::EQ
            | op::EQ_BK
            | op::SELF
            | op::GETTABLE_S..=op::GETTABLE
            | op::SETFIELD..=op::SETTABLE_BK
            | op::ADD..=op::POW_BK
            | op::LT..=op::LE_BK
            | op::SETFIELD_R1 => Rk,
            _ => Scalar,
        },
    }
}

pub(crate) use op::is_bk as bk;

pub(crate) fn symbolic(op: u8, field: usize, value: u32) -> String {
    use Role::*;
    let prefix = match role(op, field) {
        Register => "R",
        Constant => "K",
        Upvalue => "U",
        Prototype => "P",
        Rk => {
            if (field == 1 && bk(op)) || (field == 2 && value & 256 != 0) {
                "K"
            } else {
                "R"
            }
        }
        Scalar => "",
    };
    let value = if role(op, field) == Rk {
        value & 255
    } else {
        value
    };
    format!("{prefix}{value}")
}

/// Symbolic B chooses the variant; physical numeric B preserves the mnemonic.
pub(crate) fn select_b(op: u8, token: &str) -> u8 {
    if role(op, 1) != Role::Rk {
        return op;
    }
    if token.starts_with('K') {
        if bk(op) { op } else { op + 1 }
    } else if token.starts_with('R') && bk(op) {
        op - 1
    } else {
        op
    }
}

pub(crate) fn operand(
    op: u8,
    field: usize,
    token: &str,
    refs: &mut Vec<(Role, u32)>,
) -> Result<u32> {
    let Some(prefix) = token
        .as_bytes()
        .first()
        .copied()
        .filter(|c| b"RKUP".contains(c))
    else {
        return super::assembly::num(token);
    };
    let index: u32 = token[1..]
        .parse()
        .map_err(|_| Error::new(format!("invalid symbolic operand {token}")))?;
    let expected = role(op, field);
    use Role::*;
    let actual = match prefix {
        b'R' => Register,
        b'K' => Constant,
        b'U' => Upvalue,
        _ => Prototype,
    };
    if expected != actual && !(expected == Rk && matches!(actual, Register | Constant)) {
        return Err(Error::new(format!(
            "{token} is not valid for {} operand {}",
            NAMES[op as usize],
            ["A", "B/Bx", "C"][field]
        )));
    }
    refs.push((actual, index));
    if expected == Rk {
        if index > 255 {
            return Err(Error::new("RK index exceeds 255"));
        }
        if actual == Constant && field == 2 {
            return Ok(index | 256);
        }
    }
    Ok(index)
}

pub(crate) fn reference(p: &Prototype, role: Role, index: u32) -> Result<()> {
    let (name, len) = match role {
        Role::Register => ("register", p.max_stack as usize),
        Role::Constant => ("constant", p.constants.len()),
        Role::Upvalue => ("upvalue", p.upvalues as usize),
        Role::Prototype => ("child prototype", p.children.len()),
        _ => return Ok(()),
    };
    if index as usize >= len {
        return Err(Error::new(format!(
            "{name} index {index} out of bounds (count {len})"
        )));
    }
    Ok(())
}

/// Bounds and register spans, not a proof of complete VM execution safety.
pub(crate) fn validate(p: &Prototype, path: &str) -> Result<()> {
    for (pc, &word) in p.code.iter().enumerate() {
        let i = Instruction(word);
        let op = i.opcode();
        let check = || -> Result<()> {
            if op as usize >= NAMES.len() {
                return Err(Error::new("unknown opcode"));
            }
            for (field, value) in [
                (0, u32::from(i.a())),
                (
                    1,
                    if matches!(
                        op,
                        op::GETGLOBAL | op::LOADK | op::SETGLOBAL | op::CLOSURE | op::DATA
                    ) {
                        i.bx()
                    } else {
                        u32::from(i.b())
                    },
                ),
                (2, u32::from(i.c())),
            ] {
                let r = role(op, field);
                if r == Role::Rk {
                    let is_k = if field == 1 { bk(op) } else { value & 256 != 0 };
                    reference(
                        p,
                        if is_k { Role::Constant } else { Role::Register },
                        value & 255,
                    )?;
                } else {
                    reference(p, r, value)?;
                }
            }
            if matches!(op, op::JMP | op::FORPREP | op::FORLOOP) {
                let target = pc as i64 + 1 + i64::from(i.sbx());
                if target < 0 || target >= p.code.len() as i64 {
                    return Err(Error::new("jump target outside function"));
                }
                if Instruction(p.code[target as usize]).opcode() == op::DATA {
                    return Err(Error::new("jump targets DATA payload"));
                }
            }
            let a = u32::from(i.a());
            let b = u32::from(i.b());
            let c = u32::from(i.c());
            let last = match op {
                op::SELF => Some(a + 1),
                op::RETURN | op::VARARG if b > 1 => Some(a + b - 2),
                op::TFORLOOP => Some(a + 2 + c),
                op::LOADNIL => {
                    if b < a {
                        return Err(Error::new("reversed LOADNIL range"));
                    }
                    Some(b)
                }
                op::CONCAT => {
                    if b > c {
                        return Err(Error::new("reversed CONCAT range"));
                    }
                    reference(p, Role::Register, b)?;
                    Some(c)
                }
                op::FORPREP | op::FORLOOP => Some(a + 3),
                op::SETLIST if b > 0 => Some(a + b),
                _ => None,
            };
            if let Some(last) = last {
                reference(p, Role::Register, last)?;
            }
            if op::is_call(op) {
                if b > 0 {
                    reference(p, Role::Register, a + b - 1)?;
                }
                if !op::is_tail_call(op) && c > 1 {
                    reference(p, Role::Register, a + c - 2)?;
                }
            }
            if matches!(
                op,
                op::GETFIELD
                    | op::GETGLOBAL
                    | op::SETFIELD
                    | op::SETGLOBAL
                    | op::GETFIELD_R1
                    | op::SETFIELD_R1
            ) {
                let index = match op {
                    op::GETGLOBAL | op::SETGLOBAL => i.bx(),
                    op::SETFIELD | op::SETFIELD_R1 => b,
                    _ => c,
                };
                if !matches!(
                    p.constants.get(index as usize),
                    Some(Constant::String(Some(_)))
                ) {
                    return Err(Error::new("field/global name must be a string constant"));
                }
            }
            if op == op::CLOSURE {
                let child = &p.children[i.bx() as usize];
                for n in 0..child.upvalues as usize {
                    let capture = p
                        .code
                        .get(pc + 1 + n)
                        .copied()
                        .map(Instruction)
                        .ok_or_else(|| Error::new("missing closure capture DATA"))?;
                    if capture.opcode() != op::DATA || !matches!(capture.a(), 1 | 2) {
                        return Err(Error::new("invalid closure capture DATA"));
                    }
                    reference(
                        p,
                        if capture.a() == 1 {
                            Role::Register
                        } else {
                            Role::Upvalue
                        },
                        capture.bx(),
                    )?;
                }
            }
            Ok(())
        };
        check().map_err(|e| Error::new(format!("{path} instruction {pc}: {e}")))?;
    }
    for (n, child) in p.children.iter().enumerate() {
        validate(child, &format!("{path}.{n}"))?;
    }
    Ok(())
}
