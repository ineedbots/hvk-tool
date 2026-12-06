use hvk_tool::{bytecode, compiler::codegen, decompiler};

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
