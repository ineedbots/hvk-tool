//! Native decompiler analysis and byte-verified exact source reconstruction.
//! Based on the pinned MIT-licensed T6 Hks decoder/DefUse reference.
pub mod analysis;
pub mod ast;
pub mod instruction;
mod names;
mod recover;
pub mod writer;

use crate::{Result, bytecode::Chunk};

/// Validate a stripped T6 chunk and build control-flow/register-use analysis.
/// The raw chunk is never modified; all normalization lives in this view.
/// Rejects serialization errors, invalid instruction references/control flow,
/// unsupported opcodes and analysis resource-limit violations.
pub fn analyze(chunk: &Chunk) -> Result<analysis::Function> {
    crate::stack::run(|| {
        crate::bytecode::write(chunk)?;
        analyze_serializable(chunk)
    })
}

fn analyze_serializable(chunk: &Chunk) -> Result<analysis::Function> {
    if chunk.target == crate::bytecode::Target::T7Pc {
        return Err(crate::Error::new(
            "T7 decompiler analysis is not implemented",
        ));
    }
    crate::assembly_operands::validate(&chunk.main, "main")?;
    let mut work = analysis::Work::default();
    analysis::Function::build(&chunk.main, "main", &mut work)
}

/// Recover supported source and require a complete byte-for-byte native roundtrip.
/// Unsupported constructs and mismatches return errors, never approximate Lua.
/// `chunk_path` must be the original logical source path without `@`; a wrong
/// main-function hash fails before recovery. Exactness uses the input target's
/// byte order and field widths. Recovered names need not be the original names.
/// Analysis/recovery limits and constants without an exact supported source
/// representation also return errors. This function does not write files.
pub fn decompile(chunk: &Chunk, chunk_path: &str) -> Result<String> {
    crate::stack::run(|| decompile_inner(chunk, chunk_path))
}

fn decompile_inner(chunk: &Chunk, chunk_path: &str) -> Result<String> {
    if chunk.target == crate::bytecode::Target::T7Pc {
        return Err(crate::Error::new(
            "T7 source decompilation is not implemented",
        ));
    }
    let identity = crate::hash::source_identity(chunk_path)?;
    let expected_hash = crate::hash::function_hash(&identity, Some("(main chunk)"));
    if chunk.main.hash != Some(expected_hash) {
        return Err(crate::Error::new(
            "chunk path does not reproduce the original main hash",
        ));
    }
    let expected = crate::bytecode::write(chunk)?;
    let analysis = analyze_serializable(chunk)?;
    let program = recover::recover(&chunk.main, &analysis, &identity)?;
    let source = writer::write(&program)?;
    let actual = crate::compiler::codegen::compile_for_target(
        source.as_bytes(),
        chunk_path,
        false,
        chunk.target,
    )?;
    if crate::bytecode::write(&actual)? != expected {
        return Err(crate::Error::new(format!(
            "reconstructed source is not byte-identical: {:?}",
            crate::bytecode::compare::first_difference(chunk, &actual)
        )));
    }
    Ok(source)
}
