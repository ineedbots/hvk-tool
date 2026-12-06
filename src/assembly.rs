//! Experimental lossless assembly v1. Numeric operands are physical bit fields.
use crate::bytecode::opcode::{Instruction, Mode, NAMES, mode};
use crate::bytecode::{self, Chunk, Constant, MAX_BYTES, MAX_DEPTH, Prototype, TypeEntry};
use crate::{Error, Result};
use std::collections::HashMap;
use std::fmt::Write;

fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".into();
    }
    bytes.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>> {
    if s == "-" {
        return Ok(Vec::new());
    }
    if !s.is_ascii() || !s.len().is_multiple_of(2) {
        return Err(Error::new("expected even-length hexadecimal bytes or -"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&s[i..i + 2], 16)
                .map_err(|_| Error::new("invalid hexadecimal bytes"))
        })
        .collect()
}

fn num(s: &str) -> Result<u32> {
    let n = if let Some(s) = s.strip_prefix("0x") {
        u32::from_str_radix(s, 16)
    } else {
        s.parse()
    };
    n.map_err(|_| Error::new(format!("invalid unsigned 32-bit number {s}")))
}
fn byte(s: &str) -> Result<u8> {
    num(s)?
        .try_into()
        .map_err(|_| Error::new("operand exceeds 8 bits"))
}

pub fn disassemble(chunk: &Chunk) -> Result<String> {
    bytecode::write(chunk)?;
    let mut text = String::from(
        ".hvk 1 t6-pc\n# Constants and operands preserve serialized bits; B is the physical 8-bit field.\n",
    );
    for t in &chunk.types {
        writeln!(text, ".type {} {}", t.id, hex(&t.name)).unwrap();
    }
    print_proto(&chunk.main, &mut text);
    Ok(text)
}

fn print_proto(p: &Prototype, text: &mut String) {
    writeln!(
        text,
        ".prototype {} {} {} {}",
        p.upvalues, p.parameters, p.vararg, p.max_stack
    )
    .unwrap();
    writeln!(text, ".padding {}", hex(&p.code_padding)).unwrap();
    writeln!(text, ".code").unwrap();
    for (pc, &raw) in p.code.iter().enumerate() {
        let i = Instruction(raw);
        write!(text, "L{pc}: ").unwrap();
        if let Some(name) = NAMES.get(i.opcode() as usize) {
            match mode(i.opcode()) {
                Mode::Abc => writeln!(text, "{name} {} {} {}", i.a(), i.b(), i.c()).unwrap(),
                Mode::Abx => writeln!(text, "{name} {} {}", i.a(), i.bx()).unwrap(),
                Mode::Asbx => {
                    let target = pc as i64 + 1 + i64::from(i.sbx());
                    if target >= 0 && target <= p.code.len() as i64 {
                        writeln!(text, "{name} {} @L{target}", i.a()).unwrap();
                    } else {
                        writeln!(text, "{name} {} {}", i.a(), i.sbx()).unwrap();
                    }
                }
            }
        } else {
            writeln!(text, ".word 0x{raw:08x}").unwrap();
        }
    }
    writeln!(text, "L{}:", p.code.len()).unwrap();
    writeln!(text, ".constants").unwrap();
    for (index, c) in p.constants.iter().enumerate() {
        writeln!(text, "# K{index}").unwrap();
        match c {
            Constant::Nil => writeln!(text, "nil").unwrap(),
            Constant::Boolean(x) => writeln!(text, "boolean {x}").unwrap(),
            Constant::LightUserData(x) => writeln!(text, "light 0x{x:08x}").unwrap(),
            Constant::Number(x) => {
                writeln!(text, "number 0x{x:08x} # {}", f32::from_bits(*x)).unwrap()
            }
            Constant::String(None) => writeln!(text, "null-string").unwrap(),
            Constant::String(Some(x)) => writeln!(text, "string {}", hex(x)).unwrap(),
            Constant::Ui64(x) => writeln!(text, "ui64 0x{x:016x}").unwrap(),
        }
    }
    match p.hash {
        Some(h) => writeln!(text, ".hash 0x{h:08x}").unwrap(),
        None => writeln!(text, ".hash none").unwrap(),
    }
    writeln!(text, ".children").unwrap();
    for child in &p.children {
        print_proto(child, text);
    }
    writeln!(text, ".end").unwrap();
}

