use clap::{Args, Parser, Subcommand};
use hvk_tool::{assembly, bytecode};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    version,
    about = "Native Rust HavokScript tools (T6, T7 and T8 PC/PS4)"
)]
struct Cli {
    #[arg(long, value_enum, default_value = "t6-pc", global = true)]
    target: bytecode::Target,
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
        #[arg(long)]
        chunk_path: String,
        /// Enable HavokScript hi/hl hexadecimal integer literal extensions.
        #[arg(long)]
        integer_literals: bool,
    },
    /// Decompile supported T6/T7/T8 bytecode; require an exact recompilation match.
    Decompile {
        #[command(flatten)]
        files: Files,
        #[arg(long)]
        chunk_path: String,
        /// Additional T8 hash preimages, one ASCII identifier per line.
        #[arg(long)]
        hash_names: Option<PathBuf>,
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

fn check_output(files: &Files) -> Result<(), Box<dyn std::error::Error>> {
    let input = fs::canonicalize(&files.input)?;
    if let Ok(output) = fs::canonicalize(&files.output) {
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

fn publish_new(temp: &Path, output: &Path) -> std::io::Result<()> {
    publish_new_with(temp, output, |source, destination| {
        fs::hard_link(source, destination)
    })
}

fn publish_new_with(
    temp: &Path,
    output: &Path,
    link: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    match link(temp, output) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => {
            // create_new preserves no-clobber behavior on FAT/exFAT and shares
            // without hard links. Copying is not atomic on these filesystems.
            let mut input = fs::File::open(temp)?;
            let mut destination = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(output)?;
            let result =
                std::io::copy(&mut input, &mut destination).and_then(|_| destination.sync_all());
            drop(destination);
            if result.is_err() {
                let _ = fs::remove_file(output);
            }
            result
        }
    }
}

fn write_output(files: &Files, bytes: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    check_output(files)?;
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
            publish_new(&temp, &files.output)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(&temp);
    result?;
    Ok(())
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let target = cli.target;
    let files = match &cli.command {
        Command::Disassemble { files, .. }
        | Command::Assemble { files, .. }
        | Command::Compile { files, .. }
        | Command::Decompile { files, .. } => files,
    };
    check_output(files)?;
    match cli.command {
        Command::Disassemble { files, editable } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let chunk = bytecode::read_for_target(&input, target)?;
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
        Command::Decompile {
            files,
            chunk_path,
            hash_names,
        } => {
            let input = read_limited(&files.input, bytecode::MAX_BYTES)?;
            let chunk = bytecode::read_for_target(&input, target)?;
            let names = if let Some(path) = hash_names {
                String::from_utf8(read_limited(&path, bytecode::MAX_BYTES)?)?
                    .lines()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            } else {
                Vec::new()
            };
            let source =
                hvk_tool::decompiler::decompile_with_hash_names(&chunk, &chunk_path, &names)?;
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

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn no_hard_links_falls_back_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("hvk-no-hardlinks-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let _cleanup = Directory(dir.clone());
        let temp = dir.join("temp");
        let output = dir.join("output");
        fs::write(&temp, b"compiled").unwrap();
        let unsupported =
            |_: &Path, _: &Path| Err(std::io::Error::from(std::io::ErrorKind::Unsupported));
        publish_new_with(&temp, &output, unsupported).unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"compiled");
        fs::write(&temp, b"replacement").unwrap();
        assert!(publish_new_with(&temp, &output, unsupported).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"compiled");
    }
}
