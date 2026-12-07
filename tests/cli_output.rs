use std::{fs, path::PathBuf, process::Command};

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn public_output_protection_and_force_replacement() {
    let dir = Directory(std::env::temp_dir().join(format!("hvk-output-{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let input = dir.0.join("input.lua");
    let output = dir.0.join("output.lua");
    fs::write(&input, b"return 42").unwrap();
    let run = |destination: &std::path::Path, force: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_hvk-tool"));
        command
            .arg("compile")
            .arg(&input)
            .arg("--chunk-path")
            .arg("test.lua")
            .arg("-o")
            .arg(destination);
        if force {
            command.arg("--force");
        }
        command.output().unwrap()
    };
    assert!(run(&output, false).status.success());
    let expected = fs::read(&output).unwrap();
    fs::write(&output, b"preserve me").unwrap();
    let refused = run(&output, false);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("already exists"));
    assert_eq!(fs::read(&output).unwrap(), b"preserve me");
    assert!(run(&output, true).status.success());
    assert_eq!(fs::read(&output).unwrap(), expected);
    for force in [false, true] {
        let alias = dir.0.join(".").join("input.lua");
        let refused = run(&alias, force);
        assert!(!refused.status.success());
        assert!(String::from_utf8_lossy(&refused.stderr).contains("different files"));
        assert_eq!(fs::read(&input).unwrap(), b"return 42");
    }
    // These checks happen before parsing an invalid source file.
    fs::write(&input, b"invalid !!!").unwrap();
    assert!(String::from_utf8_lossy(&run(&output, false).stderr).contains("already exists"));
}
