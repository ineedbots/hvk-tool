//! Native decompiler analysis. Lua reconstruction is the next layer.
//! Based on the pinned MIT-licensed T6 Hks decoder/DefUse reference.
pub mod analysis;
pub mod instruction;

use crate::{Result, bytecode::Chunk};

/// Analyze a structurally and semantically checked stripped T6 PC chunk.
/// The raw chunk is never modified; all normalization lives in this view.
pub fn analyze(chunk: &Chunk) -> Result<analysis::Function> {
    crate::bytecode::write(chunk)?;
    crate::assembly_operands::validate(&chunk.main, "main")?;
    let mut work = analysis::Work::default();
    analysis::Function::build(&chunk.main, "main", &mut work)
}
