//! Native T6/T7/T8 HavokScript compilation, exact source recovery and lossless assembly.
//!
//! Supports T6 PC x86/x64, Xbox 360, PS3, Wii U, PS4 and PS5 stripped format 13 chunks. The bytecode target
//! controls byte order and size fields independently of the host architecture.
//! Binary I/O preserves serialized bits; by default decompilation returns source
//! only after a complete native recompilation matches the input bytes. Explicit
//! [`decompiler::DecompileOptions`] can skip this final check for unverified output.
//! T7 PC and PS4 format 14 also supports native compilation, verified source recovery,
//! raw/editable/checked assembly and semantic analysis. Some T7 recovery shapes
//! remain unsupported; verified decompilation never emits source that fails byte parity.
//! T8 PC and PS4 add exact XHash constants and byte-verified source recovery.
//! See `docs/t8-pc.md` and `docs/t8-ps4.md` for the measured corpus and outstanding cases.
//!
//! # Example
//!
//! ```
//! use hvk_tool::{assembly, bytecode, compiler::codegen, decompiler};
//!
//! let chunk = codegen::compile_for_target(
//!     b"return 42", "ui/example.lua", false, bytecode::Target::Ps4,
//! )?;
//! let bytes = bytecode::write(&chunk)?;
//! let decoded = bytecode::read(&bytes)?;
//! let text = assembly::disassemble(&decoded)?;
//! assert_eq!(bytecode::write(&assembly::assemble(&text)?)?, bytes);
//! let source = decompiler::decompile(&decoded, "ui/example.lua")?;
//! let rebuilt = codegen::compile_for_target(
//!     source.as_bytes(), "ui/example.lua", false, decoded.target,
//! )?;
//! assert_eq!(bytecode::write(&rebuilt)?, bytes);
//! # Ok::<(), hvk_tool::Error>(())
//! ```
/// Lossless raw and checked editable `.hvka` assembly.
pub mod assembly;
mod assembly_annotations;
mod assembly_operands;
/// Platform profiles, binary codec and raw instruction representations.
pub mod bytecode;
/// Lua source parsing, binding analysis and native T6/T7/T8 code generation.
pub mod compiler;
/// Bounded bytecode analysis and byte-verified Lua source reconstruction.
pub mod decompiler;
/// Source identities, target-specific function hashes and T8 XHash.
pub mod hash;
pub mod output;
mod stack;

use std::fmt;

/// A diagnostic from source parsing, bytecode processing or source recovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// Optional byte offset in the input associated with this diagnostic.
    pub offset: Option<usize>,
    /// Human-readable diagnostic without the formatted offset prefix.
    pub message: String,
}

impl Error {
    /// Create a diagnostic without an input position.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            offset: None,
            message: message.into(),
        }
    }
    /// Create a diagnostic associated with a byte offset in the input.
    pub fn at(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset: Some(offset),
            message: message.into(),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(offset) = self.offset {
            write!(f, "byte 0x{offset:x}: ")?;
        }
        f.write_str(&self.message)
    }
}
impl std::error::Error for Error {}
/// Result type shared by the compiler, codec, assembler and decompiler.
pub type Result<T> = std::result::Result<T, Error>;
