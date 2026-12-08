use hvk_tool::{
    bytecode::{self, Constant, Target, opcode::Instruction},
    compiler::{
        codegen,
        parser::{self, Expr, Statement},
    },
    decompiler, hash,
};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

fn compile(source: &str) -> bytecode::Chunk {
    codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T7Pc).unwrap()
}

fn shape(expression: &Expr) -> String {
    match expression {
        Expr::Binary(op, l, r) => format!("({} {op} {})", shape(l), shape(r)),
        Expr::Unary(op, value) => format!("({op} {})", shape(value)),
        Expr::Name(name) => String::from_utf8(name.clone()).unwrap(),
        _ => panic!("unexpected expression {expression:?}"),
    }
}

#[test]
fn beta_operator_precedence_and_associativity_are_target_specific() {
    // Independent transcription of beta Parser::c_opPriority at 0x22fed60.
    // AND and OR share precedence; shifts share CONCAT's left priority only.
    for (source, expected) in [
        ("a | b & c", "((a | b) & c)"),
        ("a & b | c", "((a & b) | c)"),
        ("a << b >> c", "((a << b) >> c)"),
        ("a | b << c + d * e", "(a | (b << (c + (d * e))))"),
        ("a .. b << c", "(a .. (b << c))"),
        ("a << b .. c", "((a << b) .. c)"),
        ("a == b & c and d", "((a == (b & c)) and d)"),
        ("-a ^ b << c", "((- (a ^ b)) << c)"),
    ] {
        let source = format!("return {source}");
        let tree = parser::parse_for_target(source.as_bytes(), false, Target::T7Pc).unwrap();
        let Statement::Return(values) = &tree[0] else {
            panic!()
        };
        assert_eq!(shape(&values[0]), expected, "{source}");
    }
    for source in [
        "return a << b",
        "return a >> b",
        "return a & b",
        "return a | b",
    ] {
        for target in [
            Target::Pc,
            Target::Pc64,
            Target::Xbox360,
            Target::Ps3,
            Target::WiiU,
            Target::Ps4,
            Target::Ps5,
        ] {
            assert!(
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).is_err()
            );
        }
    }
    for source in [
        "return a <<< b",
        "return a >>> b",
        "return a && b",
        "return a || b",
        "return ~a",
    ] {
        assert!(parser::parse_for_target(source.as_bytes(), false, Target::T7Pc).is_err());
    }
}

#[test]
fn bitwise_register_and_constant_operands_emit_physical_t7_words() {
    for (operator, opcode) in [("<<", 60u8), (">>", 62), ("&", 64), ("|", 66)] {
        for (expression, word) in [
            (
                format!("a {operator} b"),
                (u32::from(opcode) << 25) | 2 | (1 << 8),
            ),
            (
                format!("a {operator} 3"),
                (u32::from(opcode) << 25) | 2 | (256 << 8),
            ),
            (
                format!("3 {operator} b"),
                (u32::from(opcode + 1) << 25) | 2 | (1 << 8),
            ),
        ] {
            let chunk = compile(&format!("return function(a,b) return {expression} end"));
            let child = &chunk.main.children[0];
            assert_eq!(child.code[0], word, "{expression}");
            assert_eq!(child.max_stack, 3);
            assert_eq!(child.code[1], 0x12040002); // RETURN R2, one result
            assert_eq!(child.code[2], 0x12020000); // implicit RETURN, no results
            assert_eq!(Instruction(chunk.main.code[0]).opcode(), 74); // CLOSURE
            decompiler::analyze(&chunk).unwrap();
            let source = decompiler::decompile(&chunk, "test.lua").unwrap();
            assert!(source.contains(operator));
        }
    }
}

