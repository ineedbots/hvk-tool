use hvk_tool::{
    bytecode,
    compiler::codegen,
    decompiler::{self, ast::*, writer},
};

fn boxed(e: Expr) -> Box<Expr> {
    Box::new(e)
}

#[test]
fn havok_keywords_are_escaped_in_recovered_fields() {
    for keyword in ["hmake", "hstructure"] {
        assert!(!writer::is_identifier(keyword.as_bytes()));
        let source = format!("local t = {{}}; t[\"{keyword}\"] = 1; return t[\"{keyword}\"]");
        let chunk = codegen::compile(source.as_bytes(), "test.lua").unwrap();
        let recovered = decompiler::decompile(&chunk, "test.lua").unwrap();
        let rebuilt = codegen::compile(recovered.as_bytes(), "test.lua").unwrap();
        assert_eq!(
            bytecode::write(&chunk).unwrap(),
            bytecode::write(&rebuilt).unwrap()
        );
    }
}
fn global(s: &str) -> Expr {
    Expr::Global(s.into())
}
fn binary(op: Binary, l: Expr, r: Expr) -> Expr {
    Expr::Binary(op, boxed(l), boxed(r))
}
fn program(body: Block) -> Program {
    Program {
        variables: vec![],
        main: Function {
            id: 0,
            parameters: vec![],
            vararg: true,
            body,
        },
    }
}
fn exact_expression(expression: Expr, expected: &str) {
    let actual = writer::write(&program(vec![Statement::Return(vec![expression])])).unwrap();
    let expected = format!("return {expected}");
    let a = codegen::compile(actual.as_bytes(), "test.lua").unwrap();
    let b = codegen::compile(expected.as_bytes(), "test.lua").unwrap();
    assert_eq!(
        bytecode::write(&a).unwrap(),
        bytecode::write(&b).unwrap(),
        "{actual} vs {expected}"
    );
}

#[test]
fn writer_preserves_precedence_associativity_and_multivalue_parentheses() {
    for (expression, source) in [
        (
            binary(
                Binary::Sub,
                global("a"),
                binary(Binary::Sub, global("b"), global("c")),
            ),
            "a - (b - c)",
        ),
        (
            binary(
                Binary::Pow,
                binary(Binary::Pow, global("a"), global("b")),
                global("c"),
            ),
            "(a^b)^c",
        ),
        (
            binary(
                Binary::Pow,
                global("a"),
                binary(Binary::Pow, global("b"), global("c")),
            ),
            "a^b^c",
        ),
        (
            Expr::Unary(
                Unary::Neg,
                boxed(binary(Binary::Pow, global("a"), global("b"))),
            ),
            "-a^b",
        ),
        (
            binary(
                Binary::Pow,
                Expr::Unary(Unary::Neg, boxed(global("a"))),
                global("b"),
            ),
            "(-a)^b",
        ),
        (
            binary(
                Binary::Mul,
                binary(Binary::Add, global("a"), global("b")),
                global("c"),
            ),
            "(a+b)*c",
        ),
        (
            binary(
                Binary::Or,
                binary(Binary::And, global("a"), global("b")),
                global("c"),
            ),
            "a and b or c",
        ),
        (
            Expr::Concat(vec![global("a"), global("b"), global("c")]),
            "a..b..c",
        ),
        (
            Expr::Concat(vec![
                Expr::Concat(vec![global("a"), global("b")]),
                global("c"),
            ]),
            "(a..b)..c",
        ),
        (
            Expr::Paren(boxed(Expr::Call {
                function: boxed(global("f")),
                method: None,
                args: vec![],
            })),
            "(f())",
        ),
        (
            Expr::Index(
                boxed(Expr::Table(vec![])),
                boxed(Expr::String(b"x".to_vec())),
            ),
            "({}).x",
        ),
        (
            Expr::Unary(
                Unary::Neg,
                boxed(Expr::Unary(Unary::Neg, boxed(global("a")))),
            ),
            "- -a",
        ),
    ] {
        exact_expression(expression, source);
    }
}

