//! Informational comments only; physical operands remain the assembly contract.
use crate::bytecode::{
    Constant, Prototype,
    opcode::{self as op, Instruction},
};

pub(crate) fn constant(value: &Constant) -> String {
    match value {
        Constant::String(Some(bytes)) => {
            let bytes = bytes.strip_suffix(&[0]).unwrap_or(bytes);
            let mut out = String::from("\"");
            for &b in bytes.iter().take(120) {
                match b {
                    b'"' => out.push_str("\\\""),
                    b'\\' => out.push_str("\\\\"),
                    b'\n' => out.push_str("\\n"),
                    b'\r' => out.push_str("\\r"),
                    b'\t' => out.push_str("\\t"),
                    32..=126 => out.push(char::from(b)),
                    _ => out.push_str(&format!("\\x{b:02x}")),
                }
            }
            out.push('"');
            if bytes.len() > 120 {
                out.push_str(" (truncated preview)");
            }
            out
        }
        Constant::Number(bits) => format!("{}", f32::from_bits(*bits)),
        other => format!("{other:?}"),
    }
}

fn k(p: &Prototype, index: u32) -> String {
    match p.constants.get(index as usize) {
        Some(value) => format!("K{index}={}", constant(value)),
        None => format!("K{index}=<out of bounds>"),
    }
}

fn rk(p: &Prototype, value: u16) -> String {
    if value & 256 != 0 {
        k(p, u32::from(value & 255))
    } else {
        format!("R{value}")
    }
}

pub(crate) fn instruction(p: &Prototype, i: Instruction, path: &str) -> String {
    let (a, b, c) = (i.a(), i.b(), i.c());
    let op = i.opcode();
    match op {
        _ if op::is_call(op) => format!(
            "call R{a}; arguments={}; results={}{}",
            if b == 0 {
                "open".into()
            } else {
                (b - 1).to_string()
            },
            if c == 0 {
                "open".into()
            } else {
                (c - 1).to_string()
            },
            if op::is_tail_call(op) {
                "; tail call"
            } else {
                ""
            }
        ),
        op::RETURN => format!(
            "return from R{a}; values={}",
            if b == 0 {
                "open".into()
            } else {
                (b - 1).to_string()
            }
        ),
        op::GETGLOBAL | op::LOADK | op::SETGLOBAL => format!("R{a}; {}", k(p, i.bx())),
        op::GETFIELD | op::GETFIELD_R1 => format!("R{a} <- R{b}[{}]", k(p, u32::from(c))),
        op::MOVE => format!("R{a} <- R{b}"),
        op::SELF | op::GETTABLE_S..=op::GETTABLE => format!("R{a}; R{b}[{}]", rk(p, c)),
        op::SETFIELD | op::SETFIELD_R1 => format!("R{a}[{}] <- {}", k(p, u32::from(b)), rk(p, c)),
        op::SETTABLE_S..=op::SETTABLE_BK
        | op::EQ..=op::EQ_BK
        | op::ADD..=op::POW_BK
        | op::LT..=op::LE_BK => {
            let bk = if op::is_bk(op) { 256 } else { 0 };
            format!("A={a}; B={}; C={}", rk(p, u16::from(b) | bk), rk(p, c))
        }
        op::GETUPVAL..=op::SETUPVAL | op::SETUPVAL_R1 => format!("R{a}; upvalue U{b}"),
        op::UNM..=op::LEN | op::NOT_R1 => format!("R{a} <- unary operation on R{b}"),
        op::CONCAT => format!("R{a} <- concatenate R{b} through R{c}"),
        op::CLOSE => format!("close captured locals from R{a}"),
        op::VARARG => format!(
            "varargs into R{a}; values={}",
            if b == 0 {
                "open".into()
            } else {
                (b - 1).to_string()
            }
        ),
        op::CLOSURE => format!(
            "R{a} <- {path}.{}{}",
            i.bx(),
            if i.bx() as usize >= p.children.len() {
                " <out of bounds>"
            } else {
                ""
            }
        ),
        op::DATA => match a {
            1 => format!("DATA local capture R{} (when following CLOSURE)", i.bx()),
            2 => format!("DATA upvalue capture U{} (when following CLOSURE)", i.bx()),
            _ => "DATA payload; not a standalone VM operation".into(),
        },
        _ => String::new(),
    }
}

/// Adapt informational comments without changing physical assembly operands.
pub(crate) fn instruction_for_target(
    p: &Prototype,
    i: Instruction,
    path: &str,
    target: crate::bytecode::Target,
) -> String {
    if target.generation() == crate::bytecode::Generation::T7 && op::t7::is_bitwise(i.opcode()) {
        let b = u16::from(i.b())
            | if op::is_bk_for_target(i.opcode(), target) {
                256
            } else {
                0
            };
        return format!(
            "R{} <- {} {} {}",
            i.a(),
            rk(p, b),
            ["<<", ">>", "&", "|"][((i.opcode() - op::t7::SHIFT_LEFT) as usize) / 2],
            rk(p, i.c())
        );
    }
    match op::common_opcode(i.opcode(), target) {
        Some(common) => instruction(
            p,
            Instruction((i.0 & 0x1ffffff) | (u32::from(common) << 25)),
            path,
        ),
        None => String::new(),
    }
}
