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
