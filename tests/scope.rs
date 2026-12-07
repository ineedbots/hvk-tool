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
