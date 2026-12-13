use hvk_tool::{
    bytecode::{self, compare::first_difference},
    compiler::codegen,
};
use std::{fs, path::PathBuf, process::Command};

fn reference_cases() -> Vec<String> {
    let mut cases: Vec<String> = [
        "",
        "return 1, 'x', nil, true, false",
        "local x=1 local y=x return y",
        "local x,y,z=1,2 return z,x+y",
        "a,b=b,a",
        "return a.b.c, a[x], f(1, g())",
        "local function f(x) return x*2 end return f(21)",
        "local x=1 return function(y) return x+y end",
        "return a and b or c, not a, a==b",
        "if a then f() elseif b then g() else h() end",
        "while a do if b then break end f() end",
        "repeat local x=f() until x",
        "for i=1,10 do f(i) end",
        "for k,v in pairs(t) do print(k,v) end",
        "local t={x=1,[f()]=g(),2,3,h()} return t",
        "return a..b..c, 1+2*3, -2^2",
        "function a.b:c(x) return self,x end",
        "local a,b=f() a,b=b,a return a,b",
        "return 0xffffffffffffffff, 0x123456789abcdef0123456789,0x1p20,1e999,1e-999",
        "return 0x100000100000000000000001, 0x100000100000000000000000",
        "return -0,0, -4%3, 5%(-2), 2^32, 1/0",
        "local x; repeat local f=function() return x end local y=1 until y",
        "#!/usr/bin/env lua\nreturn 1",
        "f{}() f{x=1}.x() return f'hello'[1]",
        "local x=1 do local x=x end return x",
        "local a,b,c=1 local x,y,z=f() return a,b,c,x,y,z",
        "return not (a and b), not(a==b), a or false",
        "local t={} local x=1 t[x],x=x+1,2 return t",
        "return false and f(), true or g(), nil and h(), 1 and x",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    cases.push(format!(
        "local t={{{}}} return t",
        (0..120)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    ));
    cases.push(format!(
        "local t={{{}}} return t.a299",
        (0..300)
            .map(|n| format!("a{n}='value{n}'"))
            .collect::<Vec<_>>()
            .join(",")
    ));
    for op in ["and", "or", "==", "~=", "<", "<=", ">", ">="] {
        cases.push(format!(
            "local a,b,c=1,2,3 if (a {op} b) and not c then a=b else b=a end return a {op} b"
        ));
    }
    cases
}

#[test]
fn pinned_reference_cases_without_external_tools() {
    use sha2::{Digest, Sha256};
    let hashes: Vec<_> = include_str!("fixtures/compiler-reference.tsv")
        .lines()
        .skip(1)
        .collect();
    let cases = reference_cases();
    assert_eq!(hashes.len(), cases.len());
    for (source, row) in cases.iter().zip(hashes) {
        let fields: Vec<_> = row.split('\t').collect();
        assert_eq!(
            format!("{:x}", Sha256::digest(source.as_bytes())),
            fields[1]
        );
        use bytecode::Target;
        for (target, expected) in [
            (Target::Pc, fields[2]),
            (Target::Ps3, fields[3]),
            (Target::Ps4, fields[4]),
        ] {
            let chunk =
                codegen::compile_for_target(source.as_bytes(), "test.lua", false, target).unwrap();
            assert_eq!(
                format!("{:x}", Sha256::digest(bytecode::write(&chunk).unwrap())),
                expected,
                "{target:?} {source}"
            );
        }
    }
}

#[test]
fn c_reference_cases() {
    let Some(exe) = std::env::var_os("HVK_HKSC") else {
        eprintln!("SKIP: live C oracle unavailable; pinned reference hashes still run");
        return;
    };
    let exe = fs::canonicalize(exe).unwrap();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/differential");
    fs::create_dir_all(&dir).unwrap();
    let cases = reference_cases();
    let mut failures = vec![];
    for (i, source) in cases.iter().enumerate() {
        fs::write(dir.join("input.lua"), source).unwrap();
        let output = Command::new(&exe)
            .current_dir(&dir)
            .args([
                "-a",
                "-c",
                "-m32",
                "--file-prefix-map=input.lua=test.lua",
                "-o",
                "reference.luac",
                "input.lua",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "C rejected {source}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let expected_bytes = fs::read(dir.join("reference.luac")).unwrap();
        let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/golden");
        fs::create_dir_all(&golden).unwrap();
        fs::write(golden.join(format!("case_{i}.lua")), source).unwrap();
        fs::write(golden.join(format!("case_{i}.luac")), &expected_bytes).unwrap();
        let expected = bytecode::read(&expected_bytes).unwrap();
        match codegen::compile(source.as_bytes(), "test.lua") {
            Ok(actual) => {
                if let Some(diff) = first_difference(&expected, &actual) {
                    failures.push(format!("{i}: {source}\n{diff:?}"));
                } else if bytecode::write(&actual).unwrap() != expected_bytes {
                    failures.push(format!("{i}: serialized mismatch"));
                }
            }
            Err(e) => failures.push(format!("{i}: {source}: {e}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn scoreboard_native_compilation() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/scoreboard");
    let Ok(source) = fs::read(dir.join("scoreboard.lua")) else {
        assert!(
            std::env::var_os("HVK_REQUIRE_SCOREBOARD").is_none(),
            "required source missing"
        );
        eprintln!("SKIP: private scoreboard.lua is absent");
        return;
    };
    let expected_bytes = fs::read(dir.join("scoreboard_target.luac")).unwrap();
    let expected = bytecode::read(&expected_bytes).unwrap();
    let actual = codegen::compile(&source, "ui_mp/t6/hud/scoreboard.lua").unwrap();
    assert_eq!(first_difference(&expected, &actual), None);
    assert!(bytecode::write(&actual).unwrap() == expected_bytes);
}

#[test]
fn reference_source_corpus() {
    let Some(exe) = std::env::var_os("HVK_HKSC") else {
        eprintln!("SKIP: live C oracle unavailable; pinned reference hashes still run");
        return;
    };
    let exe = fs::canonicalize(exe).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let tests = root.join("../hksc/test");
    let dir = root.join("artifacts/corpus");
    fs::create_dir_all(&dir).unwrap();
    let mut failures = vec![];
    let mut accepted = 0;
    let mut rejected = 0;
    for file in fs::read_dir(tests).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|e| e != "lua") {
            continue;
        }
        let source = fs::read(&path).unwrap();
        fs::write(dir.join("input.lua"), &source).unwrap();
        let output = Command::new(&exe)
            .current_dir(&dir)
            .args([
                "-a",
                "-c",
                "-m32",
                "--file-prefix-map=input.lua=test.lua",
                "-o",
                "reference.luac",
                "input.lua",
            ])
            .output()
            .unwrap();
        if !output.status.success() {
            rejected += 1;
            continue;
        }
        accepted += 1;
        let expected_bytes = fs::read(dir.join("reference.luac")).unwrap();
        let golden = root.join("artifacts/golden");
        fs::create_dir_all(&golden).unwrap();
        let name = path.file_name().unwrap();
        fs::write(golden.join(name), &source).unwrap();
        fs::write(golden.join(name).with_extension("luac"), &expected_bytes).unwrap();
        let expected = bytecode::read(&expected_bytes).unwrap();
        match codegen::compile(&source, "test.lua") {
            Ok(actual) => {
                if let Some(diff) = first_difference(&expected, &actual) {
                    failures.push(format!("{}: {diff:?}", path.display()));
                } else if bytecode::write(&actual).unwrap() != expected_bytes {
                    failures.push(format!("{}: binary mismatch", path.display()));
                }
            }
            Err(e) => failures.push(format!("{}: {e}", path.display())),
        }
    }
    eprintln!(
        "C corpus accepted {accepted}, rejected {rejected}, native differences {}",
        failures.len()
    );
    fs::write(dir.join("differences.txt"), failures.join("\n")).unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn c_error_corpus() {
    let Some(exe) = std::env::var_os("HVK_HKSC") else {
        eprintln!("SKIP: live C oracle unavailable; pinned reference hashes still run");
        return;
    };
    let exe = fs::canonicalize(exe).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("artifacts/errors");
    fs::create_dir_all(&dir).unwrap();
    let mut accepted = vec![];
    for entry in fs::read_dir(root.join("../hksc/test/error")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "lua") {
            continue;
        }
        let source = fs::read(&path).unwrap();
        fs::write(dir.join("input.lua"), &source).unwrap();
        let output = Command::new(&exe)
            .current_dir(&dir)
            .args(["-a", "-c", "-m32", "-o", "reference.luac", "input.lua"])
            .output()
            .unwrap();
        if !output.status.success() && codegen::compile(&source, "test.lua").is_ok() {
            accepted.push(path.display().to_string());
        }
    }
    assert!(
        accepted.is_empty(),
        "Rust incorrectly accepted: {accepted:?}"
    );
}

#[test]
fn portable_c_golden_files() {
    let Some(dir) = std::env::var_os("HVK_GOLDEN_DIR") else {
        eprintln!("SKIP: HVK_GOLDEN_DIR is unset; optional reference checks were not run");
        return;
    };
    let dir = PathBuf::from(dir);
    let mut count = 0;
    for file in fs::read_dir(dir).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_none_or(|e| e != "lua") {
            continue;
        }
        let expected = fs::read(path.with_extension("luac")).unwrap();
        let actual = codegen::compile(&fs::read(&path).unwrap(), "test.lua").unwrap();
        if let Some(diff) = first_difference(&bytecode::read(&expected).unwrap(), &actual) {
            panic!("{}: {diff:?}", path.display());
        }
        assert!(
            bytecode::write(&actual).unwrap() == expected,
            "{}",
            path.display()
        );
        count += 1;
    }
    assert!(count >= 105, "golden corpus missing: {count} files");
}

#[test]
fn integer_literal_c_reference() {
    let Some(exe) = std::env::var_os("HVK_HKSC") else {
        eprintln!("SKIP: live C oracle unavailable; pinned reference hashes still run");
        return;
    };
    let exe = fs::canonicalize(exe).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("artifacts/integers");
    fs::create_dir_all(&dir).unwrap();
    let source = b"local x=0x1234abcdhi return x, 0x123456789abcdef0hl";
    fs::write(dir.join("input.lua"), source).unwrap();
    let output = Command::new(exe)
        .current_dir(&dir)
        .args([
            "-a",
            "-c",
            "-m32",
            "-L",
            "--file-prefix-map=input.lua=test.lua",
            "-o",
            "reference.luac",
            "input.lua",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected = fs::read(dir.join("reference.luac")).unwrap();
    let actual = codegen::compile_with_options(source, "test.lua", true).unwrap();
    assert_eq!(
        first_difference(&bytecode::read(&expected).unwrap(), &actual),
        None
    );
    assert!(bytecode::write(&actual).unwrap() == expected);
}
