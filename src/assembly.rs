//! Versioned lossless assembly v1. Numeric operands are physical bit fields.
use crate::bytecode::opcode::{Instruction, Mode, mode_for_target, names_for_target};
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

pub(crate) fn num(s: &str) -> Result<u32> {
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

/// Render lossless raw `.hvka` text, including target, constant bits and padding.
/// Returns an error if the chunk cannot be serialized structurally.
pub fn disassemble(chunk: &Chunk) -> Result<String> {
    disassemble_impl(chunk, false)
}

/// Emit checked symbolic operands and automatic padding for editing.
/// Unlike raw disassembly, automatic padding normalizes padding bytes to `_`.
pub fn disassemble_editable(chunk: &Chunk) -> Result<String> {
    disassemble_impl(chunk, true)
}

fn disassemble_impl(chunk: &Chunk, editable: bool) -> Result<String> {
    crate::stack::run(|| disassemble_inner(chunk, editable))
}

fn disassemble_inner(chunk: &Chunk, editable: bool) -> Result<String> {
    bytecode::write(chunk)?;
    if editable {
        validate_operands(chunk)?;
    }
    let mut text = format!(".hvk 1 {}\n", chunk.target.name());
    text.push_str(if editable {
        "# Editable operands: R register, K constant, U upvalue, P child prototype; automatic padding.\n"
    } else {
        "# Constants and operands preserve serialized bits; B is the physical 8-bit field.\n"
    });
    for t in &chunk.types {
        if t.name.len() > MAX_BYTES.saturating_sub(text.len()) / 2 {
            return Err(Error::new("disassembly exceeds assembly byte budget"));
        }
        writeln!(text, ".type {} {}", t.id, hex(&t.name)).unwrap();
    }
    print_proto(&chunk.main, &mut text, "main", editable, chunk.target)?;
    if text.len() > MAX_BYTES || text.lines().count() > bytecode::MAX_ITEMS {
        return Err(Error::new(
            "disassembly exceeds assembly byte or line budget",
        ));
    }
    Ok(text)
}

fn print_proto(
    p: &Prototype,
    text: &mut String,
    path: &str,
    editable: bool,
    target: bytecode::Target,
) -> Result<()> {
    writeln!(
        text,
        "# Function {path}: {} instructions, {} constants, {} children",
        p.code.len(),
        p.constants.len(),
        p.children.len()
    )
    .unwrap();
    writeln!(
        text,
        ".prototype {} {} {} {}",
        p.upvalues, p.parameters, p.vararg, p.max_stack
    )
    .unwrap();
    writeln!(
        text,
        ".padding {}",
        if editable {
            "auto".into()
        } else {
            hex(&p.code_padding)
        }
    )
    .unwrap();
    writeln!(text, ".code").unwrap();
    for (pc, &raw) in p.code.iter().enumerate() {
        if text.len() > MAX_BYTES {
            return Err(Error::new("disassembly exceeds assembly byte budget"));
        }
        let i = Instruction(raw);
        writeln!(
            text,
            "# pc={pc:04} raw=0x{raw:08x} {}",
            crate::assembly_annotations::instruction_for_target(p, i, path, target)
        )
        .unwrap();
        write!(text, "L{pc}: ").unwrap();
        if let Some(name) = names_for_target(target).get(i.opcode() as usize) {
            let operand = |field, value| {
                if editable {
                    crate::assembly_operands::symbolic(i.opcode(), field, value, target)
                } else {
                    value.to_string()
                }
            };
            let a = operand(0, u32::from(i.a()));
            match mode_for_target(i.opcode(), target) {
                Mode::Abc => writeln!(
                    text,
                    "{name} {a} {} {}",
                    operand(1, u32::from(i.b())),
                    operand(2, u32::from(i.c()))
                )
                .unwrap(),
                Mode::Abx => writeln!(text, "{name} {a} {}", operand(1, i.bx())).unwrap(),
                Mode::Asbx => {
                    let target = pc as i64 + 1 + i64::from(i.sbx());
                    if target >= 0 && target <= p.code.len() as i64 {
                        writeln!(text, "{name} {a} @L{target}").unwrap();
                    } else {
                        writeln!(text, "{name} {a} {}", i.sbx()).unwrap();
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
        if text.len() > MAX_BYTES
            || matches!(c, Constant::String(Some(s)) if s.len() > MAX_BYTES.saturating_sub(text.len()) / 2)
        {
            return Err(Error::new("disassembly exceeds assembly byte budget"));
        }
        writeln!(text, "# K{index}").unwrap();
        match c {
            Constant::Nil => writeln!(text, "nil").unwrap(),
            Constant::Boolean(x) => writeln!(text, "boolean {x}").unwrap(),
            Constant::LightUserData(x) => writeln!(text, "light 0x{x:08x}").unwrap(),
            Constant::Number(x) => {
                writeln!(text, "number 0x{x:08x} # {}", f32::from_bits(*x)).unwrap()
            }
            Constant::String(None) => writeln!(text, "null-string").unwrap(),
            Constant::String(Some(x)) => writeln!(
                text,
                "string {} # {}",
                hex(x),
                crate::assembly_annotations::constant(c)
            )
            .unwrap(),
            Constant::XHash(x) => writeln!(text, "xhash 0x{x:016x}").unwrap(),
            Constant::Ui64(x) => writeln!(text, "ui64 0x{x:016x}").unwrap(),
        }
    }
    match p.hash {
        Some(h) => writeln!(text, ".hash 0x{h:08x}").unwrap(),
        None => writeln!(text, ".hash none").unwrap(),
    }
    writeln!(text, ".children").unwrap();
    for (index, child) in p.children.iter().enumerate() {
        print_proto(child, text, &format!("{path}.{index}"), editable, target)?;
    }
    writeln!(text, ".end").unwrap();
    Ok(())
}

struct Parser<'a> {
    target: bytecode::Target,
    lines: Vec<(usize, Vec<&'a str>)>,
    pos: usize,
    source_line: usize,
    auto_padding: std::collections::HashSet<usize>,
    prototypes: usize,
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
        self.source_line = self.lines[self.pos - 1].0;
        Ok(tokens)
    }
    fn error(&self, message: &str) -> Error {
        Self::error_at(self.source_line, message)
    }
    fn peek_error(&self, message: &str) -> Error {
        let line = self.lines.get(self.pos).map_or(self.source_line, |x| x.0);
        Self::error_at(line, message)
    }
    fn error_at(line: usize, message: &str) -> Error {
        Error::new(format!("assembly line {line}: {message}"))
    }
    fn expect(&mut self, directive: &str, count: usize) -> Result<Vec<&'a str>> {
        if self.peek() != directive {
            return Err(self.peek_error(&format!("expected {directive}")));
        }
        let t = self.line()?;
        if t.len() != count {
            return Err(self.error(&format!("{directive}: expected {} arguments", count - 1)));
        }
        Ok(t)
    }
    fn prototype(&mut self, depth: usize) -> Result<Prototype> {
        self.prototype_inner(depth).map_err(|e| {
            if e.message.starts_with("assembly line ") {
                e
            } else {
                self.error(&e.to_string())
            }
        })
    }
    fn prototype_inner(&mut self, depth: usize) -> Result<Prototype> {
        if depth >= MAX_DEPTH {
            return Err(self.peek_error("prototype nesting limit exceeded"));
        }
        let id = self.prototypes;
        self.prototypes += 1;
        let mut symbolic_refs = Vec::new();
        let t = self.expect(".prototype", 5)?;
        let upvalues = num(t[1])?;
        let parameters = num(t[2])?;
        let vararg = byte(t[3])?;
        let max_stack = num(t[4])?;
        let t = self.expect(".padding", 2)?;
        let code_padding = if t[1] == "auto" {
            self.auto_padding.insert(id);
            Vec::new()
        } else {
            unhex(t[1])?
        };
        self.expect(".code", 1)?;
        let mut code = Vec::new();
        let mut labels = HashMap::new();
        let mut fixups = Vec::new();
        while self.peek() != ".constants" {
            let source_line = self.lines.get(self.pos).map_or(1, |line| line.0);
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
            let mut op = names_for_target(self.target)
                .iter()
                .position(|&n| n == t[0])
                .ok_or_else(|| self.error("unknown opcode"))? as u8;
            if t.len() >= 3 {
                op = crate::assembly_operands::select_b(op, t[2], self.target);
            }
            let mut refs = Vec::new();
            let mut operand = |field: usize| {
                crate::assembly_operands::operand(op, field, t[field + 1], &mut refs, self.target)
                    .map_err(|e| Error::new(format!("assembly line {source_line}: {e}")))
            };
            let word = match mode_for_target(op, self.target) {
                Mode::Abc if t.len() == 4 => {
                    let a = operand(0)?
                        .try_into()
                        .map_err(|_| self.error("A operand exceeds 8 bits"))?;
                    let b = operand(1)?
                        .try_into()
                        .map_err(|_| self.error("B operand exceeds 8 bits"))?;
                    let c: u16 = operand(2)?
                        .try_into()
                        .map_err(|_| self.error("C operand out of range"))?;
                    Instruction::abc(op, a, b, c)?
                }
                Mode::Abx if t.len() == 3 => {
                    let a = operand(0)?
                        .try_into()
                        .map_err(|_| self.error("A operand exceeds 8 bits"))?;
                    Instruction::abx(op, a, operand(1)?)?
                }
                Mode::Asbx if t.len() == 3 => {
                    let a = operand(0)?
                        .try_into()
                        .map_err(|_| self.error("A operand exceeds 8 bits"))?;
                    if let Some(label) = t[2].strip_prefix('@') {
                        fixups.push((code.len(), label.to_owned(), source_line));
                        Instruction::abx(op, a, 0xffff)?
                    } else {
                        let offset: i32 = t[2]
                            .parse()
                            .map_err(|_| self.error("invalid signed jump offset"))?;
                        let bx = i64::from(offset) + 0xffff;
                        if !(0..=0x1ffff).contains(&bx) {
                            return Err(self.error("jump offset out of range"));
                        }
                        Instruction::abx(op, a, bx as u32)?
                    }
                }
                _ => return Err(self.error("wrong number of instruction operands")),
            };
            for (role, index) in refs {
                symbolic_refs.push((code.len(), role, index, source_line));
            }
            code.push(word.0);
        }
        for (pc, label, source_line) in fixups {
            let target = *labels
                .get(&label)
                .ok_or_else(|| Self::error_at(source_line, &format!("undefined label {label}")))?;
            let bx = target as i64 - pc as i64 - 1 + 0xffff;
            if !(0..=0x1ffff).contains(&bx) {
                return Err(Self::error_at(source_line, "jump label out of range"));
            }
            let old = Instruction(code[pc]);
            code[pc] = Instruction::abx(old.opcode(), old.a(), bx as u32)?.0;
        }
        self.expect(".constants", 1)?;
        let mut constants = Vec::new();
        while self.peek() != ".hash" {
            let t = self.line()?;
            constants.push(match t.as_slice() {
                ["xhash", x] => Constant::XHash(
                    u64::from_str_radix(
                        x.strip_prefix("0x")
                            .ok_or_else(|| self.error("XHash requires hexadecimal"))?,
                        16,
                    )
                    .map_err(|_| self.error("invalid XHash constant"))?,
                ),
                ["nil"] => Constant::Nil,
                ["boolean", x] => Constant::Boolean(byte(x)?),
                ["light", x] => Constant::LightUserData(
                    if let Some(x) = x.strip_prefix("0x") {
                        u64::from_str_radix(x, 16)
                    } else {
                        x.parse()
                    }
                    .map_err(|_| self.error("invalid lightuserdata constant"))?,
                ),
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
        let prototype = Prototype {
            upvalues,
            parameters,
            vararg,
            max_stack,
            code_padding,
            code,
            constants,
            hash,
            children,
        };
        for (pc, role, index, source_line) in symbolic_refs {
            crate::assembly_operands::reference(&prototype, role, index).map_err(|e| {
                Error::new(format!(
                    "assembly line {source_line}, instruction {pc}: {e}"
                ))
            })?;
        }
        Ok(prototype)
    }
}

/// Parse raw or editable `.hvka` text into a platform-tagged chunk.
///
/// Raw fields preserve their bits; `.padding auto` regenerates alignment bytes.
/// Rejects invalid directives, operand encodings, labels and resource limits.
/// Use [`assemble_checked`] to additionally validate instruction references.
pub fn assemble(text: &str) -> Result<Chunk> {
    crate::stack::run(|| assemble_inner(text))
}

fn assemble_inner(text: &str) -> Result<Chunk> {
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
    let mut p = Parser {
        target: bytecode::Target::Pc,
        lines,
        pos: 0,
        source_line: 1,
        auto_padding: Default::default(),
        prototypes: 0,
    };
    let t = p.expect(".hvk", 3)?;
    if t[1] != "1" {
        return Err(p.error("unsupported assembly version or target"));
    }
    let target = bytecode::Target::parse(t[2]).map_err(|e| p.error(&e.to_string()))?;
    p.target = target;
    let mut types = Vec::new();
    while p.peek() == ".type" {
        let t = p.expect(".type", 3)?;
        types.push(TypeEntry {
            id: num(t[1]).map_err(|e| p.error(&e.to_string()))?,
            name: unhex(t[2]).map_err(|e| p.error(&e.to_string()))?,
        });
    }
    let main = p.prototype(0)?;
    if p.pos != p.lines.len() {
        return Err(p.peek_error("unexpected trailing assembly"));
    }
    let chunk = Chunk {
        target,
        types,
        main,
    };
    let bytes = bytecode::write_with_auto_padding(&chunk, &p.auto_padding)?;
    bytecode::read_for_target(&bytes, target)
}

/// Check known operand references, register spans, jump targets and captures.
/// Raw lossless assembly remains available through `assemble`.
pub fn assemble_checked(text: &str) -> Result<Chunk> {
    crate::stack::run(|| {
        let chunk = assemble(text)?;
        validate_operands(&chunk)?;
        Ok(chunk)
    })
}

fn validate_operands(chunk: &Chunk) -> Result<()> {
    if chunk.target.generation().has_bitwise() {
        // T7 additionally checks execution edges and payload ownership.
        crate::decompiler::analyze(chunk).map(|_| ())
    } else {
        crate::assembly_operands::validate(&chunk.main, "main")
    }
}
