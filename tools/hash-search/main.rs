//! Offline T8 identifier research. GPU dependencies are optional and never used by hvk-tool.
#[cfg(feature = "gpu")]
mod alias;
#[cfg(feature = "gpu")]
mod gpu;
mod search;

use clap::{Parser, Subcommand, ValueEnum};
use hvk_tool::bytecode::{self, Constant, Prototype, Target};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(about = "Offline T8 XHash preimage inventory and CPU/OpenCL candidate search")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum Backend {
    Cpu,
    Gpu,
}

#[derive(Subcommand)]
enum Command {
    /// Construct a hash-equivalent identifier alias, using a bounded GPU meet-in-the-middle search.
    Alias {
        #[arg(long)]
        hash: String,
        /// Required ASCII byte sum modulo 32 from the function-name hash.
        #[arg(long, value_parser = clap::value_parser!(u32).range(0..=31))]
        sum_mod32: u32,
        #[arg(long, default_value = "hvk_alias_")]
        prefix: String,
        /// GPU table uses 12 * 2^(left_bits+1) bytes; 28 needs 6 GiB.
        #[arg(long, default_value_t = 27, value_parser = clap::value_parser!(u32).range(1..=28))]
        left_bits: u32,
        #[arg(long, default_value_t = 35, value_parser = clap::value_parser!(u32).range(1..=50))]
        right_bits: u32,
        #[arg(long, default_value_t = 0)]
        start: u64,
        #[arg(long, default_value_t = 4_294_967_296)]
        limit: u64,
        #[arg(long, default_value_t = 120, value_parser = clap::value_parser!(u32).range(1..=3600))]
        seconds: u32,
        #[arg(long, default_value = "")]
        device: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Inventory ALL XHash constants (a superset of unresolved function keys).
    Inventory {
        /// Compiled chunks or directories, recursively scanned for .lua/.luac.
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Additional source/dictionary files or directories to extract identifier candidates.
        #[arg(long)]
        text: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        /// Maximum ranked words in words.txt; all complete names remain in names.txt.
        #[arg(long, default_value_t = 512, value_parser = clap::value_parser!(u32).range(1..=100000))]
        word_limit: u32,
    },
    /// Hash complete names and/or indexed combinations of lowercase words.
    Search {
        /// Search asset paths instead of identifiers; normalize backslashes to slashes.
        #[arg(long)]
        paths: bool,
        /// Hex hashes, one per line; trailing tab-separated context is accepted.
        #[arg(long)]
        targets: PathBuf,
        /// Complete candidate identifiers, one per line.
        #[arg(long)]
        names: Option<PathBuf>,
        /// Words, one per line. Deduplicated and sorted before indexing.
        #[arg(long)]
        words: Option<PathBuf>,
        #[arg(long, default_value_t = 2, value_parser = clap::value_parser!(u32).range(1..=8))]
        parts: u32,
        #[arg(long, default_value = "")]
        separator: String,
        #[arg(long, default_value = "")]
        prefix: String,
        #[arg(long, default_value = "")]
        suffix: String,
        /// Combination index to begin at; enables bounded, reproducible continuation.
        #[arg(long, default_value_t = 0)]
        start: u64,
        /// Maximum combinations this invocation will test (complete names are separate).
        #[arg(long, default_value_t = 100_000_000)]
        limit: u64,
        #[arg(long, value_enum, default_value = "cpu")]
        backend: Backend,
        /// Case-insensitive substring of the OpenCL GPU name.
        #[arg(long, default_value = "")]
        device: String,
        #[arg(long, default_value_t = 1_048_576, value_parser = clap::value_parser!(u32).range(1..=16777216))]
        batch: u32,
        /// Output names, directly usable by hvk-tool decompile --hash-names.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// List available OpenCL GPU devices (requires --features gpu).
    Devices,
}

fn identifier(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= 1023
        && (bytes[0].is_ascii_alphabetic() || bytes[0] == b'_')
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn asset_path(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= 1023
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b"_./-".contains(b))
        && !bytes.starts_with(b"/")
        && bytes
            .split(|b| *b == b'/')
            .all(|s| !s.is_empty() && s != b"." && s != b"..")
}

fn files(path: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) -> Result<()> {
    if path.is_file() {
        out.push(path.to_owned());
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let path = entry.path();
        if ty.is_symlink() {
            continue;
        }
        if ty.is_dir() {
            files(&path, extensions, out)?;
        } else if path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| extensions.iter().any(|e| s.eq_ignore_ascii_case(e)))
        {
            out.push(path);
        }
    }
    Ok(())
}

fn collect(bytes: &[u8], names: &mut BTreeSet<String>, words: &mut BTreeMap<String, u64>) {
    for token in bytes.split(|b| !b.is_ascii_alphanumeric() && *b != b'_') {
        if !identifier(token) {
            continue;
        }
        names.insert(String::from_utf8(token.to_vec()).unwrap());
        let mut start = 0;
        for i in 0..=token.len() {
            let boundary = i == token.len()
                || token[i] == b'_'
                || (i > start
                    && token[i].is_ascii_uppercase()
                    && (token[i - 1].is_ascii_lowercase()
                        || token.get(i + 1).is_some_and(u8::is_ascii_lowercase)));
            if boundary {
                if (2..=32).contains(&(i - start))
                    && token[start..i].iter().all(u8::is_ascii_alphabetic)
                {
                    *words
                        .entry(String::from_utf8(token[start..i].to_ascii_lowercase()).unwrap())
                        .or_default() += 1;
                }
                start = if i < token.len() && token[i] == b'_' {
                    i + 1
                } else {
                    i
                };
            }
        }
    }
}

struct Inventory {
    hashes: BTreeSet<u64>,
    names: BTreeSet<String>,
    words: BTreeMap<String, u64>,
    occurrences: String,
    functions: String,
}

impl Inventory {
    fn prototype(&mut self, p: &Prototype, file: &str, path: &str) {
        self.functions.push_str(&format!(
            "{file}\t{path}\t0x{:08x}\t{}\n",
            p.hash.unwrap_or(0),
            p.parameters
        ));
        for (i, c) in p.constants.iter().enumerate() {
            match c {
                Constant::XHash(h) => {
                    self.hashes.insert(*h);
                    self.occurrences
                        .push_str(&format!("0x{h:016x}\t{file}\t{path}\t{i}\n"));
                }
                Constant::String(Some(s)) => collect(s, &mut self.names, &mut self.words),
                _ => (),
            }
        }
        for (i, child) in p.children.iter().enumerate() {
            self.prototype(child, file, &format!("{path}.{i}"));
        }
    }
}

fn inventory(
    inputs: Vec<PathBuf>,
    text: Vec<PathBuf>,
    output: PathBuf,
    word_limit: u32,
) -> Result<()> {
    if output.exists() {
        return Err("inventory output directory already exists; choose a new directory".into());
    }
    let mut chunks = vec![];
    for path in inputs {
        files(&path, &["lua", "luac"], &mut chunks)?;
    }
    chunks.sort();
    chunks.dedup();
    if chunks.is_empty() {
        return Err("no compiled chunks found".into());
    }
    let mut inv = Inventory {
        hashes: BTreeSet::new(),
        names: BTreeSet::new(),
        words: BTreeMap::new(),
        occurrences: "hash\tfile\tprototype\tconstant\n".into(),
        functions: "file\tprototype\tfunction_hash\tparameters\n".into(),
    };
    for path in &chunks {
        if fs::metadata(path)?.len() > bytecode::MAX_BYTES as u64 {
            return Err("chunk exceeds size limit".into());
        }
        let chunk = bytecode::read_for_target(&fs::read(path)?, Target::T8Ps4)?;
        let file = path.to_string_lossy();
        if file.contains(['\t', '\n', '\r']) {
            return Err("input path cannot contain tabs or newlines".into());
        }
        inv.prototype(&chunk.main, &file, "main");
    }
    let mut texts = vec![];
    for path in text {
        files(
            &path,
            &[
                "lua", "csv", "txt", "tsv", "gsc", "csc", "h", "hpp", "cpp", "md",
            ],
            &mut texts,
        )?;
    }
    texts.sort();
    texts.dedup();
    for path in texts {
        if fs::metadata(&path)?.len() > bytecode::MAX_BYTES as u64 {
            return Err(format!("text exceeds size limit: {}", path.display()).into());
        }
        collect(&fs::read(path)?, &mut inv.names, &mut inv.words);
    }
    let mut ranked: Vec<_> = inv.words.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    fs::create_dir_all(&output)?;
    fs::write(
        output.join("targets.txt"),
        inv.hashes
            .iter()
            .map(|h| format!("0x{h:016x}\n"))
            .collect::<String>(),
    )?;
    fs::write(
        output.join("names.txt"),
        inv.names
            .iter()
            .map(|s| format!("{s}\n"))
            .collect::<String>(),
    )?;
    fs::write(
        output.join("words.txt"),
        ranked
            .iter()
            .take(word_limit as usize)
            .map(|(s, _)| format!("{s}\n"))
            .collect::<String>(),
    )?;
    fs::write(output.join("hashes.tsv"), inv.occurrences)?;
    fs::write(output.join("functions.tsv"), inv.functions)?;
    println!(
        "{} chunks; {} unique XHash targets (all constants, not just unresolved names); {} names; {} ranked words",
        chunks.len(),
        inv.hashes.len(),
        inv.names.len(),
        ranked.len().min(word_limit as usize)
    );
    Ok(())
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::Alias {
            hash,
            sum_mod32,
            prefix,
            left_bits,
            right_bits,
            start,
            limit,
            seconds,
            device,
            output,
        } => {
            #[cfg(feature = "gpu")]
            {
                let hash = u64::from_str_radix(hash.strip_prefix("0x").unwrap_or(&hash), 16)?;
                let plan = alias::Plan::calibrate(hash, sum_mod32, prefix, left_bits, right_bits)?;
                hvk_tool::output::publish(&output, false, |output| {
                    if let Some(name) = alias::search(&plan, start, limit, seconds, &device)? {
                        writeln!(output, "{name}")?;
                        println!("0x{hash:016x}\t{name}");
                    }
                    Ok(())
                })
            }
            #[cfg(not(feature = "gpu"))]
            {
                let _ = (
                    hash, sum_mod32, prefix, left_bits, right_bits, start, limit, seconds, device,
                    output,
                );
                Err("alias construction requires --features gpu".into())
            }
        }
        Command::Inventory {
            inputs,
            text,
            output,
            word_limit,
        } => inventory(inputs, text, output, word_limit),
        Command::Devices => {
            #[cfg(feature = "gpu")]
            {
                for name in gpu::devices()? {
                    println!("{name}");
                }
                Ok(())
            }
            #[cfg(not(feature = "gpu"))]
            {
                Err("GPU support is disabled; build with -p hvk-dev-tools --features gpu".into())
            }
        }
        Command::Search {
            paths,
            targets,
            names,
            words,
            parts,
            separator,
            prefix,
            suffix,
            start,
            limit,
            backend,
            device,
            batch,
            output,
        } => {
            if names.is_none() && words.is_none() {
                return Err("provide --names and/or --words".into());
            }
            #[cfg(not(feature = "gpu"))]
            if matches!(backend, Backend::Gpu) && words.is_some() {
                return Err("GPU support is disabled; build with --features gpu".into());
            }
            let target_text = fs::read_to_string(targets)?;
            let targets: BTreeSet<u64> = target_text
                .lines()
                .filter(|s| !s.trim().is_empty())
                .map(|s| {
                    let hash = s.split_whitespace().next().unwrap();
                    u64::from_str_radix(hash.strip_prefix("0x").unwrap_or(hash), 16)
                })
                .collect::<std::result::Result<_, _>>()?;
            if targets.is_empty() {
                return Err("no targets".into());
            }
            let plan = if let Some(path) = words {
                let words: BTreeSet<String> = fs::read_to_string(path)?
                    .lines()
                    .map(|s| s.to_ascii_lowercase())
                    .collect();
                let constructor = if paths {
                    search::Plan::paths
                } else {
                    search::Plan::new
                };
                let plan = constructor(
                    words.into_iter().collect(),
                    parts,
                    prefix,
                    suffix,
                    separator,
                )?;
                let end = start
                    .checked_add(limit)
                    .ok_or("search range overflow")?
                    .min(plan.total);
                if start > plan.total {
                    return Err("start exceeds combination space".into());
                }
                Some((plan, end))
            } else {
                None
            };
            hvk_tool::output::publish(&output, false, |output| {
                let mut found = BTreeSet::new();
                let mut emit = |name: String| -> Result<()> {
                    let h = hvk_tool::hash::xhash(name.as_bytes());
                    if !(if paths {
                        asset_path(name.as_bytes())
                    } else {
                        identifier(name.as_bytes())
                    }) || !targets.contains(&h)
                    {
                        return Err("candidate failed independent CPU hash verification".into());
                    }
                    if found.insert(name.clone()) {
                        writeln!(output, "{name}")?;
                        println!("0x{h:016x}\t{name}");
                    }
                    Ok(())
                };
                if let Some(path) = names {
                    let mut tested = 0u64;
                    for name in fs::read_to_string(path)?.lines() {
                        let normalized;
                        let name = if paths {
                            normalized = name.replace('\\', "/");
                            normalized.as_str()
                        } else {
                            name
                        };
                        if name.is_empty() {
                            continue;
                        }
                        if !(if paths {
                            asset_path(name.as_bytes())
                        } else {
                            identifier(name.as_bytes())
                        }) {
                            return Err("invalid identifier or asset path in names file".into());
                        }
                        tested += 1;
                        if targets.contains(&hvk_tool::hash::xhash(name.as_bytes())) {
                            emit(name.to_owned())?;
                        }
                    }
                    eprintln!("Complete names tested: {tested}");
                }
                if let Some((plan, end)) = plan {
                    eprintln!(
                        "Combination space: {}; testing [{start}, {end}); next index {end}",
                        plan.total
                    );
                    let now = std::time::Instant::now();
                    match backend {
                        Backend::Cpu => search::cpu(&plan, &targets, start..end, &mut emit)?,
                        Backend::Gpu => {
                            #[cfg(feature = "gpu")]
                            gpu::search(&plan, &targets, start..end, &device, batch, &mut emit)?;
                            #[cfg(not(feature = "gpu"))]
                            {
                                let _ = (device, batch);
                                return Err(
                                    "GPU support is disabled; build with --features gpu".into()
                                );
                            }
                        }
                    }
                    eprintln!(
                        "{} combinations in {:.3}s ({:.2} million/s)",
                        end - start,
                        now.elapsed().as_secs_f64(),
                        (end - start) as f64 / now.elapsed().as_secs_f64() / 1e6
                    );
                }
                eprintln!(
                    "Verified candidate names: {}. Function-name hashes and full byte parity still require decompilation.",
                    found.len()
                );
                Ok(())
            })
        }
    }
}

