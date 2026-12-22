//! Native decompiler analysis and byte-verified exact source reconstruction.
//! Based on the pinned MIT-licensed T6 Hks decoder/DefUse reference.
pub mod analysis;
pub mod ast;
pub mod instruction;
mod mappings;
pub use mappings::XHashNames;
mod names;
mod recover;
pub mod writer;

use crate::{Result, bytecode::Chunk};

/// Source recovery settings. Existing entry points keep verification enabled.
#[derive(Clone, Copy)]
pub struct DecompileOptions<'a> {
    /// Recompile recovered source and require byte-identical output (default true).
    /// Disabling this does not relax input validation or recovery limits.
    pub verify: bool,
    /// Additional T8 function-identifier preimages.
    pub hash_names: &'a [String],
    /// Optional T8 display map; None uses built-in names.
    pub mappings: Option<&'a XHashNames>,
}

impl Default for DecompileOptions<'_> {
    fn default() -> Self {
        Self {
            verify: true,
            hash_names: &[],
            mappings: None,
        }
    }
}

/// Recover source with optional final recompilation verification.
/// With `verify: false`, returned source has no byte-parity guarantee. Input
/// serialization, logical-path hashes, analysis and recovery are still checked;
/// unsupported constructs still fail. Explicit display maps require T8.
pub fn decompile_with_options(
    chunk: &Chunk,
    chunk_path: &str,
    options: &DecompileOptions<'_>,
) -> Result<String> {
    if options.mappings.is_some() && chunk.target.generation() != crate::bytecode::Generation::T8 {
        return Err(crate::Error::new("hash maps require a T8 target"));
    }
    crate::stack::run(|| {
        decompile_inner(
            chunk,
            chunk_path,
            options.hash_names,
            options.mappings.unwrap_or_else(|| XHashNames::common()),
            options.verify,
        )
    })
}

/// Validate a supported stripped chunk and build control-flow/register-use analysis.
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
    crate::assembly_operands::validate_for_target(&chunk.main, "main", chunk.target)?;
    let mut work = analysis::Work::default();
    analysis::Function::build(&chunk.main, "main", &mut work, chunk.target)
}

/// Recover supported source and require a complete byte-for-byte native roundtrip.
/// Unsupported constructs and mismatches return errors, never approximate Lua.
/// `chunk_path` must be the original logical source path without `@`; a wrong
/// main-function hash fails before recovery. Exactness uses the input target's
/// byte order and field widths. Recovered names need not be the original names.
/// Analysis/recovery limits and constants without an exact supported source
/// representation also return errors. Recompile `hi`/`hl` with integer literals
/// enabled. This function does not write files.
pub fn decompile(chunk: &Chunk, chunk_path: &str) -> Result<String> {
    decompile_with_hash_names(chunk, chunk_path, &[])
}

/// Parse a bounded UTF-8 dictionary, ignoring empty lines and accepting CRLF.
/// Each identifier is checked before allocating its owned copy.
pub fn parse_hash_names(bytes: &[u8]) -> Result<Vec<String>> {
    if bytes.len() > crate::bytecode::MAX_BYTES {
        return Err(crate::Error::new("hash names exceed size limit"));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| crate::Error::new("invalid UTF-8 in hash names"))?;
    let mut names = Vec::new();
    validate_names(text.lines().filter(|line| !line.is_empty()), |name| {
        names.push(name.to_owned())
    })?;
    Ok(names)
}

fn validate_names<'a>(
    names: impl Iterator<Item = &'a str>,
    mut accept: impl FnMut(&str),
) -> Result<()> {
    let mut name_bytes = 0usize;
    for (i, name) in names.enumerate() {
        if i >= crate::bytecode::MAX_ITEMS {
            return Err(crate::Error::new("too many hash names"));
        }
        name_bytes = name_bytes.saturating_add(name.len());
        if name_bytes > crate::bytecode::MAX_BYTES {
            return Err(crate::Error::new("hash names exceed size limit"));
        }
        if name.len() > 1023 || !writer::is_hash_identifier(name.as_bytes()) {
            return Err(crate::Error::new(
                "hash names must be ASCII identifiers of at most 1023 bytes",
            ));
        }
        accept(name);
    }
    Ok(())
}

/// Recover exact source using additional T8 identifier preimages. Each name's
/// XHash is computed internally; supplied names never override hash validation
/// or the final byte-for-byte recompilation check. Case aliases are still solved
/// against the original function-name hashes. Names must be ASCII identifiers.
pub fn decompile_with_hash_names(
    chunk: &Chunk,
    chunk_path: &str,
    hash_names: &[String],
) -> Result<String> {
    decompile_with_options(
        chunk,
        chunk_path,
        &DecompileOptions {
            hash_names,
            ..Default::default()
        },
    )
}

/// Recover byte-verified source using a prevalidated display map. The separate
/// identifier dictionary is used only to reconstruct function identities.
pub fn decompile_with_mappings(
    chunk: &Chunk,
    chunk_path: &str,
    hash_names: &[String],
    mappings: &XHashNames,
) -> Result<String> {
    decompile_with_options(
        chunk,
        chunk_path,
        &DecompileOptions {
            hash_names,
            mappings: Some(mappings),
            ..Default::default()
        },
    )
}

fn decompile_inner(
    chunk: &Chunk,
    chunk_path: &str,
    hash_names: &[String],
    mappings: &XHashNames,
    verify: bool,
) -> Result<String> {
    validate_names(hash_names.iter().map(String::as_str), |_| {})?;
    if !hash_names.is_empty() && chunk.target.generation() != crate::bytecode::Generation::T8 {
        return Err(crate::Error::new("hash names require a T8 target"));
    }
    let identity = crate::hash::source_identity(chunk_path)?;
    let expected_hash =
        crate::hash::function_hash_for_target(&identity, Some("(main chunk)"), chunk.target);
    if chunk.main.hash != Some(expected_hash) {
        return Err(crate::Error::new(
            "chunk path does not reproduce the original main hash",
        ));
    }
    let expected = crate::bytecode::write(chunk)?;
    let analysis = analyze_serializable(chunk)?;
    let program = if hash_names.is_empty() {
        recover::recover(&chunk.main, &analysis, &identity, chunk.target)?
    } else {
        recover::recover_with_hash_names(
            &chunk.main,
            &analysis,
            &identity,
            chunk.target,
            hash_names,
        )?
    };
    let source = writer::write_mapped(
        &program,
        mappings,
        chunk.target.generation() == crate::bytecode::Generation::T8,
    )?;
    if !verify {
        return Ok(source);
    }
    let actual = crate::compiler::codegen::compile_for_target(
        source.as_bytes(),
        chunk_path,
        true,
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