#[test]
fn writer_preserves_all_byte_values_and_float32_literals() {
    let bytes: Vec<u8> = (0..=255).collect();
    let text = writer::string(&bytes).unwrap();
    assert!(text.is_ascii());
    let parsed = codegen::compile(format!("return {text}").as_bytes(), "test.lua").unwrap();
    let mut stored = bytes;
    stored.push(0);
    assert_eq!(
        parsed.main.constants,
        [bytecode::Constant::String(Some(stored))]
    );
    let mut bits = 0x12345678u32;
    for fixed in [
        0, 0x80000000, 1, 0x007fffff, 0x00800000, 0x3f333333, 0x7f7fffff, 0x7f800000, 0xff800000,
    ]
    .into_iter()
    .chain((0..5000).map(|_| {
        bits = bits.wrapping_mul(1664525).wrapping_add(1013904223);
        bits
    })) {
        let value = f32::from_bits(fixed);
        if value.is_nan() {
            assert!(writer::number(fixed).is_err());
            continue;
        }
        let text = writer::number(fixed).unwrap();
        let compiled = codegen::compile(format!("return {text}").as_bytes(), "test.lua").unwrap();
        assert_eq!(
            compiled.main.constants,
            [bytecode::Constant::Number(fixed)],
            "{fixed:08x} => {text}"
        );
    }
}

#[test]
fn writer_handles_functions_methods_tables_and_control_statements() {
    let one = Expr::Number(1f32.to_bits());
    let f = Function {
        id: 1,
        parameters: vec![0, 1],
        vararg: true,
        body: vec![Statement::Return(vec![
            Expr::Local(0),
            Expr::Local(1),
            Expr::Vararg,
        ])],
    };
    let mut ast = program(vec![
        Statement::Assign {
            targets: vec![global("t")],
            values: vec![Expr::Table(vec![
                TableItem {
                    key: Some(Expr::String(b"name".to_vec())),
                    value: Expr::String(b"hello".to_vec()),
                    sequence: 0,
                },
                TableItem {
                    key: None,
                    value: one.clone(),
                    sequence: 1,
                },
            ])],
        },
        Statement::Function {
            target: Expr::Index(boxed(global("t")), boxed(Expr::String(b"f".to_vec()))),
            method: true,
            function: f,
        },
        Statement::While {
            condition: global("a"),
            body: vec![Statement::Break],
        },
        Statement::Repeat {
            body: vec![Statement::Call(Expr::Call {
                function: boxed(global("f")),
                method: None,
                args: vec![],
            })],
            condition: global("a"),
        },
        Statement::If {
            condition: global("a"),
            then_body: vec![Statement::Return(vec![])],
            else_body: Some(vec![Statement::If {
                condition: global("b"),
                then_body: vec![Statement::Return(vec![one.clone()])],
                else_body: None,
            }]),
        },
        Statement::NumericFor {
            variable: 2,
            initial: one.clone(),
            limit: Expr::Number(3f32.to_bits()),
            step: None,
            body: vec![],
        },
        Statement::GenericFor {
            variables: vec![3, 4],
            values: vec![Expr::Call {
                function: boxed(global("pairs")),
                method: None,
                args: vec![global("t")],
            }],
            body: vec![],
        },
        Statement::Do(vec![]),
    ]);
    ast.variables = [("self", 0), ("x", 1), ("i", 3), ("k", 3), ("v", 4)]
        .into_iter()
        .map(|(name, register)| Variable {
            name: name.into(),
            register,
            fixed: name == "self",
        })
        .collect();
    let source = writer::write(&ast).unwrap();
    assert!(source.contains("function t:f(x, ...)"));
    assert!(source.contains("elseif b then"));
    let expected=b"t={name='hello',1} function t:f(x,...) return self,x,... end while a do break end repeat f() until a if a then return elseif b then return 1 end for i=1,3 do end for k,v in pairs(t) do end do end";
    let actual = codegen::compile(source.as_bytes(), "test.lua").unwrap();
    let expected = codegen::compile(expected, "test.lua").unwrap();
    assert_eq!(
        bytecode::write(&actual).unwrap(),
        bytecode::write(&expected).unwrap(),
        "{source}"
    );
}