#[test]
fn bitwise_folding_matches_signed_x64_conversion_and_masked_shifts() {
    // Values follow beta constantFold's actual CVTTSS2SI/SHL/SAR/AND/OR
    // instructions, not Rust's saturating casts or host-sized integer shifts.
    for (expression, expected) in [
        ("-3.75 >> 1.9", -2.0f32),
        ("1 << 31", -2147483648.0),
        ("1 << 32", 1.0),
        ("1 << -1", -2147483648.0),
        ("-4 >> 33", -2.0),
        ("16777215 << 8", -256.0),
        ("2147483648 & 1", 0.0),
        ("-2147483648 >> 31", -1.0),
        ("1e40 & 1", 0.0),
        ("-1e40 >> 31", -1.0),
        ("5.9 & 3.1", 1.0),
        ("4.9 | 1.9", 5.0),
        ("1 | 2 & 4", 0.0),
        ("1 | 2 << 3 + 1", 33.0),
    ] {
        let chunk = compile(&format!("return {expression}"));
        assert_eq!(
            chunk.main.constants,
            [Constant::Number(expected.to_bits())],
            "{expression}"
        );
        assert_eq!(chunk.main.code, [0x32000000, 0x12040000, 0x12020000]);
    }
}

#[test]
fn t7_hashes_and_recovered_named_closures_use_every_byte() {
    assert_eq!(
        hash::function_hash_for_target("@ui/ffotd.lua", Some("(main chunk)"), Target::T7Pc),
        0x221866c4
    );
    assert_eq!(
        hash::function_hash("@ui/ffotd.lua", Some("(main chunk)")),
        0x9908ce29
    );
    for path in ["test.lua", "ui/test.lua"] {
        for source in [
            "local function OriginalName(a,b) return a << b end return OriginalName",
            "local x=3 local function Recursive(a) if a then return Recursive(x & a) end return x end return Recursive",
            "local t={} function t:m(a) return self.x | a end function t.f(a,b) return a >> b end return t",
            "function Global.Method(a,b) return a & b end",
            "return function(a) return function(b) return a | b end end",
        ] {
            let original =
                codegen::compile_for_target(source.as_bytes(), path, false, Target::T7Pc).unwrap();
            let recovered =
                decompiler::decompile(&original, path).unwrap_or_else(|e| panic!("{source}: {e}"));
            let rebuilt =
                codegen::compile_for_target(recovered.as_bytes(), path, false, Target::T7Pc)
                    .unwrap();
            assert_eq!(
                bytecode::write(&original).unwrap(),
                bytecode::write(&rebuilt).unwrap()
            );
            assert!(decompiler::decompile(&original, "wrong.lua").is_err());
        }
    }
}

#[test]
fn short_circuit_values_end_at_payload_owners() {
    for target in [Target::Pc, Target::T7Pc] {
        for source in [
            "return function(o) local x=o:get() local y=x and x.field f(y,false) end",
            "return function(o,k) local x=o:get(k) return x or o.field end",
            "return function(x) return x or Global.a.b end",
            "return function(x,k) return x and Global[k] end",
            "return function(x) local y=3 return x or function() return y end end",
            "return function(f,a,b) local x=f(nil,b) return x~=0 and x or a end",
            "return function(x) return (A.flag or A.flag2) and x or '$white' end",
        ] {
            let original =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
            let recovered = decompiler::decompile(&original, "test.lua")
                .unwrap_or_else(|e| panic!("{target:?}: {source}: {e}"));
            let rebuilt =
                codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, target)
                    .unwrap();
            assert_eq!(
                bytecode::write(&rebuilt).unwrap(),
                bytecode::write(&original).unwrap()
            );
        }
    }
}

#[test]
fn method_key_spills_do_not_declare_self_temporaries() {
    let calls: String = (0..140)
        .map(|i| format!("o:method{i}('value{i}');"))
        .collect();
    let source = format!("return function(o) {calls} end");
    for target in [Target::Pc, Target::T7Pc] {
        let original =
            codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
        let recovered = decompiler::decompile(&original, "test.lua").unwrap();
        let rebuilt =
            codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, target).unwrap();
        assert_eq!(
            bytecode::write(&rebuilt).unwrap(),
            bytecode::write(&original).unwrap()
        );
    }
}