struct Parser<'a> {
    lines: Vec<(usize, Vec<&'a str>)>,
    pos: usize,
}
impl<'a> Parser<'a> {
    fn peek(&self) -> &str {
        self.lines.get(self.pos).map_or("", |(_, t)| t[0])
    }
    fn line(&mut self) -> Result<Vec<&'a str>> {
        let tokens = self
            .lines
            .get(self.pos)
            .ok_or_else(|| self.error("unexpected end of assembly"))?
            .1
            .clone();
        self.pos += 1;
        Ok(tokens)
    }
    fn error(&self, message: &str) -> Error {
        let line = self
            .lines
            .get(self.pos)
            .or_else(|| self.lines.last())
            .map_or(1, |x| x.0);
        Error::new(format!("assembly line {line}: {message}"))
    }
    fn expect(&mut self, directive: &str, count: usize) -> Result<Vec<&'a str>> {
        if self.peek() != directive {
            return Err(self.error(&format!("expected {directive}")));
        }
        let t = self.line()?;
        if t.len() != count {
            return Err(self.error(&format!("{directive}: expected {} arguments", count - 1)));
        }
        Ok(t)
    }
    fn prototype(&mut self, depth: usize) -> Result<Prototype> {
        if depth >= MAX_DEPTH {
            return Err(self.error("prototype nesting limit exceeded"));
        }
        let t = self.expect(".prototype", 5)?;
        let upvalues = num(t[1])?;
        let parameters = num(t[2])?;
        let vararg = byte(t[3])?;
        let max_stack = num(t[4])?;
        let t = self.expect(".padding", 2)?;
        let code_padding = unhex(t[1])?;
        self.expect(".code", 1)?;
        let mut code = Vec::new();
        let mut labels = HashMap::new();
        let mut fixups = Vec::new();
        while self.peek() != ".constants" {
            let mut t = self.line()?;
            if let Some(label) = t[0].strip_suffix(':') {
                if label.is_empty() || labels.insert(label.to_owned(), code.len()).is_some() {
                    return Err(self.error("empty or duplicate label"));
                }
                t.remove(0);
                if t.is_empty() {
                    continue;
                }
            }
            if t[0] == ".word" && t.len() == 2 {
                code.push(num(t[1])?);
                continue;
            }
            let op = NAMES
                .iter()
                .position(|&n| n == t[0])
                .ok_or_else(|| self.error("unknown opcode"))? as u8;
            let word = match mode(op) {
                Mode::Abc if t.len() == 4 => {
                    let c: u16 = num(t[3])?
                        .try_into()
                        .map_err(|_| self.error("C operand out of range"))?;
                    Instruction::abc(op, byte(t[1])?, byte(t[2])?, c)?
                }
                Mode::Abx if t.len() == 3 => Instruction::abx(op, byte(t[1])?, num(t[2])?)?,
                Mode::Asbx if t.len() == 3 => {
                    if let Some(label) = t[2].strip_prefix('@') {
                        fixups.push((code.len(), label.to_owned()));
                        Instruction::abx(op, byte(t[1])?, 0xffff)?
                    } else {
                        let offset: i32 = t[2]
                            .parse()
                            .map_err(|_| self.error("invalid signed jump offset"))?;
                        let bx = i64::from(offset) + 0xffff;
                        if !(0..=0x1ffff).contains(&bx) {
                            return Err(self.error("jump offset out of range"));
                        }
                        Instruction::abx(op, byte(t[1])?, bx as u32)?
                    }
                }
                _ => return Err(self.error("wrong number of instruction operands")),
            };
            code.push(word.0);
        }
        for (pc, label) in fixups {
            let target = *labels
                .get(&label)
                .ok_or_else(|| self.error(&format!("undefined label {label}")))?;
            let bx = target as i64 - pc as i64 - 1 + 0xffff;
            if !(0..=0x1ffff).contains(&bx) {
                return Err(self.error("jump label out of range"));
            }
            let old = Instruction(code[pc]);
            code[pc] = Instruction::abx(old.opcode(), old.a(), bx as u32)?.0;
        }
        self.expect(".constants", 1)?;
        let mut constants = Vec::new();
        while self.peek() != ".hash" {
            let t = self.line()?;
            constants.push(match t.as_slice() {
                ["nil"] => Constant::Nil,
                ["boolean", x] => Constant::Boolean(byte(x)?),
                ["light", x] => Constant::LightUserData(num(x)?),
                ["number", x] => Constant::Number(num(x)?),
                ["null-string"] => Constant::String(None),
                ["string", x] => Constant::String(Some(unhex(x)?)),
                ["ui64", x] => {
                    let value = if let Some(x) = x.strip_prefix("0x") {
                        u64::from_str_radix(x, 16)
                    } else {
                        x.parse()
                    };
                    Constant::Ui64(value.map_err(|_| self.error("invalid UI64 constant"))?)
                }
                _ => return Err(self.error("invalid constant")),
            });
        }
        let t = self.expect(".hash", 2)?;
        let hash = if t[1] == "none" {
            None
        } else {
            Some(num(t[1])?)
        };
        self.expect(".children", 1)?;
        let mut children = Vec::new();
        while self.peek() == ".prototype" {
            children.push(self.prototype(depth + 1)?);
        }
        self.expect(".end", 1)?;
        Ok(Prototype {
            upvalues,
            parameters,
            vararg,
            max_stack,
            code_padding,
            code,
            constants,
            hash,
            children,
        })
    }
}

pub fn assemble(text: &str) -> Result<Chunk> {
    if text.len() > MAX_BYTES {
        return Err(Error::new("assembly exceeds 64 MiB limit"));
    }
    let mut lines = Vec::new();
    for (n, line) in text.lines().enumerate() {
        if n >= bytecode::MAX_ITEMS {
            return Err(Error::new("assembly line budget exceeded"));
        }
        let tokens: Vec<_> = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .take(9)
            .collect();
        if tokens.len() > 8 {
            return Err(Error::new(format!(
                "assembly line {}: too many tokens",
                n + 1
            )));
        }
        if !tokens.is_empty() {
            lines.push((n + 1, tokens));
        }
    }
    let mut p = Parser { lines, pos: 0 };
    let t = p.expect(".hvk", 3)?;
    if t[1..] != ["1", "t6-pc"] {
        return Err(p.error("unsupported assembly version or target"));
    }
    let mut types = Vec::new();
    while p.peek() == ".type" {
        let t = p.expect(".type", 3)?;
        types.push(TypeEntry {
            id: num(t[1])?,
            name: unhex(t[2])?,
        });
    }
    let main = p.prototype(0)?;
    if p.pos != p.lines.len() {
        return Err(p.error("unexpected trailing assembly"));
    }
    let chunk = Chunk { types, main };
    bytecode::write(&chunk)?;
    Ok(chunk)
}
