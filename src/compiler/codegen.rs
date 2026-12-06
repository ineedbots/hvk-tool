//! First executable compiler slice: empty chunks and literal-only returns.
//! Unsupported syntax fails before any bytecode is returned.
use super::{
    parser::{self, Expr, Statement},
    scope,
};
use crate::{
    Error, Result,
    bytecode::{Chunk, Constant, Prototype, TypeEntry, opcode::Instruction},
    hash,
};

#[derive(Debug)]
pub struct Registers {
    next: u8,
    high_water: u8,
}
impl Default for Registers {
    fn default() -> Self {
        Self {
            next: 0,
            high_water: 2,
        }
    }
}
impl Registers {
    pub fn reserve(&mut self, count: u8) -> Result<u8> {
        let end = u16::from(self.next) + u16::from(count);
        if end >= 250 {
            return Err(Error::new("function requires too many registers"));
        }
        let base = self.next;
        self.next = end as u8;
        self.high_water = self.high_water.max(self.next);
        Ok(base)
    }
    pub fn release_to(&mut self, base: u8) -> Result<()> {
        if base > self.next {
            return Err(Error::new("cannot release unallocated registers"));
        }
        self.next = base;
        Ok(())
    }
    pub fn max_stack(&self) -> u8 {
        self.high_water
    }
}

#[derive(Debug, Default)]
pub struct Constants {
    values: Vec<Constant>,
}
impl Constants {
    pub fn intern(&mut self, value: Constant) -> Result<u32> {
        if let Some(i) = self.values.iter().position(|old| match (old, &value) {
            (Constant::Number(a), Constant::Number(b)) => f32::from_bits(*a) == f32::from_bits(*b),
            _ => old == &value,
        }) {
            return Ok(i as u32);
        }
        if self.values.len() >= 0x1ffff {
            return Err(Error::new("constant table overflow"));
        }
        if matches!(&value,Constant::Number(bits) if f32::from_bits(*bits).is_nan()) {
            return Err(Error::new("NaN cannot be interned as a compiler constant"));
        }
        let index = self.values.len() as u32;
        self.values.push(value);
        Ok(index)
    }
    pub fn values(&self) -> &[Constant] {
        &self.values
    }
}

pub fn patch_jump(code: &mut [u32], pc: usize, destination: usize) -> Result<()> {
    let word = *code
        .get(pc)
        .ok_or_else(|| Error::new("jump instruction index out of range"))?;
    let instruction = Instruction(word);
    if !matches!(instruction.opcode(), 28 | 62 | 63) {
        return Err(Error::new("instruction is not a relative jump"));
    }
    let offset = destination as i128 - pc as i128 - 1;
    if !(-65535..=65535).contains(&offset) {
        return Err(Error::new(
            "control structure contains too many instructions",
        ));
    }
    code[pc] = Instruction::abx(
        instruction.opcode(),
        instruction.a(),
        (offset + 65535) as u32,
    )?
    .0;
    Ok(())
}

pub fn compile(source: &[u8], chunk_path: &str) -> Result<Chunk> {
    let identity = hash::source_identity(chunk_path)?;
    let tree = parser::parse(source, false)?;
    scope::analyze(&tree)?;
    let expressions = match tree.as_slice() {
        [] => None,
        [Statement::Return(values)] => Some(values.as_slice()),
        _ => {
            return Err(Error::new(
                "native code generation currently supports only empty chunks and literal-only returns",
            ));
        }
    };
    let mut constants = Constants::default();
    let mut registers = Registers::default();
    let mut code = Vec::new();
    if let Some(expressions) = expressions {
        for expression in expressions {
            let value = literal(expression)?;
            let index = constants.intern(value)?;
            let register = registers.reserve(1)?;
            code.push(Instruction::abx(25, register, index)?.0);
        }
        code.push(Instruction::abc(9, 0, expressions.len() as u8 + 1, 0)?.0);
    }
    code.push(Instruction::abc(9, 0, 1, 0)?.0);
    let types = canonical_types();
    let prefix = 14 + 4 + types.iter().map(|t| 8 + t.name.len()).sum::<usize>() + 17;
    Ok(Chunk {
        types,
        main: Prototype {
            upvalues: 0,
            parameters: 0,
            vararg: 2,
            max_stack: u32::from(registers.max_stack()),
            code_padding: vec![b'_'; (4 - prefix % 4) % 4],
            code,
            constants: constants.values,
            hash: Some(hash::function_hash(&identity, Some("(main chunk)"))),
            children: vec![],
        },
    })
}
fn literal(e: &Expr) -> Result<Constant> {
    match e {
        Expr::Number(value) => Ok(value.clone()),
        Expr::String(bytes) => {
            let mut bytes = bytes.clone();
            bytes.push(0);
            Ok(Constant::String(Some(bytes)))
        }
        Expr::Group(e) => literal(e),
        _ => Err(Error::new(
            "this expression is not supported by native code generation yet",
        )),
    }
}
fn canonical_types() -> Vec<TypeEntry> {
    [
        "TNIL",
        "TBOOLEAN",
        "TLIGHTUSERDATA",
        "TNUMBER",
        "TSTRING",
        "TTABLE",
        "TFUNCTION",
        "TUSERDATA",
        "TTHREAD",
        "TIFUNCTION",
        "TCFUNCTION",
        "TUI64",
        "TSTRUCT",
    ]
    .iter()
    .enumerate()
    .map(|(id, name)| {
        let mut name = name.as_bytes().to_vec();
        name.push(0);
        TypeEntry {
            id: id as u32,
            name,
        }
    })
    .collect()
}
