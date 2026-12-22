use clap::{Args, Parser, Subcommand};
use hvk_tool::{assembly, bytecode};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    version,
    about = "Native Rust HavokScript tools (T6, T7 and T8 PC/PS4)"
)]
struct Cli {
    /// Game and platform profile for both reading and writing.
    #[arg(long, value_enum, default_value = "t6-pc", global = true)]
    target: bytecode::Target,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Files {
    /// Source, bytecode or assembly file to read.
    input: PathBuf,
    /// Destination file.
    #[arg(short, long)]
    output: PathBuf,
    /// Replace an existing destination while protecting input files.
    #[arg(long)]
    force: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Disassemble a stripped T6, T7 or T8 PC/PS4 chunk into lossless assembly.
    Disassemble {
        #[command(flatten)]
        files: Files,
        /// Emit checked symbolic operands and automatic padding for editing.
        #[arg(long)]
        editable: bool,
    },
    /// Assemble lossless .hvka text into a stripped T6, T7 or T8 PC/PS4 chunk.
    Assemble {
        #[command(flatten)]
        files: Files,
        /// Check operand references, register ranges, jumps and closure captures.
        #[arg(long)]
        check: bool,
    },
    /// Compile Lua source into stripped T6, T7 or T8 PC/PS4 bytecode.
    Compile {
        #[command(flatten)]
        files: Files,
        /// Original logical Lua path without the leading @, used for function hashes.
        #[arg(long)]
        chunk_path: String,
        /// Enable HavokScript hi/hl hexadecimal integer literal extensions.
        #[arg(long)]
        integer_literals: bool,
    },
    /// Decompile supported T6/T7/T8 bytecode; verify exact recompilation by default.
    Decompile {
        #[command(flatten)]
        files: Files,
        /// Original logical Lua path without the leading @, used for function hashes.
        #[arg(long)]
        chunk_path: String,
        /// Additional T8 hash preimages, one ASCII identifier per line.
        #[arg(long)]
        hash_names: Option<PathBuf>,
        /// T8 display mappings, one hexadecimal hash and name separated by a comma per line.
        #[arg(long)]
        hash_map: Option<PathBuf>,
        /// Keep T8 display hashes numeric, including built-in names.
        #[arg(long, conflicts_with = "hash_map")]
        no_hash_map: bool,
        /// Skip final recompilation and byte comparison; output is unverified.
        #[arg(long)]
        no_verify: bool,
    },
}

fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    use std::io::Read;
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > limit as u64 {
        return Err("input exceeds size limit".into());
    }
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("input exceeds size limit".into());
    }
    Ok(bytes)
}

fn check_output(
    files: &Files,
    dictionaries: &[Option<&Path>],
) -> Result<(), Box<dyn std::error::Error>> {
    let input = fs::canonicalize(&files.input)?;
    if let Ok(output) = fs::canonicalize(&files.output) {
        for dictionary in dictionaries.iter().flatten() {
            if fs::canonicalize(dictionary)? == output {
                return Err("input and output must be different files".into());
            }
        }
        if input == output {
            return Err("input and output must be different files".into());
        }
        if !files.force {
            return Err("output already exists; use --force to replace it".into());
        }
    }
    if !files.force && fs::symlink_metadata(&files.output).is_ok() {
        return Err("output already exists; use --force to replace it".into());
    }
    Ok(())
}

fn write_output(
    files: &Files,
    dictionaries: &[Option<&Path>],
    bytes: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    check_output(files, dictionaries)?;
    hvk_tool::output::publish(
        &files.output,
        files.force,
        |file| Ok(file.write_all(bytes)?),
    )
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let target = cli.target;
    let files = match &cli.command {
        Command::Disassemble { files, .. }
        | Command::Assemble { files, .. }
        | Command::Compile { files, .. }
        | Command::Decompile { files, .. } => files,
    };
    let dictionaries: &[Option<&Path>] = match &cli.command {
        Command::Decompile {
            hash_names,
            hash_map,
            ..
        } => &[hash_names.as_deref(), hash_map.as_deref()],
        _ => &[],
    };
    check_output(files, dictionaries)?;
    match cli.command {
        Command::Disassemble { files, editable } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let chunk = bytecode::read_for_target(&input, target)?;
            let text = if editable {
                assembly::disassemble_editable(&chunk)?
            } else {
                assembly::disassemble(&chunk)?
            };
            write_output(&files, &[], text.as_bytes())?;
        }
        Command::Assemble { files, check } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let text = std::str::from_utf8(&input)?;
            let chunk = if check {
                assembly::assemble_checked(text)?
            } else {
                assembly::assemble(text)?
            };
            if chunk.target != target {
                return Err("assembly target differs from --target".into());
            }
            write_output(&files, &[], &bytecode::write(&chunk)?)?;
        }
        Command::Compile {
            files,
            chunk_path,
            integer_literals,
        } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let chunk = hvk_tool::compiler::codegen::compile_for_target(
                &input,
                &chunk_path,
                integer_literals,
                target,
            )
            .map_err(|error| format!("source compilation failed: {error}"))?;
            write_output(&files, &[], &bytecode::write(&chunk)?)?;
        }
        Command::Decompile {
            files,
            chunk_path,
            hash_names,
            hash_map,
            no_hash_map,
            no_verify,
        } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let chunk = bytecode::read_for_target(&input, target)?;
            let names = if let Some(path) = &hash_names {
                hvk_tool::decompiler::parse_hash_names(&read_limited(path, bytecode::MAX_BYTES)?)?
            } else {
                Vec::new()
            };
            let mappings = if no_hash_map {
                Some(hvk_tool::decompiler::XHashNames::default())
            } else if let Some(path) = &hash_map {
                Some(hvk_tool::decompiler::XHashNames::parse(&read_limited(
                    path,
                    bytecode::MAX_BYTES,
                )?)?)
            } else {
                None
            };
            let source = hvk_tool::decompiler::decompile_with_options(
                &chunk,
                &chunk_path,
                &hvk_tool::decompiler::DecompileOptions {
                    verify: !no_verify,
                    hash_names: &names,
                    mappings: mappings.as_ref(),
                },
            )?;
            write_output(
                &files,
                &[hash_names.as_deref(), hash_map.as_deref()],
                source.as_bytes(),
            )?;
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    if let Err(error) = run(cli) {
        eprintln!("hvk-tool: {error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_targets_accept_canonical_names_before_or_after_subcommands() {
        use clap::ValueEnum;
        let command = [
            "compile",
            "input.lua",
            "-o",
            "output.luac",
            "--chunk-path",
            "test.lua",
        ];
        let cli = Cli::try_parse_from(std::iter::once("hvk-tool").chain(command)).unwrap();
        assert_eq!(cli.target, bytecode::Target::Pc);
        for &target in bytecode::Target::value_variants() {
            for args in [
                ["hvk-tool", "--target", target.name()]
                    .into_iter()
                    .chain(command)
                    .collect::<Vec<_>>(),
                std::iter::once("hvk-tool")
                    .chain(command)
                    .chain(["--target", target.name()])
                    .collect(),
            ] {
                assert_eq!(Cli::try_parse_from(args).unwrap().target, target);
            }
        }
        for invalid in ["pc", "t6-PC", "t6-xenon", "t6-pc ", ""] {
            let error =
                Cli::try_parse_from(["hvk-tool", "--target", invalid].into_iter().chain(command))
                    .err()
                    .unwrap();
            assert_eq!(error.kind(), clap::error::ErrorKind::InvalidValue);
        }
    }
}
