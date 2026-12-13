use hvk_tool::{bytecode, compiler::codegen, decompiler};

fn roundtrip(source: &str, path: &str) -> String {
    let chunk = codegen::compile(source.as_bytes(), path).unwrap();
    let recovered = decompiler::decompile(&chunk, path).unwrap_or_else(|e| panic!("{source}\n{e}"));
    let rebuilt = codegen::compile(recovered.as_bytes(), path).unwrap();
    assert_eq!(
        bytecode::write(&rebuilt).unwrap(),
        bytecode::write(&chunk).unwrap(),
        "{source}\n=> {recovered}"
    );
    recovered
}

#[test]
fn anonymous_functions_and_nested_capture_chains_are_exact() {
    for source in [
        "return function(x) return x+1 end",
        "return function(...) return f(...) end",
        "local x=1 return function(y) return x+y end",
        "local x=1 return function() return function() return x end end",
        "return function(x) return function(y) return x+y end end",
        "local x=0 return function(y) x=y return x end",
        "local x=0 return function(y) x=x+y return x end",
        "f=function(x) return x end return f",
        "return {f=function(x) return x end}",
        "local x=1 local f=function() return x end return f",
        "local f; f=function() return f() end return f",
        "local x=1 return function(y) return {x=x,y=y} end",
    ] {
        roundtrip(source, "test.lua");
    }
}

#[test]
fn named_functions_recursion_and_hash_aliases_are_exact() {
    for path in ["test.lua", "ui_mp/t6/hud/test.lua"] {
        for source in [
            "local function OriginalCustomNameForHash(x) return x+1 end return OriginalCustomNameForHash",
            "local function f(x) return f(x) end return f",
            "local function f(x) return x end local function g(x) return f(x) end return g",
            "local x=1 local function f() return x end return f",
            "local f; local function g() return f() end f=function() return g() end return f,g",
            "function GlobalFunction(x) return x+1 end",
            "function a.b.c(x) return x end",
            "function a.b:method(x) return self,x end",
            "function t:method(...) return self,f(...) end",
            "local x=1 function GlobalFunction(y) return x+y end",
            "local t={} function t.f(x) return x end return t",
            "local t={} function t.f(x) return x end function t.g(y) return y end return t",
            "local t={} function t:method(x) return self,x end return t",
            "return function(t) function t.f(x) return x end return t end",
            "local t={} return function() function t.f(x) return x end return t end",
        ] {
            roundtrip(source, path);
        }
    }
    let source = roundtrip(
        "local function OriginalCustomNameForHash() return 1 end return OriginalCustomNameForHash",
        "test.lua",
    );
    assert!(source.contains("local function f0_local0_"), "{source}");
    assert!(!source.contains("OriginalCustomNameForHash"));
}

#[test]
fn captured_local_scopes_and_register_reuse_are_exact() {
    for source in [
        "do local x=1 G=function() return x end end",
        "do local x=1 G=function() return x end end local y=2 return y",
        "do local x=1 do local y=2 G=function() return x+y end end end",
        "do local x=1 G=function() return x end end do local x=2 H=function() return x end end",
        "local x=1 do local y=2 G=function() return x+y end end return x",
        "do local function f() return f() end G=f end",
    ] {
        roundtrip(source, "test.lua");
    }
}

#[test]
fn names_do_not_shadow_globals_and_long_function_hashes_match() {
    roundtrip(
        "local x=1 return function(y) return x+y+f1_arg0 end",
        "test.lua",
    );
    let name = "VeryLongName".repeat(55);
    roundtrip(&format!("function {name}(x) return x end"), "test.lua");
    roundtrip(
        &format!("local function {name}(x) return x end return {name}"),
        "test.lua",
    );
    roundtrip(
        &format!("local t={{}} function t.{name}(x) return x end return t"),
        "test.lua",
    );
}

#[test]
fn boolean_while_conditions_in_child_functions_are_exact() {
    let source = roundtrip("return function(x) while x or y do f() end end", "test.lua");
    assert!(source.contains(" or y do"), "{source}");
}

#[test]
#[cfg_attr(
    not(hvk_corpus = "DECOMPILER_GAME"),
    ignore = "requires HVK_DECOMPILER_GAME_ROOT"
)]
fn exact_game_source_regression_corpus() {
    exact_corpus(
        "HVK_DECOMPILER_GAME_ROOT",
        include_str!("fixtures/decompiler-corpus/manifest.tsv"),
        369,
    );
}

#[test]
#[cfg_attr(
    not(hvk_corpus = "DECOMPILER_FULL_PC"),
    ignore = "requires HVK_DECOMPILER_FULL_PC_ROOT"
)]
fn exact_full_pc_source_regression_corpus() {
    exact_corpus(
        "HVK_DECOMPILER_FULL_PC_ROOT",
        include_str!("fixtures/decompiler-corpus/full-pc-manifest.tsv"),
        1170,
    );
}

fn exact_corpus(variable: &str, manifest: &str, expected_count: usize) {
    use sha2::{Digest, Sha256};
    let root = std::env::var_os(variable).unwrap_or_else(|| panic!("requires {variable}"));
    let root = std::path::PathBuf::from(root);
    let mut count = 0;
    for line in manifest.lines().skip(1) {
        let (relative, expected_hash) = line.split_once('\t').unwrap();
        let bytes =
            std::fs::read(root.join(relative)).unwrap_or_else(|e| panic!("{relative}: {e}"));
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            expected_hash,
            "{relative} fixture identity changed"
        );
        let logical = relative.split_once('/').unwrap().1;
        let chunk = bytecode::read(&bytes).unwrap();
        let source =
            decompiler::decompile(&chunk, logical).unwrap_or_else(|e| panic!("{relative}: {e}"));
        let rebuilt = codegen::compile(source.as_bytes(), logical).unwrap();
        assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes, "{relative}");
        count += 1;
    }
    assert_eq!(count, expected_count);
    println!("Native source recovery reproduces all {count} pinned original game chunks");
}

#[test]
fn malformed_closure_scope_fails_without_panicking() {
    let mut chunk =
        codegen::compile(b"return function(x) local y=1 return y end", "test.lua").unwrap();
    let close = bytecode::opcode::Instruction::abc(65, 0, 0, 0).unwrap().0;
    chunk.main.children[0].code.insert(0, close);
    let error = decompiler::decompile(&chunk, "test.lua")
        .unwrap_err()
        .to_string();
    assert!(error.contains("CLOSE falls outside active"), "{error}");
}

#[test]
fn local_tables_mix_dot_and_method_function_hashes() {
    for source in [
        "local t={} function t.x() end function t:y() end t.t1={} function t.t1.x1() end function t.t1:y1() end",
        "local t={} function t:y() return self end function t.x() end",
        "local t={} function t.y(x) return x end function t:z(x) return self,x end return t",
    ] {
        roundtrip(source, "test.lua");
    }
}
