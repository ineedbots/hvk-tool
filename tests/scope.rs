use hvk_tool::compiler::{parser::parse, scope::analyze};

#[test]
fn initializer_visibility_recursion_and_transitive_captures() {
    let tree = parse(
        b"local x=x local function f() return function() return x,f end end",
        false,
    )
    .unwrap();
    let a = analyze(&tree).unwrap();
    assert_eq!(a.functions.len(), 3);
    assert_eq!(a.functions[0].uses[0].binding, None);
    assert_eq!(a.functions[1].captures, vec![0, 1]);
    assert_eq!(a.functions[2].captures, vec![0, 1]);
}

#[test]
fn repeat_scope_and_shadowing() {
    let a = analyze(
        &parse(
            b"local x=0 do local x=x print(x) end repeat local y=x until y print(y)",
            false,
        )
        .unwrap(),
    )
    .unwrap();
    let uses = &a.functions[0].uses;
    assert_eq!(uses[0].binding, Some(0));
    assert!(uses.iter().any(|u| u.name == b"y" && u.binding == Some(2)));
    assert_eq!(uses.last().unwrap().binding, None);
}

#[test]
fn control_context_does_not_cross_function_boundaries() {
    for bad in [
        b"break".as_slice(),
        b"function f() return ... end",
        b"while true do local f=function() break end end",
    ] {
        assert!(analyze(&parse(bad, false).unwrap()).is_err());
    }
    analyze(&parse(b"return ...", false).unwrap()).unwrap();
    analyze(
        &parse(
            b"local function f(...) return ... end while true do break end",
            false,
        )
        .unwrap(),
    )
    .unwrap();
}

#[test]
fn scoreboard_bindings_are_valid() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/scoreboard/scoreboard.lua");
    match std::fs::read(path) {
        Ok(bytes) => {
            let a = analyze(&parse(&bytes, false).unwrap()).unwrap();
            assert_eq!(a.functions.len(), 28);
        }
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && std::env::var_os("HVK_REQUIRE_SCOREBOARD").is_none() =>
        {
            eprintln!("SKIP: private scoreboard.lua is absent");
        }
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn validation_matches_analysis_at_context_and_depth_boundaries() {
    use hvk_tool::compiler::{
        parser::{Block, Expr, Statement},
        scope::validate,
    };
    fn check(tree: &Block, error: Option<&str>) {
        let full = analyze(tree).map(|_| ()).map_err(|e| e.message);
        let light = validate(tree).map_err(|e| e.message);
        assert_eq!(light, full);
        assert_eq!(light.as_ref().err().map(String::as_str), error);
    }
    for source in [
        "break",
        "function f() return ... end",
        "while true do local f=function() break end end",
        "local function f(...) return ... end while true do break end",
        "repeat local x=1 until x",
        "local x=x local function f() return function() return x,f end end",
    ] {
        let tree = parse(source.as_bytes(), false).unwrap();
        assert_eq!(
            validate(&tree).map_err(|e| e.message),
            analyze(&tree).map(|_| ()).map_err(|e| e.message)
        );
    }
    let locals = |n| {
        Statement::Local(
            (0..n).map(|i| format!("v{i}").into_bytes()).collect(),
            vec![],
        )
    };
    check(&vec![locals(200)], None);
    check(
        &vec![locals(201)],
        Some("more than 200 active local variables"),
    );
    check(&vec![Statement::Do(vec![locals(200)]), locals(200)], None);
    check(
        &vec![locals(200), Statement::Do(vec![locals(1)])],
        Some("more than 200 active local variables"),
    );
    check(
        &vec![Statement::Call(Expr::Function {
            params: (0..201).map(|i| format!("p{i}").into_bytes()).collect(),
            vararg: false,
            body: vec![],
        })],
        Some("more than 200 active local variables"),
    );
    for (depth, error) in [
        (254, None),
        (255, Some("expression nesting limit exceeded")),
    ] {
        let mut expr = Expr::Name(b"x".to_vec());
        for _ in 0..depth {
            expr = Expr::Group(Box::new(expr));
        }
        check(&vec![Statement::Return(vec![expr])], error);
    }
    for (depth, error) in [(255, None), (256, Some("block nesting limit exceeded"))] {
        let mut tree = vec![];
        for _ in 0..depth {
            tree = vec![Statement::Do(tree)];
        }
        check(&tree, error);
    }
    for (depth, error) in [(127, None), (128, Some("function nesting limit exceeded"))] {
        let mut tree = vec![];
        for _ in 0..depth {
            tree = vec![Statement::Call(Expr::Function {
                params: vec![],
                vararg: false,
                body: tree,
            })];
        }
        check(&tree, error);
    }
}
