//! Native T6/T7 compilation entry point and serialized layout.
//! Unsupported syntax fails before any bytecode is returned.
use super::{
    parser::{self},
    scope,
};
use crate::{
    Error, Result,
    bytecode::{
        Chunk, Constant, TypeEntry,
        opcode::{self as op, Instruction},
    },
    hash,
};
use std::{collections::HashMap, hash::BuildHasher};

/// First-use-ordered constant pool with compiler-compatible numeric equality.
#[derive(Debug, Default)]
pub struct Constants {
    values: Vec<Constant>,
    // Fingerprints index candidates without retaining a second copy of strings.
    // Compare candidates below so even hash collisions preserve exact equality.
    index: HashMap<u64, Candidates>,
}

// Most fingerprints have one value: allocate collision storage only when needed.
#[derive(Debug)]
enum Candidates {
    One(u32),
    Collisions(Vec<u32>),
}
impl Candidates {
    fn indices(&self) -> &[u32] {
        match self {
            Self::One(index) => std::slice::from_ref(index),
            Self::Collisions(indices) => indices,
        }
    }
    fn push(&mut self, index: u32) {
        match self {
            Self::One(first) => *self = Self::Collisions(vec![*first, index]),
            Self::Collisions(indices) => indices.push(index),
        }
    }
}

#[derive(Hash)]
enum ConstantKey<'a> {
    Nil,
    Boolean(u8),
    LightUserData(u64),
    Number(u32),
    String(Option<&'a [u8]>),
    Ui64(u64),
    XHash(u64),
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
            Constant::XHash(value) => Self::XHash(*value),
        }
    }
}
impl Constants {
    /// Return an existing index or append the constant.
    /// Float32 positive/negative zero compare equal. NaN and an overflowing pool
    /// are rejected; this differs from the bit-preserving raw bytecode codec.
    pub fn intern(&mut self, value: Constant) -> Result<u32> {
        let fingerprint = self.index.hasher().hash_one(ConstantKey::from(&value));
        self.intern_fingerprint(value, fingerprint)
    }
    fn intern_fingerprint(&mut self, value: Constant, fingerprint: u64) -> Result<u32> {
        if let Some(candidates) = self.index.get(&fingerprint) {
            for &index in candidates.indices() {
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
        self.index
            .entry(fingerprint)
            .and_modify(|candidates| candidates.push(index))
            .or_insert(Candidates::One(index));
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
/// T7 PC enables bitwise syntax, stride-one function hashing and format-14
/// opcodes; its compiler parity is currently verified on a subset of shipping
/// inputs, not an exhaustive canonical compiler input suite.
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
    scope::validate(&tree)?;
    let mut main = super::engine::Engine::main(&tree, identity, target)?;
    super::optimize::specialize(&mut main)?;
    if target.generation().has_bitwise() {
        lower_t7(&mut main)?;
    }
    let mut chunk = Chunk {
        target,
        types: {
            let mut types = canonical_types();
            if target.generation() == crate::bytecode::Generation::T8 {
                types.push(TypeEntry {
                    id: 13,
                    name: b"TXHASH\0".to_vec(),
                });
            }
            types
        },
        main,
    };
    crate::bytecode::initialize_padding(&mut chunk)?;
    Ok(chunk)
}

// The shared allocator and specialization pass use T6 opcode identities. Keep
// that internal representation separate from the serialized T7 instruction set.
fn lower_t7(p: &mut crate::bytecode::Prototype) -> Result<()> {
    for word in &mut p.code {
        let op = Instruction(*word).opcode();
        let physical = super::ir::lower_bitwise(op)
            .or_else(|| crate::bytecode::opcode::t7::from_common(op))
            .ok_or_else(|| Error::new("unsupported T7 compiler instruction"))?;
        *word = (*word & 0x1ffffff) | (u32::from(physical) << 25);
    }
    for child in &mut p.children {
        lower_t7(child)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_candidates_allocate_only_for_unequal_fingerprint_collisions() {
        let mut pool = Constants::default();
        let first = Constant::String(Some(b"first\0".to_vec()));
        let second = Constant::String(Some(b"second\0".to_vec()));
        assert_eq!(pool.intern_fingerprint(first.clone(), 42).unwrap(), 0);
        assert_eq!(pool.intern_fingerprint(first.clone(), 42).unwrap(), 0);
        assert!(matches!(pool.index[&42], Candidates::One(0)));
        assert_eq!(pool.intern_fingerprint(second.clone(), 42).unwrap(), 1);
        assert_eq!(pool.index[&42].indices(), [0, 1]);
        assert_eq!(
            pool.intern_fingerprint(Constant::Number(0x80000000), 42)
                .unwrap(),
            2
        );
        assert_eq!(pool.intern_fingerprint(Constant::Number(0), 42).unwrap(), 2);
        assert_eq!(pool.intern_fingerprint(first.clone(), 42).unwrap(), 0);
        assert_eq!(pool.intern_fingerprint(second.clone(), 42).unwrap(), 1);
        assert_eq!(pool.index[&42].indices(), [0, 1, 2]);
        assert_eq!(pool.values(), [first, second, Constant::Number(0x80000000)]);
    }
}