#[test]
fn conditional_calls_can_build_table_arguments() {
    for target in [Target::Pc, Target::T7Pc] {
        for source in [
            "return function(o,k,x) if not o.callbacks[k] or not o.callbacks[k](o,o,{controller=x}) then o:remove(k,o) end end",
            "return function(o,k,x) if not o.callbacks[k] or not o.callbacks[k](o,{{x},field=x}) then o:remove(k) end end",
            "return function(a,b,c) local v=f(a,b,c) if v=='medium' then local enabled=g('x')=='1' if not enabled then v='none' end end return v end",
            "local m=f() local v=g(m) if v==0 then v=1 else v=0 end h(m,v)",
            "return function(x,event) if x then local v=f(x) if event and v==event then return 1 end end end",
            "return function(o,k,event) for i=1,3 do local name='slot'..i local m=o:get(k,name..'.item') if m then local v=E.get(m) if event and v==event then return name end end end end",
        ] {
            let original =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
            let recovered = decompiler::decompile(&original, "test.lua")
                .unwrap_or_else(|e| panic!("{source}: {e}"));
            let rebuilt =
                codegen::compile_for_target(recovered.as_bytes(), "test.lua", false, target)
                    .unwrap();
            assert_eq!(
                bytecode::write(&rebuilt).unwrap(),
                bytecode::write(&original).unwrap()
            );
        }
    }
}

#[test]
fn t7_closures_support_more_than_sixty_upvalues() {
    let names: Vec<_> = (0..88).map(|i| format!("v{i}")).collect();
    let values: Vec<_> = (0..88).map(|i| i.to_string()).collect();
    let source = format!(
        "local {}={} return function() return {} end",
        names.join(","),
        values.join(","),
        names.join(",")
    );
    let chunk = compile(&source);
    assert_eq!(chunk.main.children[0].upvalues, 88);
    assert_eq!(chunk.main.children[0].code.len(), 90); // 88 reads and two returns
    assert_eq!(
        chunk
            .main
            .code
            .iter()
            .filter(|w| Instruction(**w).opcode() == 84)
            .count(),
        88
    );
    decompiler::analyze(&chunk).unwrap();
    decompiler::decompile(&chunk, "test.lua").unwrap();
    assert!(
        codegen::compile(source.as_bytes(), "test.lua")
            .unwrap_err()
            .message
            .contains("upvalue limit")
    );

    // Tool's supported metadata bound: accumulate captures from two lexical
    // levels, avoiding the separate 200-local and 250-register limits.
    for count in [255, 256] {
        let outer: Vec<_> = (0..127).map(|i| format!("a{i}")).collect();
        let inner: Vec<_> = (0..count - 127).map(|i| format!("b{i}")).collect();
        let uses: String = outer
            .iter()
            .chain(&inner)
            .map(|n| format!("out={n};"))
            .collect();
        let source = format!(
            "local {} return function() local {} return function() {uses} end end",
            outer.join(","),
            inner.join(",")
        );
        let result =
            codegen::compile_for_target(source.as_bytes(), "test.lua", false, Target::T7Pc);
        if count == 255 {
            let c = result.unwrap();
            assert_eq!(c.main.children[0].children[0].upvalues, 255);
            decompiler::analyze(&c).unwrap();
            bytecode::write(&c).unwrap();
        } else {
            assert!(result.unwrap_err().message.contains("upvalue limit"));
        }
    }
}

#[test]
fn shipping_source_recovery_matches_originals() {
    let Some(root) = std::env::var_os("HVK_T7_PC_ROOT") else {
        assert!(
            std::env::var_os("HVK_REQUIRE_T7_PC").is_none(),
            "HVK_T7_PC_ROOT required"
        );
        println!("SKIP: set HVK_T7_PC_ROOT to the export containing ui and ui_mp");
        return;
    };
    let root = PathBuf::from(root);
    let rows = |text: &'static str| {
        text.lines()
            .filter(|l| !l.starts_with('#') && !l.is_empty())
            .map(|l| l.split_once('\t').unwrap())
    };
    let mut exact = 0;
    for (digest, relative) in rows(include_str!("fixtures/t7-pc/manifest.tsv")) {
        let bytes = fs::read(root.join(relative)).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            digest,
            "{relative}"
        );
        let original = bytecode::read_for_target(&bytes, Target::T7Pc).unwrap();
        let logical = relative.strip_suffix('c').unwrap();
        let source = decompiler::decompile(&original, logical)
            .unwrap_or_else(|error| panic!("{relative}: {error}"));
        let rebuilt =
            codegen::compile_for_target(source.as_bytes(), logical, false, Target::T7Pc).unwrap();
        assert_eq!(bytecode::write(&rebuilt).unwrap(), bytes, "{relative}");
        exact += 1;
    }
    assert_eq!(exact, 2318);
    println!("T7 source: {exact}/2318 complete byte matches; no source failures accepted");
}

