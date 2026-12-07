//! Native T6 compilation entry point and serialized layout.
//! Unsupported syntax fails before any bytecode is returned.
use super::{
    parser::{self},
    scope,
};
use crate::{
    Error, Result,
    bytecode::{
        Chunk, Constant, Prototype, TypeEntry,
        opcode::{self as op, Instruction},
    },
    hash,
};
use std::{collections::HashMap, hash::BuildHasher};

/// A stack-like temporary register allocator retaining the peak stack size.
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
    /// Reserve contiguous registers and return their first index.
    /// Fails if the resulting register count reaches the compiler limit of 250.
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
    /// Release registers starting at `base`, preserving the recorded peak.
    /// Fails if `base` exceeds the current allocation.
    pub fn release_to(&mut self, base: u8) -> Result<()> {
        if base > self.next {
            return Err(Error::new("cannot release unallocated registers"));
        }
        self.next = base;
        Ok(())
    }
    /// Return the peak allocated register count, with a minimum of two.
    pub fn max_stack(&self) -> u8 {
        self.high_water
    }
}

/// First-use-ordered constant pool with compiler-compatible numeric equality.
#[derive(Debug, Default)]
pub struct Constants {
    values: Vec<Constant>,
    // Fingerprints index candidates without retaining a second copy of strings.
    // Compare candidates below so even hash collisions preserve exact equality.
    index: HashMap<u64, Vec<u32>>,
}

#[derive(Hash)]
enum ConstantKey<'a> {
    Nil,
    Boolean(u8),
    LightUserData(u64),
    Number(u32),
    String(Option<&'a [u8]>),
    Ui64(u64),
}

impl<'a> From<&'a Constant> for ConstantKey<'a> {
    fn from(value: &'a Constant) -> Self {
        match value {
            Constant::Nil => Self::Nil,
            Constant::Boolean(value) => Self::Boolean(*value),
            Constant::LightUserData(value) => Self::LightUserData(*value),
            Constant::Number(bits) => Self::Number(if bits & 0x7fff_ffff == 0 { 0 } else { *bits }),
            Constant::String(value) => Self::String(value.as_deref()),
            Constant::Ui64(value) => Self::Ui64(*value),
        }
    }
}
impl Constants {
    /// Return an existing index or append the constant.
    /// Float32 positive/negative zero compare equal. NaN and an overflowing pool
    /// are rejected; this differs from the bit-preserving raw bytecode codec.
    pub fn intern(&mut self, value: Constant) -> Result<u32> {
        let fingerprint = self.index.hasher().hash_one(ConstantKey::from(&value));
        if let Some(candidates) = self.index.get(&fingerprint) {
            for &index in candidates {
                let old = &self.values[index as usize];
                let equal = match (old, &value) {
                    (Constant::Number(a), Constant::Number(b)) => {
                        f32::from_bits(*a) == f32::from_bits(*b)
                    }
                    _ => old == &value,
                };
                if equal {
                    return Ok(index);
                }
            }
        }
        if self.values.len() >= 0x1ffff {
            return Err(Error::new("constant table overflow"));
        }
        if matches!(&value,Constant::Number(bits) if f32::from_bits(*bits).is_nan()) {
            return Err(Error::new("NaN cannot be interned as a compiler constant"));
        }
        let index = self.values.len() as u32;
        self.values.push(value);
        self.index.entry(fingerprint).or_default().push(index);
        Ok(index)
    }
    /// Borrow the pool in serialized index order.
    pub fn values(&self) -> &[Constant] {
        &self.values
    }
}

/// Patch JMP/FORPREP/FORLOOP to a raw instruction destination.
/// The displacement is relative to `pc + 1`. Rejects an invalid instruction
/// index, a non-jump opcode, or an offset outside -65535..=65535.
/// The destination itself is not checked against the code slice length.
pub fn patch_jump(code: &mut [u32], pc: usize, destination: usize) -> Result<()> {
    let word = *code
        .get(pc)
        .ok_or_else(|| Error::new("jump instruction index out of range"))?;
    let instruction = Instruction(word);
    if !matches!(instruction.opcode(), op::JMP | op::FORPREP | op::FORLOOP) {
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

/// Compile Lua to a stripped PC chunk with integer literal extensions disabled.
/// `chunk_path` is the original logical path, not the input file path.
/// See [`compile_for_target`] for other platforms and error conditions.
pub fn compile(source: &[u8], chunk_path: &str) -> Result<Chunk> {
    compile_with_options(source, chunk_path, false)
}
/// Compile for PC, optionally enabling HavokScript `hi`/`hl` integer literals.
/// Equivalent to [`compile_for_target`] with [`crate::bytecode::Target::Pc`].
pub fn compile_with_options(
    source: &[u8],
    chunk_path: &str,
    integer_literals: bool,
) -> Result<Chunk> {
    compile_for_target(
        source,
        chunk_path,
        integer_literals,
        crate::bytecode::Target::Pc,
    )
}
fn layout(p: &mut Prototype, position: &mut usize, target: crate::bytecode::Target) {
    *position += 13 + target.size_width();
    let n = (4 - *position % 4) % 4;
    p.code_padding = vec![b'_'; n];
    *position += n + p.code.len() * 4 + 4;
    for c in &p.constants {
        *position += 1 + match c {
            Constant::Nil => 0,
            Constant::Boolean(_) => 1,
            Constant::LightUserData(_) => target.size_width(),
            Constant::Number(_) => 4,
            Constant::String(s) => target.size_width() + s.as_ref().map_or(0, Vec::len),
            Constant::Ui64(_) => 8,
        };
    }
    *position += if p.hash.is_some() { 8 } else { 4 };
    *position += 4;
    for child in &mut p.children {
        layout(child, position, target);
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

/// Compile for a T6 platform with float32 numbers. The selected profile controls
/// scalar byte order, size_t fields and the accepted lightuserdata width.
///
/// `chunk_path` must be a nonempty ASCII logical path without `@`; it controls
/// function hashes. `integer_literals` explicitly enables `hi`/`hl` suffixes.
/// The result has canonical types and padding but is not written to disk.
///
/// # Errors
/// Returns an error for invalid identities, unsupported/invalid Lua, illegal
/// bindings or control flow, register/constant overflow, and resource limits.
pub fn compile_for_target(
    source: &[u8],
    chunk_path: &str,
    integer_literals: bool,
    target: crate::bytecode::Target,
) -> Result<Chunk> {
    crate::stack::run(|| compile_inner(source, chunk_path, integer_literals, target))
}

fn compile_inner(
    source: &[u8],
    chunk_path: &str,
    integer_literals: bool,
    target: crate::bytecode::Target,
) -> Result<Chunk> {
    let identity = hash::source_identity(chunk_path)?;
    let tree = parser::parse_for_target(source, integer_literals, target)?;
    scope::analyze(&tree)?;
    let mut main = super::engine::Engine::main(&tree, identity)?;
    super::optimize::specialize(&mut main)?;
    let types = canonical_types();
    let mut position = 18 + types.iter().map(|t| 8 + t.name.len()).sum::<usize>();
    layout(&mut main, &mut position, target);
    Ok(Chunk {
        target,
        types,
        main,
    })
}
