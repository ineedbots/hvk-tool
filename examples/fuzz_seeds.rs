//! Generate redistributable fuzz seeds from inline source, never private assets.
use hvk_tool::{assembly, bytecode, compiler::codegen};
use std::{fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .unwrap_or_else(|| "fuzz/corpus".into()),
    );
    for target in ["bytecode", "assembly", "source"] {
        fs::create_dir_all(root.join(target))?;
    }
    let sources = [
        "return 42",
        "local t={1,x=2}; return t",
        "local x=1; return function() return x end",
        "local x=0; for i=1,10 do if i%2==0 then x=x+i end end return x",
        "local function f(a,...) return a,... end return f(1,2)",
        "while x do x=x-1 end repeat x=x+1 until x>2 return x",
        "function t:m(x) self.x=x end return t:m(1)",
    ];
    for (i, source) in sources.iter().enumerate() {
        fs::write(root.join("source").join(i.to_string()), source)?;
        for target in [
            bytecode::Target::Pc,
            bytecode::Target::Xbox360,
            bytecode::Target::Ps4,
        ] {
            let chunk = codegen::compile_for_target(source.as_bytes(), "test.lua", false, target)?;
            let name = format!("{i}-{}", target.name());
            fs::write(root.join("bytecode").join(&name), bytecode::write(&chunk)?)?;
            fs::write(
                root.join("assembly").join(&name),
                assembly::disassemble(&chunk)?,
            )?;
            fs::write(
                root.join("assembly").join(format!("{name}-editable")),
                assembly::disassemble_editable(&chunk)?,
            )?;
        }
    }
    Ok(())
}
