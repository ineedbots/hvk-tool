//! Explicit source recompilation checks shared by all generation regressions.
use hvk_tool::{
    bytecode::{self, Chunk, Target},
    compiler::codegen,
    decompiler,
};

pub fn exact_source(chunk: &Chunk, logical: &str) -> hvk_tool::Result<String> {
    exact_source_with_hash_names(chunk, logical, &[])
}

pub fn exact_source_with_hash_names(
    chunk: &Chunk,
    logical: &str,
    names: &[String],
) -> hvk_tool::Result<String> {
    let source = decompiler::decompile_with_hash_names(chunk, logical, names)?;
    let rebuilt = codegen::compile_for_target(source.as_bytes(), logical, false, chunk.target)?;
    assert_eq!(
        bytecode::write(&rebuilt)?,
        bytecode::write(chunk)?,
        "{logical} recompile"
    );
    Ok(source)
}

pub fn assert_exact(source: &str, logical: &str, target: Target) -> Chunk {
    let chunk = codegen::compile_for_target(source.as_bytes(), logical, false, target).unwrap();
    exact_source(&chunk, logical).unwrap_or_else(|e| panic!("{target:?}: {source}: {e}"));
    chunk
}