#[test]
fn loop_break_conditions_keep_reused_locals() {
    for source in [
        "return function(n) for i=1,n do local v=f(i) if not v or v<Limit then break end g(v) end end",
        "return function(n) for i=1,n do local v=f(i) if not v then break end if v<Limit then break end g(v) end end",
    ] {
        for target in [Target::Pc, Target::T7Pc] {
            let chunk =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
            decompiler::decompile(&chunk, "test.lua").unwrap_or_else(|e| panic!("{source}: {e}"));
        }
    }
}

#[test]
fn nested_boolean_results_keep_their_materialization_boundary() {
    for source in [
        "return function() return outer() and not (not a() or not b() or c()) end",
        "return function() return outer() and (a() and b() and not c()) end",
        "return function() return outer() or (a() and b() and not c()) end",
        "return function() return outer() and (a() and not b()) end",
    ] {
        for target in [Target::Pc, Target::T7Pc] {
            let c =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
            decompiler::decompile(&c, "test.lua").unwrap_or_else(|e| panic!("{source}: {e}"));
        }
    }
}

#[test]
fn discarded_short_circuit_initializers_do_not_declare_scratch_locals() {
    let source = "return function(o) local x=0, not P.enabled and get(o:read()) o.list:find({value=x},nil,false,nil) end";
    for target in [Target::Pc, Target::T7Pc] {
        let c = codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
        decompiler::decompile(&c, "test.lua").unwrap_or_else(|e| panic!("{e}"));
    }
}

#[test]
fn recovered_local_lifetimes_and_condition_boundaries_are_exact() {
    for source in [
        "return function(o,x) local id=o.id if f(x)==id then return id end end",
        "return function() local t=f() value=g()+t end",
        "return function(a,b,x,y,z,w) local t={x,y,z,w} local old=t[a] t[a]=t[b] t[b]=old return unpack(t) end",
        "return function() do local a=f() local b=g() local c=h() if a then f(b,c) end end local t={} for k,v in pairs(xs) do t[k]=v end return t end",
        "return function(x,y,z) local a=f() if x then local b=g() local c=h(b) local d=k() if c<d then l(x,m(c)) return end end for i=1,10 do p(i) end end",
        "return function(x,k,z) if f() and (x~=k or g()==z) then else h() end end",
        "return function(xs,limit,cutoff) local index=1 for k,v in pairs(xs) do if limit<k or v.p>cutoff then break else index=k end end return index end",
        "return function(x,y,b) local a=x==y a=b and a return a end",
        "return function(x) local a=true if f() then a=not E.flag and g(x or E.x) end return a end",
        "return function(x,y,z,w,q,k,v) local b=(x==y and q) or (z==w and q) if b then b=k~=v end return b end",
        "return function(x,y,z) local b=f()>1 or D.flag()==true if b and x<=y or y<=x and z<=y then return x end return 0 end",
        "return function(o) local flag=G.methods.check() o.value=flag and (o.value or false) end",
        "return function() if f() or 0<(g() or 0) then h() else k() end end",
        "return function() return a() and b() and not (c() or not d()) end",
        "repeat break until true repeat break until true repeat break until true",
    ] {
        for target in [Target::Pc, Target::T7Pc] {
            let c =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
            decompiler::decompile(&c, "test.lua").unwrap_or_else(|e| panic!("{source}: {e}"));
        }
    }
}
