use hvk_tool::compiler::parser::{Expr, Statement, parse};

#[test]
fn non_prefix_expression_can_be_followed_by_parenthesized_statement() {
    for expression in ["5", "true", "nil", "{}", "function() end", "'text'"] {
        let source = format!("local x = {expression}\n(print)(x)");
        let separated = format!("local x = {expression}; (print)(x)");
        let actual = hvk_tool::compiler::codegen::compile(source.as_bytes(), "test.lua").unwrap();
        let expected =
            hvk_tool::compiler::codegen::compile(separated.as_bytes(), "test.lua").unwrap();
        assert_eq!(
            hvk_tool::bytecode::write(&actual).unwrap(),
            hvk_tool::bytecode::write(&expected).unwrap()
        );
    }
    for source in [
        b"return 5.x".as_slice(),
        b"return {}[1]",
        b"return true:method()",
    ] {
        assert!(parse(source, false).is_err());
    }
}

#[test]
fn precedence_grouping_and_tables() {
    let block = parse(b"return -2^2, (f()), a..b..c, {x=1,[2]=3,4}", false).unwrap();
    let Statement::Return(values) = &block[0] else {
        panic!()
    };
    assert!(
        matches!(&values[0],Expr::Unary(_,e) if matches!(e.as_ref(),Expr::Binary(op,..) if op=="^"))
    );
    assert!(matches!(&values[1], Expr::Group(_)));
    assert!(
        matches!(&values[2],Expr::Binary(op,_,r) if op==".." && matches!(r.as_ref(),Expr::Binary(op,..) if op==".."))
    );
    assert!(matches!(&values[3],Expr::Table(fields) if fields.len()==3));
}

#[test]
fn statements_and_invalid_syntax() {
    parse(b"local function f(a,...) for i=1,10 do if a then break end end repeat a=a-1 until a==0 return ... end function t:m(x) self.x=x end for k,v in pairs(t) do print(k,v) end",false).unwrap();
    for bad in [
        b"local = 1".as_slice(),
        b"if true return 1 end",
        b"(x)=1",
        b"return 1 return 2",
        b"local x={a=}",
        b"function f(...,x) end",
    ] {
        assert!(parse(bad, false).is_err(), "{bad:?}");
    }
}

#[test]
fn supplied_scoreboard_parses() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/scoreboard/scoreboard.lua");
    match std::fs::read(path) {
        Ok(bytes) => {
            let block = parse(&bytes, false).unwrap();
            assert!(block.len() > 50);
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::env::var_os("HVK_REQUIRE_SCOREBOARD").is_none() =>
        {
            eprintln!("SKIP: private scoreboard.lua is absent");
        }
        Err(e) => panic!("required source fixture: {e}"),
    }
}

#[test]
fn excessive_left_associative_depth_is_rejected_without_stack_overflow() {
    let source = format!("return {}", vec!["x"; 10000].join("+"));
    assert!(parse(source.as_bytes(), false).is_err());
}

#[test]
fn expression_depth_boundary_includes_keys_arguments_and_suffixes() {
    let chain = |suffixes| format!("x{}", ".x".repeat(suffixes));
    for source in [
        format!("return {}", chain(127)),
        format!("return {}", vec!["x"; 128].join("+")),
        format!("return -{}", chain(126)),
        format!("return 1+{}", chain(126)),
        format!("return ({})", chain(126)),
        format!("return {{[{}]=1}}", chain(126)),
        format!("return {{{}}}", chain(126)),
        format!("return {{key={}}}", chain(126)),
        format!("return f({})", chain(126)),
        format!("return f({},1)", chain(126)),
        format!("return x:m({})", chain(126)),
        format!("return f{{{}}}", chain(125)),
        format!("return f'string'{}", ".x".repeat(126)),
        format!(
            "return (function() return {} end){}",
            chain(126),
            ".x".repeat(126)
        ),
    ] {
        parse(source.as_bytes(), false).unwrap_or_else(|e| panic!("{source}: {e}"));
    }
    for source in [
        format!("return {}", chain(128)),
        format!("return {}", vec!["x"; 129].join("+")),
        format!("return -{}", chain(127)),
        format!("return 1+{}", chain(127)),
        format!("return {{[{}]=1}}", chain(127)),
        format!("return {{[{}]=1,shallow=2}}", chain(127)),
        format!("return {{{}}}", chain(127)),
        format!("return {{key={}}}", chain(127)),
        format!("return f({})", chain(127)),
        format!("return f({},1)", chain(127)),
        format!("return x:m({})", chain(127)),
        format!("return f{{{}}}", chain(126)),
        format!("return f'string'{}", ".x".repeat(127)),
        format!("return ({})", chain(127)),
    ] {
        assert_eq!(
            parse(source.as_bytes(), false).unwrap_err().message,
            "expression tree depth limit exceeded",
            "{source}"
        );
    }
}
