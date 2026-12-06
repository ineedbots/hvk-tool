//! Operand roles for the configured T6 PC instruction set.
use crate::{
    Error, Result,
    bytecode::{
        Constant, Prototype,
        opcode::{Instruction, NAMES},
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
            if matches!(op, 4 | 5 | 28 | 56..=59 | 76) {
                Scalar
            } else {
                Register
            }
        }
        1 => match op {
            6 | 15 | 25 | 27 | 74 => Constant,
            66 => Prototype,
            38 | 39 | 70 => Upvalue,
            4 | 5 | 16..=21 | 40..=51 | 56..=59 => Rk,
            0 | 7 | 8 | 10..=12 | 26 | 53..=55 | 61 | 72 | 73 => Register,
            _ => Scalar,
        },
        _ => match op {
            0 | 73 => Constant,
            4 | 5 | 8 | 10..=12 | 15..=21 | 40..=51 | 56..=59 | 74 => Rk,
            _ => Scalar,
        },
    }
}

pub(crate) fn bk(op: u8) -> bool {
    matches!(op, 5 | 17 | 19 | 21 | 41 | 43 | 45 | 47 | 49 | 51 | 57 | 59)
}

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
                    if matches!(op, 6 | 25 | 27 | 66 | 76) {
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
            if matches!(op, 28 | 62 | 63) {
                let target = pc as i64 + 1 + i64::from(i.sbx());
                if target < 0 || target >= p.code.len() as i64 {
                    return Err(Error::new("jump target outside function"));
                }
                if Instruction(p.code[target as usize]).opcode() == 76 {
                    return Err(Error::new("jump targets DATA payload"));
                }
            }
            let a = u32::from(i.a());
            let b = u32::from(i.b());
            let c = u32::from(i.c());
            let last = match op {
                8 => Some(a + 1),
                9 | 67 if b > 1 => Some(a + b - 2),
                14 => Some(a + 2 + c),
                26 => {
                    if b < a {
                        return Err(Error::new("reversed LOADNIL range"));
                    }
                    Some(b)
                }
                60 => {
                    if b > c {
                        return Err(Error::new("reversed CONCAT range"));
                    }
                    reference(p, Role::Register, b)?;
                    Some(c)
                }
                62 | 63 => Some(a + 3),
                64 if b > 0 => Some(a + b),
                _ => None,
            };
            if let Some(last) = last {
                reference(p, Role::Register, last)?;
            }
            if matches!(op, 2 | 3 | 22..=24 | 29 | 30 | 37 | 68 | 69) {
                if b > 0 {
                    reference(p, Role::Register, a + b - 1)?;
                }
                if !matches!(op, 22..=24 | 37 | 68) && c > 1 {
                    reference(p, Role::Register, a + c - 2)?;
                }
            }
            if matches!(op, 0 | 6 | 15 | 27 | 73 | 74) {
                let index = match op {
                    6 | 27 => i.bx(),
                    15 | 74 => b,
                    _ => c,
                };
                if !matches!(
                    p.constants.get(index as usize),
                    Some(Constant::String(Some(_)))
                ) {
                    return Err(Error::new("field/global name must be a string constant"));
                }
            }
            if op == 66 {
                let child = &p.children[i.bx() as usize];
                for n in 0..child.upvalues as usize {
                    let capture = p
                        .code
                        .get(pc + 1 + n)
                        .copied()
                        .map(Instruction)
                        .ok_or_else(|| Error::new("missing closure capture DATA"))?;
                    if capture.opcode() != 76 || !matches!(capture.a(), 1 | 2) {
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
