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
        "return function(k) return (nil and (k <= 1)) or h end",
        "return function(a,b) a={x=1} or out E.g() end",
        "return function(a,b) a={1,2} and out E.g() end",
        "return function(a,b) local t={x=1} a=t or out E.g() end",
        "repeat break until true repeat break until true repeat break until true",
        "return function(n) for i=1,n do local v=f(i) if not v or v<Limit then break end g(v) end end",
        "return function() return outer() and not (not a() or not b() or c()) end",
        "return function(o) local x=0, not P.enabled and get(o:read()) o.list:find({value=x},nil,false,nil) end",
        "return function(xs,limit,cutoff) local index=1 for k,v in pairs(xs) do if limit<k or v.p>cutoff then break else index=k end end return index end",
        "return function(x,y,b) local a=x==y a=b and a return a end",
        "return function(x) local a=true if f() then a=not E.flag and g(x or E.x) end return a end",
        "return function(o) local flag=G.methods.check() o.value=flag and (o.value or false) end",
        "return function() if f() or 0<(g() or 0) then h() else k() end end",
        "return function() return a() and b() and not (c() or not d()) end",
        "local t={1,x=2}; return t",
        "local x=1; return function() return x end",
        "local x=0; for i=1,10 do if i%2==0 then x=x+i end end return x",
        "local function f(a,...) return a,... end return f(1,2)",
        "while x do x=x-1 end repeat x=x+1 until x>2 return x",
        "function t:m(x) self.x=x end return t:m(1)",
        "local x=f() return x and x.field",
        "local m=f() local v=g(m) if v==0 then v=1 else v=0 end h(m,v)",
        "return function(o,k,x) if not o.callbacks[k] or not o.callbacks[k](o,{field=x}) then o:remove(k) end end",
        "return function(x) return (A.flag or A.flag2) and x or '$white' end",
        "return function(o,k,event) for i=1,3 do local name='slot'..i local m=o:get(k,name..'.item') if m then local v=E.get(m) if event and v==event then return name end end end end",
    ];
    for (i, source) in sources.iter().enumerate() {
        fs::write(root.join("source").join(i.to_string()), source)?;
        for target in [
            bytecode::Target::Pc,
            bytecode::Target::Xbox360,
            bytecode::Target::Ps4,
            bytecode::Target::T7Pc,
            bytecode::Target::T8Pc,
            bytecode::Target::T8Ps4,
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
    for (i, source) in [
        r#"return @Engine, @"ui.example", 0xffffffffffffffffxh"#,
        "require 'ui.example'",
        "return 0xffffffffhi, 0x123456789abcdef0hl",
    ]
    .iter()
    .enumerate()
    {
        let name = format!("t8-source-{i}");
        fs::write(root.join("source").join(&name), source)?;
        let chunk = codegen::compile_for_target(
            source.as_bytes(),
            "test.lua",
            true,
            bytecode::Target::T8Pc,
        )?;
        fs::write(root.join("bytecode").join(&name), bytecode::write(&chunk)?)?;
        fs::write(
            root.join("assembly").join(&name),
            assembly::disassemble_editable(&chunk)?,
        )?;
    }
    let captures: Vec<_> = (0..88).map(|i| format!("v{i}")).collect();
    let captures = format!(
        "local {} return function() return {} end",
        captures.join(","),
        captures.join(",")
    );
    let methods: String = (0..140)
        .map(|i| format!("o:method{i}('value{i}');"))
        .collect();
    let methods = format!("return function(o) {methods} end");
    for (i, source) in [
        "return function(a,b) return a << b, a >> 3, 4 & b, a | b end",
        "return -3.75 >> 1.9, 1 << -1, 1e40 & 1",
        "local function OriginalName(a) return function(b) return a | b & 3 end end return OriginalName",
        "return function(a,b,c) return a .. b << c, a << b .. c end",
    ].into_iter().map(str::to_owned).chain([captures, methods]).enumerate() {
        let name = format!("t7-source-{i}");
        fs::write(root.join("source").join(&name), &source)?;
        let chunk = codegen::compile_for_target(source.as_bytes(), "test.lua", false, bytecode::Target::T7Pc)?;
        fs::write(root.join("bytecode").join(&name), bytecode::write(&chunk)?)?;
        fs::write(root.join("assembly").join(&name), assembly::disassemble_editable(&chunk)?)?;
    }
    // Synthetic wire-format seed, not canonical compiler output. Include all
    // physical values so shifted T7 names, modes and unknown words get replayed.
    let t7 = bytecode::Chunk {
        target: bytecode::Target::T7Pc,
        types: vec![],
        main: bytecode::Prototype {
            upvalues: 0,
            parameters: 0,
            vararg: 2,
            max_stack: 2,
            code_padding: vec![b'_'],
            code: (0..128u32).map(|op| op << 25).collect(),
            constants: vec![],
            hash: None,
            children: vec![],
        },
    };
    fs::write(root.join("bytecode/t7-physical"), bytecode::write(&t7)?)?;
    fs::write(
        root.join("assembly/t7-physical"),
        assembly::disassemble(&t7)?,
    )?;
    // Hand-authored semantic fixtures; still not a compiler-parity oracle.
    for (name, text) in [
        (
            "bitwise",
            ".hvk 1 t7-pc\n.prototype 0 0 2 4\n.padding auto\n.code\nLOADK R0 K0\nLOADK R1 K1\nSHIFT_LEFT R2 R0 K1\nSHIFT_RIGHT_BK R2 K0 R1\nBITWISE_AND R2 R0 R1\nBITWISE_OR_BK R2 K0 K1\nRETURN R2 2 0\n.constants\nnumber 0x3f800000\nnumber 0x40000000\n.hash none\n.children\n.end\n",
        ),
        (
            "cache",
            ".hvk 1 t7-pc\n.prototype 0 0 2 2\n.padding auto\n.code\nGETGLOBAL_MEM R0 K0\nGETFIELD_MM R1 R0 K1\nDATA 0 0\nDATA 0 0\nRETURN R1 2 0\n.constants\nstring 456e67696e6500\nstring 7800\n.hash none\n.children\n.end\n",
        ),
        (
            "closure",
            ".hvk 1 t7-pc\n.prototype 0 0 2 2\n.padding auto\n.code\nLOADBOOL R0 1 0\nCLOSURE R1 P0\nDATA 1 0\nRETURN R1 2 0\n.constants\n.hash none\n.children\n.prototype 1 0 0 2\n.padding auto\n.code\nGETUPVAL R0 U0 0\nRETURN R0 2 0\nRETURN R0 1 0\n.constants\n.hash none\n.children\n.end\n.end\n",
        ),
    ] {
        let chunk = assembly::assemble_checked(text)?;
        fs::write(
            root.join("bytecode").join(format!("t7-{name}")),
            bytecode::write(&chunk)?,
        )?;
        fs::write(root.join("assembly").join(format!("t7-{name}")), text)?;
    }
    Ok(())
}
