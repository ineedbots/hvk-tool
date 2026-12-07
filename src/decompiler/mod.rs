//! Native decompiler analysis and initial exact source reconstruction.
//! Based on the pinned MIT-licensed T6 Hks decoder/DefUse reference.
pub mod analysis;
pub mod ast;
pub mod instruction;
mod names;
mod recover;
pub mod writer;

use crate::{Result, bytecode::Chunk};

/// Analyze a structurally and semantically checked stripped T6 PC chunk.
/// The raw chunk is never modified; all normalization lives in this view.
pub fn analyze(chunk: &Chunk) -> Result<analysis::Function> {
    crate::bytecode::write(chunk)?;
    crate::assembly_operands::validate(&chunk.main, "main")?;
    let mut work = analysis::Work::default();
    analysis::Function::build(&chunk.main, "main", &mut work)
}

/// Recover supported source and require a complete byte-for-byte native roundtrip.
/// Unsupported constructs and mismatches return errors, never approximate Lua.
pub fn decompile(chunk: &Chunk, chunk_path: &str) -> Result<String> {
    let identity = crate::hash::source_identity(chunk_path)?;
    let expected_hash = crate::hash::function_hash(&identity, Some("(main chunk)"));
    if chunk.main.hash != Some(expected_hash) {
        return Err(crate::Error::new(
            "chunk path does not reproduce the original main hash",
        ));
    }
    let analysis = analyze(chunk)?;
    let program = recover::recover(&chunk.main, &analysis, &identity)?;
    let source = writer::write(&program)?;
    let actual = crate::compiler::codegen::compile_for_target(
        source.as_bytes(),
        chunk_path,
        false,
        chunk.target,
    )?;
    if crate::bytecode::write(&actual)? != crate::bytecode::write(chunk)? {
        return Err(crate::Error::new(format!(
            "reconstructed source is not byte-identical: {:?}",
            crate::bytecode::compare::first_difference(chunk, &actual)
        )));
    }
    Ok(source)
}
