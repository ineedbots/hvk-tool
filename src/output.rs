//! File publication shared by the CLI and developer tools.
use std::{
    fs::{self, OpenOptions},
    path::Path,
};

fn publish_new(temp: &Path, output: &Path) -> std::io::Result<()> {
    publish_new_with(temp, output, |source, destination| {
        fs::hard_link(source, destination)
    })
}

fn publish_new_with(
    temp: &Path,
    output: &Path,
    link: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    match link(temp, output) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(e),
        Err(_) => {
            // create_new preserves no-clobber behavior on FAT/exFAT and shares
            // without hard links. Copying is not atomic on these filesystems.
            let mut input = fs::File::open(temp)?;
            let mut destination = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(output)?;
            let result =
                std::io::copy(&mut input, &mut destination).and_then(|_| destination.sync_all());
            drop(destination);
            if result.is_err() {
                let _ = fs::remove_file(output);
            }
            result
        }
    }
}

/// Stage a complete output beside its destination. Failed writes are discarded.
/// Without replacement, publication uses a hard link or an exclusive copy.
pub fn publish(
    output: &Path,
    replace: bool,
    write: impl FnOnce(&mut fs::File) -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    if !replace && output.symlink_metadata().is_ok() {
        return Err(std::io::Error::from(std::io::ErrorKind::AlreadyExists).into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // create_new avoids following a preexisting temporary file or symlink.
    let (temp, mut file) = (0..100)
        .find_map(|counter| {
            let temp = parent.join(format!(".hvk-tool-{}-{counter}.tmp", std::process::id()));
            match OpenOptions::new().write(true).create_new(true).open(&temp) {
                Ok(file) => Some(Ok((temp, file))),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(e) => Some(Err(e)),
            }
        })
        .ok_or("cannot allocate temporary output file")??;
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        write(&mut file)?;
        file.sync_all()?;
        drop(file);
        if replace {
            fs::rename(&temp, output)?;
        } else {
            // Publishing via hard link fails atomically if the destination appeared.
            publish_new(&temp, output)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(&temp);
    result?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn no_hard_links_falls_back_without_overwriting() {
        let dir = std::env::temp_dir().join(format!("hvk-no-hardlinks-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let _cleanup = Directory(dir.clone());
        let temp = dir.join("temp");
        let output = dir.join("output");
        fs::write(&temp, b"compiled").unwrap();
        let unsupported =
            |_: &Path, _: &Path| Err(std::io::Error::from(std::io::ErrorKind::Unsupported));
        publish_new_with(&temp, &output, unsupported).unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"compiled");
        fs::write(&temp, b"replacement").unwrap();
        assert!(publish_new_with(&temp, &output, unsupported).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"compiled");
    }
}
