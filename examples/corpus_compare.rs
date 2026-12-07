//! Compare a fastfile-organized source tree against an external game dump.
use hvk_tool::{bytecode, compiler::codegen};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn files(root: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            files(&path, out)?;
        } else if file_type.is_file() && path.extension().is_some_and(|e| e == "lua") {
            out.push(path);
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() != 3 {
        return Err("usage: corpus_compare SOURCE_ROOT DUMP_ROOT REPORT.tsv".into());
    }
    let source_root = Path::new(&args[0]);
    let dump_root = Path::new(&args[1]);
    let mut sources = vec![];
    files(source_root, &mut sources)?;
    sources.sort();
    let mut report = String::from("file\tstatus\tdetail\n");
    let mut totals = std::collections::BTreeMap::new();
    for source in sources {
        let relative = source.strip_prefix(source_root)?;
        let logical = relative
            .components()
            .skip(1)
            .collect::<PathBuf>()
            .to_string_lossy()
            .replace('\\', "/");
        let target = dump_root.join(relative);
        let (status, detail) = if !target.is_file() {
            ("missing", String::new())
        } else {
            let expected_bytes = fs::read(&target)?;
            match bytecode::read(&expected_bytes) {
                Err(e) => ("invalid-target", e.to_string()),
                Ok(expected) => match codegen::compile(&fs::read(&source)?, &logical) {
                    Err(e) => ("compile-error", e.to_string()),
                    Ok(actual) => {
                        let bytes = bytecode::write(&actual)?;
                        if bytes == expected_bytes {
                            ("exact", String::new())
                        } else {
                            (
                                "different",
                                format!(
                                    "{:?}",
                                    bytecode::compare::first_difference(&expected, &actual)
                                ),
                            )
                        }
                    }
                },
            }
        };
        *totals.entry(status).or_insert(0usize) += 1;
        report.push_str(&format!(
            "{}\t{}\t{}\n",
            relative.to_string_lossy().replace('\\', "/"),
            status,
            detail.replace(['\n', '\r', '\t'], " ")
        ));
    }
    fs::write(&args[2], report)?;
    println!("{totals:?}");
    if totals.get("exact").copied().unwrap_or(0) == 0
        || totals
            .keys()
            .any(|status| !matches!(*status, "exact" | "missing"))
    {
        return Err("corpus comparison failed; see report".into());
    }
    Ok(())
}
