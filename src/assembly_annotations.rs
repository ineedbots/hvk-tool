//! Informational comments only; physical operands remain the assembly contract.
use crate::bytecode::{Constant, Prototype, opcode::Instruction};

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
        2 | 3 | 22..=24 | 29 | 30 | 37 | 68 | 69 => format!(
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
            if matches!(op, 22..=24 | 37 | 68) {
                "; tail call"
            } else {
                ""
            }
        ),
        9 => format!(
            "return from R{a}; values={}",
            if b == 0 {
                "open".into()
            } else {
                (b - 1).to_string()
            }
        ),
        6 | 25 | 27 => format!("R{a}; {}", k(p, i.bx())),
        0 | 73 => format!("R{a} <- R{b}[{}]", k(p, u32::from(c))),
        7 => format!("R{a} <- R{b}"),
        8 | 10..=12 => format!("R{a}; R{b}[{}]", rk(p, c)),
        15 | 74 => format!("R{a}[{}] <- {}", k(p, u32::from(b)), rk(p, c)),
        16..=21 | 4..=5 | 40..=51 | 56..=59 => {
            let bk = if matches!(op, 5 | 17 | 19 | 21 | 41 | 43 | 45 | 47 | 49 | 51 | 57 | 59) {
                256
            } else {
                0
            };
            format!("A={a}; B={}; C={}", rk(p, u16::from(b) | bk), rk(p, c))
        }
        38..=39 | 70 => format!("R{a}; upvalue U{b}"),
        53..=55 | 72 => format!("R{a} <- unary operation on R{b}"),
        60 => format!("R{a} <- concatenate R{b} through R{c}"),
        65 => format!("close captured locals from R{a}"),
        67 => format!(
            "varargs into R{a}; values={}",
            if b == 0 {
                "open".into()
            } else {
                (b - 1).to_string()
            }
        ),
        66 => format!(
            "R{a} <- {path}.{}{}",
            i.bx(),
            if i.bx() as usize >= p.children.len() {
                " <out of bounds>"
            } else {
                ""
            }
        ),
        76 => match a {
            1 => format!("DATA local capture R{} (when following CLOSURE)", i.bx()),
            2 => format!("DATA upvalue capture U{} (when following CLOSURE)", i.bx()),
            _ => "DATA payload; not a standalone VM operation".into(),
        },
        _ => String::new(),
    }
}