#[test]
fn supported_native_source_decompilations_are_byte_identical() {
    for source in [
        "",
        "return 1, 'x', nil, true, false",
        "return a.b, a[x]",
        "x=1",
        "x=f()",
        "print('hello')",
        "return f(1,g())",
        "return (f())",
        "return ...",
        "return 1, ...",
        "return ( ... )",
        "local x=1 return x+2",
        "local x=f() return x+x",
        "return a+b*c",
        "return a..b..c",
        "return -a,#b,not c",
        "a.b=f()",
        "a[x]=y",
        "obj:method(1, f())",
        "return obj:method(1)",
        "local a,b=f() return b,a",
        "local x=1 print(x) return x",
        "f0_local0=3 local x=1 return x+x",
        "return {}",
        "return {1,2,3}",
        "return {x=1,2,y=f(),g(),[h()]=i()}",
        "return {x={1,2}, {y=3}, f()}",
        "local t={} t.x=1 return t",
        "local t={x=1} print(t) return t",
        "return {(f())}",
        "return {1, f()}",
    ] {
        let expected = codegen::compile(source.as_bytes(), "test.lua").unwrap();
        let output = decompiler::decompile(&expected, "test.lua")
            .unwrap_or_else(|e| panic!("{source}: {e}"));
        let actual = codegen::compile(output.as_bytes(), "test.lua").unwrap();
        assert_eq!(
            bytecode::write(&actual).unwrap(),
            bytecode::write(&expected).unwrap(),
            "{source} => {output}"
        );
    }
}

#[test]
fn native_table_reconstruction_preserves_setlist_batches_and_large_constant_pools() {
    for source in [
        format!(
            "return {{{}}}",
            (0..120)
                .map(|n| n.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!(
            "return {{{}}}",
            (0..300)
                .map(|n| format!("key{n}='value{n}'"))
                .collect::<Vec<_>>()
                .join(",")
        ),
    ] {
        let chunk = codegen::compile(source.as_bytes(), "test.lua").unwrap();
        let recovered = decompiler::decompile(&chunk, "test.lua").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            bytecode::write(&codegen::compile(recovered.as_bytes(), "test.lua").unwrap()).unwrap(),
            bytecode::write(&chunk).unwrap()
        );
    }
}

#[test]
fn unsupported_reconstruction_and_wrong_chunk_paths_do_not_return_approximate_source() {
    let chunk = codegen::compile(b"while a or b do f() end", "test.lua").unwrap();
    assert!(decompiler::decompile(&chunk, "test.lua").is_ok());
    assert!(
        decompiler::decompile(&chunk, "wrong.lua")
            .unwrap_err()
            .to_string()
            .contains("chunk path")
    );
    let mut chunk = codegen::compile(b"return 1", "test.lua").unwrap();
    chunk.main.code_padding.fill(0xab);
    let err = decompiler::decompile(&chunk, "test.lua").unwrap_err();
    assert!(err.to_string().contains("not byte-identical"), "{err}");
}

#[test]
fn decompiler_cli_writes_only_verified_source() {
    use std::{fs, process::Command};
    let dir = std::env::temp_dir().join(format!("hvk-decompiler-source-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let input = dir.join("input.lua");
    let source = dir.join("output.lua");
    let mut chunk = codegen::compile(b"local x=1 return obj:method(x)", "test.lua").unwrap();
    fs::write(&input, bytecode::write(&chunk).unwrap()).unwrap();
    let exe = env!("CARGO_BIN_EXE_hvk-tool");
    let output = Command::new(exe)
        .arg("decompile")
        .arg(&input)
        .args(["--chunk-path", "test.lua", "-o"])
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let verified = fs::read(&source).unwrap();
    let rebuilt = codegen::compile(&verified, "test.lua").unwrap();
    assert_eq!(
        bytecode::write(&rebuilt).unwrap(),
        bytecode::write(&chunk).unwrap()
    );
    chunk.main.code_padding.fill(0xaa);
    fs::write(&input, bytecode::write(&chunk).unwrap()).unwrap();
    let output = Command::new(exe)
        .arg("decompile")
        .arg(&input)
        .args(["--chunk-path", "test.lua", "--force", "-o"])
        .arg(&source)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("not byte-identical"));
    assert_eq!(fs::read(&source).unwrap(), verified);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn reserved_global_names_report_unsupported_recovery() {
    for keyword in ["hmake", "hstructure"] {
        for source in [b"return ordinary".as_slice(), b"ordinary = 1"] {
            let mut chunk = codegen::compile(source, "test.lua").unwrap();
            let constant = chunk
                .main
                .constants
                .iter_mut()
                .find(|c| matches!(c, bytecode::Constant::String(Some(s)) if s == b"ordinary\0"))
                .unwrap();
            *constant = bytecode::Constant::String(Some(format!("{keyword}\0").into_bytes()));
            let bytes = bytecode::write(&chunk).unwrap();
            let raw = bytecode::read(&bytes).unwrap();
            let error = decompiler::decompile(&raw, "test.lua").unwrap_err();
            assert!(
                error
                    .message
                    .contains("global name is not a Lua identifier"),
                "{error}"
            );
        }
    }
}