fn main() -> std::process::ExitCode {
    match run(Cli::parse()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("t8-hash-search: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identifiers_and_camel_words() {
        assert!(asset_path(b"ui/pc/menu-name.lua"));
        assert!(!asset_path(b"../ui/menu.lua"));
        assert!(!asset_path(b"ui//menu.lua"));
        let mut names = BTreeSet::new();
        let mut words = BTreeMap::new();
        collect(
            b"GetPlayerLoadout UIModel player_role 99abc",
            &mut names,
            &mut words,
        );
        assert!(names.contains("GetPlayerLoadout"));
        assert!(!names.contains("99abc"));
        for word in ["get", "player", "loadout", "ui", "model", "role"] {
            assert!(words.contains_key(word), "{word}");
        }
    }

    #[test]
    fn inventory_to_verified_names() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "hvk-hash-search-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&root)?;
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let chunk = hvk_tool::compiler::codegen::compile_for_target(
            b"return @GetPlayerRole, function() return @AnotherName end",
            "test.lua",
            false,
            Target::T8Ps4,
        )?;
        let input = root.join("test.lua");
        fs::write(&input, bytecode::write(&chunk)?)?;
        let reference = root.join("reference.txt");
        fs::write(&reference, "GetPlayerRole AnotherName UnrelatedName")?;
        let output = root.join("inventory");
        inventory(vec![input], vec![reference], output.clone(), 10)?;
        assert_eq!(
            fs::read_to_string(output.join("targets.txt"))?
                .lines()
                .count(),
            2
        );
        assert!(fs::read_to_string(output.join("functions.tsv"))?.contains("main.0"));
        let found = root.join("found.txt");
        let cli = || Cli {
            command: Command::Search {
                paths: false,
                targets: output.join("targets.txt"),
                names: Some(output.join("names.txt")),
                words: None,
                parts: 2,
                separator: String::new(),
                prefix: String::new(),
                suffix: String::new(),
                start: 0,
                limit: 0,
                backend: Backend::Cpu,
                device: String::new(),
                batch: 1,
                output: found.clone(),
            },
        };
        let mut invalid = cli();
        if let Command::Search { words, start, .. } = &mut invalid.command {
            *words = Some(output.join("words.txt"));
            *start = u64::MAX;
        }
        assert!(run(invalid).is_err());
        assert!(!found.exists());
        let names_path = output.join("names.txt");
        let saved = fs::read(&names_path)?;
        fs::write(&names_path, b"GetPlayerRole\ninvalid name\n")?;
        assert!(run(cli()).is_err());
        assert!(!found.exists());
        assert!(
            !fs::read_dir(&root)?
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        );
        fs::write(names_path, saved)?;
        run(cli())?;
        let names = fs::read_to_string(&found)?;
        assert_eq!(
            names.lines().collect::<BTreeSet<_>>(),
            BTreeSet::from(["AnotherName", "GetPlayerRole"])
        );
        assert!(run(cli()).is_err());
        assert_eq!(fs::read_to_string(found)?, names);
        Ok(())
    }
}
