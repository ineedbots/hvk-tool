use hvk_tool::{bytecode, compiler::codegen, decompiler};

fn roundtrip(source: &str) {
    let target = codegen::compile(source.as_bytes(), "test.lua").unwrap();
    let recovered =
        decompiler::decompile(&target, "test.lua").unwrap_or_else(|e| panic!("{source}: {e}"));
    let rebuilt = codegen::compile(recovered.as_bytes(), "test.lua").unwrap();
    assert_eq!(
        bytecode::write(&target).unwrap(),
        bytecode::write(&rebuilt).unwrap()
    );
}

#[test]
fn malformed_numeric_loop_links_fail_without_panicking() {
    let mut target = codegen::compile(b"for i=1,10 do f(i) end", "test.lua").unwrap();
    let closing = target
        .main
        .code
        .iter_mut()
        .find(|word| **word >> 25 == 63)
        .unwrap();
    // Still a valid register span, but no longer paired with FORPREP's base.
    *closing = (*closing & !255) | 1;
    let error = decompiler::decompile(&target, "test.lua").unwrap_err();
    assert!(error.to_string().contains("matching FORLOOP"), "{error}");
}

#[test]
fn iterator_loops_recompile_exactly() {
    for source in [
        "for k,v in pairs(t) do f(k,v) end",
        "for v in iter() do f(v) end",
        "for k,v in next,t,nil do f(k,v) end",
        "for k,v in pairs(t) do if k==x then break end f(v) end",
        "for k,v in pairs(t) do for i=1,v do f(k,i) end end",
        "local x=0 for k,v in pairs(t) do x=x+v end return x",
        "for k,v in pairs(t) do f=function() return k,v end end",
        "for a,b,c in iter() do end",
        "for k,v in pairs(t) do for a,b in pairs(v) do f(k,a,b) end end",
        "for k,v in pairs(t) do f=function() return k end if x then break end end",
        "for k,v in f,g,h() do f(k,v) end",
    ] {
        roundtrip(source);
    }
}

#[test]
fn numeric_loops_recompile_exactly() {
    for source in [
        "for i=1,10 do f(i) end",
        "for i=10,1,-1 do f(i) end",
        "for i=a(),b(),c() do f(i) end",
        "local x=0 for i=1,10 do x=x+i end return x",
        "for i=1,10 do for j=1,i do f(i,j) end end",
        "for i=1,10 do if i==5 then break end f(i) end",
        "for i=1,10 do if x then f() else g() end end",
        "for i=1,10 do local x=i+1 f(x) end",
        "for i=1,10 do end",
        "for i=1,10 do break end",
        "for i=1,10 do f=function() return i end end",
        "for i=1,10 do f=function() return i end if x then break end end",
        "for i=1,10 do local x=i f=function() return x end end",
    ] {
        roundtrip(source);
    }
}

#[test]
fn forward_conditionals_recompile_exactly() {
    for source in [
        "if x then f() end",
        "if not x then f() end",
        "if x then f() else g() end",
        "if x then f() elseif y then g() else h() end",
        "if x == 1 then f() end",
        "if x ~= 1 then f() end",
        "if x < 1 then f() end",
        "if x <= 1 then f() end",
        "if x > 1 then f() end",
        "if x >= 1 then f() end",
        "if x then if y then f() end end",
        "return function(x) if x then return 1 else return 2 end end",
        "local x=1 if y then x=2 else x=3 end return x",
        "if x then local y=f() g(y) end h()",
        "if x then f() else end",
        "if x then end",
        "local x=f() if x then g(x) end return x",
        "local x=f() if x then g() end h()",
        "if f() > g() then h() end",
        "if x then local y=1 f=function() return y end end",
        "if x and y then f() end",
        "if x == 1 and y ~= 2 then f() end",
    ] {
        let target = codegen::compile(source.as_bytes(), "test.lua").unwrap();
        let recovered =
            decompiler::decompile(&target, "test.lua").unwrap_or_else(|e| panic!("{source}: {e}"));
        let rebuilt = codegen::compile(recovered.as_bytes(), "test.lua").unwrap();
        assert_eq!(
            bytecode::write(&target).unwrap(),
            bytecode::write(&rebuilt).unwrap()
        );
    }
}
