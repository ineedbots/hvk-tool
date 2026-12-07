use clap::{Args, Parser, Subcommand};
use hvk_tool::{assembly, bytecode};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    version,
    about = "Native Rust T6 HavokScript tools (compiler/decompiler ports in progress)"
)]
struct Cli {
    #[arg(long, default_value = "t6-pc", value_parser = ["t6-pc", "t6-xbox360", "t6-ps4"], global = true)]
    target: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Files {
    input: PathBuf,
    #[arg(short, long)]
    output: PathBuf,
    #[arg(long)]
    force: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Disassemble a stripped T6 chunk into lossless assembly.
    Disassemble {
        #[command(flatten)]
        files: Files,
        /// Emit checked symbolic operands and automatic padding for editing.
        #[arg(long)]
        editable: bool,
    },
    /// Assemble lossless .hvka text into a stripped T6 chunk.
    Assemble {
        #[command(flatten)]
        files: Files,
        /// Check operand references, register ranges, jumps and closure captures.
        #[arg(long)]
        check: bool,
    },
    /// Compile Lua source into stripped T6 bytecode.
    Compile {
        #[command(flatten)]
        files: Files,
        #[arg(long)]
        chunk_path: String,
        /// Enable HavokScript hi/hl hexadecimal integer literal extensions.
        #[arg(long)]
        integer_literals: bool,
    },
    /// Decompile supported T6 bytecode; require an exact recompilation match.
    Decompile {
        #[command(flatten)]
        files: Files,
        #[arg(long)]
        chunk_path: String,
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

fn write_output(files: &Files, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let input = fs::canonicalize(&files.input)?;
    if let Ok(output) = fs::canonicalize(&files.output) {
        if input == output {
            return Err("input and output must be different files".into());
        }
        if !files.force {
            return Err("output already exists; use --force to replace it".into());
        }
    }
    let parent = files
        .output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // create_new avoids following a preexisting temporary file or symlink.
    let (temp, mut file) = (0..100)
        .find_map(|counter| {
            let temp = parent.join(format!(".hvk-tool-{}-{counter}.tmp", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&temp) {
                Ok(file) => Some(Ok((temp, file))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(e)),
            }
        })
        .ok_or("cannot allocate temporary output file")??;
    let result = (|| -> std::io::Result<()> {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        if files.force {
            fs::rename(&temp, &files.output)?;
        } else {
            // Publishing via hard link fails atomically if the destination appeared.
            fs::hard_link(&temp, &files.output)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(&temp);
    result?;
    Ok(())
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let target = bytecode::Target::parse(&cli.target)?;
    match cli.command {
        Command::Disassemble { files, editable } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let chunk = bytecode::read(&input)?;
            if chunk.target != target {
                return Err("input target differs from --target".into());
            }
            let text = if editable {
                assembly::disassemble_editable(&chunk)?
            } else {
                assembly::disassemble(&chunk)?
            };
            write_output(&files, text.as_bytes())?;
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
            write_output(&files, &bytecode::write(&chunk)?)?;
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
            )?;
            write_output(&files, &bytecode::write(&chunk)?)?;
        }
        Command::Decompile { files, chunk_path } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let chunk = bytecode::read(&input)?;
            if chunk.target != target {
                return Err("input target differs from --target".into());
            }
            let source = hvk_tool::decompiler::decompile(&chunk, &chunk_path)?;
            write_output(&files, source.as_bytes())?;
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
