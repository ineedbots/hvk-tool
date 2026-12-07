//! Measure exact native source recovery on a fastfile-organized local game dump.
use hvk_tool::{bytecode, compiler, decompiler};
use std::{collections::BTreeMap, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 2 {
        return Err("usage: decompiler_corpus DUMP_ROOT REPORT.tsv".into());
    }
    let root = PathBuf::from(&args[0]);
    let mut dirs = vec![root.clone()];
    let mut files = vec![];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                dirs.push(path);
            } else if file_type.is_file() && path.extension().is_some_and(|e| e == "lua") {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut totals = BTreeMap::new();
    let mut report = "file\tstatus\tdetail\n".to_owned();
    for path in files {
        let bytes = fs::read(&path)?;
        if !bytes.starts_with(b"\x1bLua") {
            continue;
        }
        let relative = path.strip_prefix(&root)?;
        let logical = relative
            .components()
            .skip(1)
            .collect::<PathBuf>()
            .to_string_lossy()
            .replace('\\', "/");
        let result = bytecode::read(&bytes).and_then(|chunk| {
            let source = decompiler::decompile(&chunk, &logical)?;
            let rebuilt = compiler::codegen::compile_for_target(
                source.as_bytes(),
                &logical,
                false,
                chunk.target,
            )?;
            if bytecode::write(&rebuilt)? != bytes {
                return Err(hvk_tool::Error::new(
                    "recompiled output differs from the original file bytes",
                ));
            }
            Ok(source)
        });
        let (status, detail) = match result {
            Ok(_) => ("exact", String::new()),
            Err(e) => ("not-recovered", e.to_string()),
        };
        *totals.entry(status).or_insert(0usize) += 1;
        report.push_str(&format!(
            "{}\t{status}\t{}\n",
            relative.to_string_lossy().replace('\\', "/"),
            detail.replace(['\n', '\r', '\t'], " ")
        ));
    }
    fs::write(&args[1], report)?;
    println!("{totals:?}");
    Ok(())
}
