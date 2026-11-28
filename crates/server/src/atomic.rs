use std::io::{self, Write};
use std::path::Path;

use tempfile::NamedTempFile;

pub fn stage(path: &Path, bytes: &[u8]) -> io::Result<NamedTempFile> {
    let parent = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

pub fn commit(mut temp: NamedTempFile, path: &Path, replace: bool) -> io::Result<()> {
    for delay in [Some(15), Some(30), Some(60), None] {
        let result = if replace {
            temp.persist(path)
        } else {
            temp.persist_noclobber(path)
        };
        match result {
            Ok(_) => return Ok(()),
            Err(error) => {
                if let Some(delay) = delay
                    && cfg!(windows)
                    && matches!(error.error.raw_os_error(), Some(5 | 32))
                {
                    temp = error.file;
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                } else {
                    return Err(error.error);
                }
            }
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_exclusive_commit_preserves_old_bytes_and_cleans_staging() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("existing");
        std::fs::write(&path, b"previous").unwrap();
        let temp = stage(&path, b"replacement").unwrap();
        let staging = temp.path().to_owned();
        assert_eq!(
            commit(temp, &path, false).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
        assert!(!staging.exists());
    }

    #[cfg(windows)]
    #[test]
    fn blocked_replace_keeps_old_bytes() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("locked");
        std::fs::write(&path, b"previous").unwrap();
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        let temp = stage(&path, b"replacement").unwrap();
        let staging = temp.path().to_owned();
        assert!(commit(temp, &path, true).is_err());
        drop(reader);
        assert_eq!(std::fs::read(&path).unwrap(), b"previous");
        assert!(!staging.exists());
    }
}
