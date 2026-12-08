//! Exercise the shared guard once, rather than once per platform binary.
#[path = "common/temp_dir.rs"]
mod temp_dir;
use std::fs;
use temp_dir::TempDir;

#[test]
fn temporary_directories_are_unique_and_cleaned_up_during_unwind() {
    let first = TempDir::new();
    let second = TempDir::new();
    assert_ne!(first.0, second.0);
    let path = first.0.clone();
    let first_path = path.clone();
    let result = std::panic::catch_unwind(move || {
        let _directory = first;
        fs::create_dir(path.join("nested")).unwrap();
        fs::write(path.join("nested/file"), b"temporary").unwrap();
        panic!("exercise cleanup");
    });
    assert!(result.is_err());
    assert!(!first_path.exists());
    // The second directory must survive cleanup of its neighbor.
    assert!(second.0.is_dir());
    let second_path = second.0.clone();
    drop(second);
    assert!(!second_path.exists());
}
