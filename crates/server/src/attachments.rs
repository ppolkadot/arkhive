use std::fs::{self, DirEntry, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use axum::extract::Multipart;
use axum::extract::multipart::MultipartError;
use axum::http::StatusCode;
use shared::AttachmentInfo;
use shared::api::{ATTACHMENT_EXTENSIONS, FILES, MAX_ATTACHMENT_BYTES, MAX_ATTACHMENTS};

use crate::atomic;
use crate::error::AppError;
use crate::index::{is_valid_id, normalize};

pub const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);
const NAME_LIMIT: usize = 100;

pub fn valid_document_id(id: &str) -> bool {
    is_valid_id(id) && !reserved(id)
}

pub async fn read_upload(mut multipart: Multipart) -> Result<(String, Vec<u8>), AppError> {
    let mut field = multipart
        .next_field()
        .await
        .map_err(multipart_error)?
        .ok_or_else(|| AppError::bad_request("One attachment is required"))?;
    let name = field
        .file_name()
        .and_then(sanitize)
        .ok_or(AppError::UnsupportedAttachmentType)?;
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
        if chunk.len() > MAX_ATTACHMENT_BYTES - bytes.len() {
            return Err(AppError::PayloadTooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    drop(field);
    if multipart
        .next_field()
        .await
        .map_err(multipart_error)?
        .is_some()
    {
        return Err(AppError::bad_request("Send one attachment per request"));
    }
    if !valid_content(&name, &bytes) {
        return Err(AppError::UnsupportedAttachmentType);
    }
    Ok((name, bytes))
}

pub fn store(
    root: &Path,
    id: &str,
    name: &str,
    bytes: &[u8],
    before_commit: impl FnOnce() -> Result<(), AppError>,
) -> Result<AttachmentInfo, AppError> {
    let dir = directory(root, id, true)?.ok_or(AppError::NotFound)?;
    let mut occupied = Vec::new();
    let mut count = 0;
    for entry in fs::read_dir(&dir).map_err(storage_error)? {
        let entry = entry.map_err(storage_error)?;
        if entry_info(&entry)?.is_some() {
            count += 1;
        }
        occupied.push(entry.file_name().to_string_lossy().into_owned());
    }
    if count >= MAX_ATTACHMENTS {
        return Err(AppError::AttachmentLimitReached);
    }
    let name = available_name(name, &occupied)
        .ok_or_else(|| AppError::Conflict("Attachment name is unavailable".to_owned()))?;
    let path = dir.join(&name);
    let temp = atomic::stage(&path, bytes).map_err(storage_error)?;
    before_commit()?;
    atomic::commit(temp, &path, false).map_err(storage_error)?;
    Ok(AttachmentInfo {
        name,
        size: bytes.len() as u64,
    })
}

pub fn list(root: &Path, id: &str) -> Result<Vec<AttachmentInfo>, AppError> {
    let mut files = Vec::new();
    if let Some(dir) = directory(root, id, false)? {
        for entry in fs::read_dir(dir).map_err(storage_error)? {
            if let Some(info) = entry_info(&entry.map_err(storage_error)?)? {
                files.push(info);
            }
        }
    }
    files.sort_unstable_by(|left, right| left.name.cmp(&right.name));
    Ok(files)
}

pub fn download(root: &Path, id: &str, name: &str) -> Result<(File, u64), AppError> {
    let path = find(root, id, name)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(storage_error)?;
    let metadata = file.metadata().map_err(storage_error)?;
    if !metadata.is_file() || is_link(&metadata) {
        return Err(AppError::NotFound);
    }
    let len = metadata.len();
    if len > MAX_ATTACHMENT_BYTES as u64 {
        return Err(AppError::PayloadTooLarge);
    }
    Ok((file, len))
}

pub fn delete(root: &Path, id: &str, name: &str) -> Result<(), AppError> {
    fs::remove_file(find(root, id, name)?).map_err(storage_error)
}

fn find(root: &Path, id: &str, name: &str) -> Result<PathBuf, AppError> {
    if !is_stored_name(name) {
        return Err(AppError::NotFound);
    }
    let dir = directory(root, id, false)?.ok_or(AppError::NotFound)?;
    for entry in fs::read_dir(dir).map_err(storage_error)? {
        let entry = entry.map_err(storage_error)?;
        if entry.file_name() == name && entry_info(&entry)?.is_some() {
            return Ok(entry.path());
        }
    }
    Err(AppError::NotFound)
}

fn entry_info(entry: &DirEntry) -> Result<Option<AttachmentInfo>, AppError> {
    let file_name = entry.file_name();
    let Some(name) = file_name.to_str().filter(|name| is_stored_name(name)) else {
        return Ok(None);
    };
    let metadata = match entry.metadata() {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(storage_error(error)),
    };
    Ok(
        (metadata.is_file() && !is_link(&metadata)).then(|| AttachmentInfo {
            name: name.to_owned(),
            size: metadata.len(),
        }),
    )
}

fn directory(root: &Path, id: &str, create: bool) -> Result<Option<PathBuf>, AppError> {
    if !valid_document_id(id) {
        return Err(AppError::NotFound);
    }
    let files = root.join(FILES);
    let parent = files.join(id);
    for dir in [&files, &parent] {
        let metadata = match fs::symlink_metadata(dir) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                if !create {
                    return Ok(None);
                }
                match fs::create_dir(dir) {
                    Ok(()) => {}
                    Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(storage_error(error)),
                }
                fs::symlink_metadata(dir).map_err(storage_error)?
            }
            Err(error) => return Err(storage_error(error)),
        };
        if !metadata.is_dir() || is_link(&metadata) {
            return Err(AppError::NotFound);
        }
    }
    Ok(Some(parent))
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

fn sanitize(input: &str) -> Option<String> {
    let normalized = normalize(input.trim_end_matches(['.', ' ']));
    let (stem, extension) = normalized.rsplit_once('.')?;
    if !ATTACHMENT_EXTENSIONS.contains(&extension) {
        return None;
    }
    let stem = stem
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if stem.is_empty() {
        return None;
    }
    let stem = if reserved(&stem) {
        format!("file-{stem}")
    } else {
        stem
    };
    Some(with_suffix(&stem, extension, ""))
}

fn reserved(stem: &str) -> bool {
    matches!(stem, "con" | "prn" | "aux" | "nul")
        || matches!(
            stem.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        )
}

fn is_stored_name(name: &str) -> bool {
    name.len() <= NAME_LIMIT
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
        && sanitize(name).as_deref() == Some(name)
}

fn with_suffix(stem: &str, extension: &str, suffix: &str) -> String {
    let max_stem = NAME_LIMIT - extension.len() - suffix.len() - 1;
    let stem = stem[..stem.len().min(max_stem)].trim_end_matches('-');
    format!("{stem}{suffix}.{extension}")
}

fn available_name(name: &str, occupied: &[String]) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    let taken = |candidate: &str| {
        occupied
            .iter()
            .any(|name| name.eq_ignore_ascii_case(candidate))
    };
    if !taken(name) {
        return Some(name.to_owned());
    }
    (2..=99)
        .map(|number| with_suffix(stem, extension, &format!("-{number}")))
        .find(|candidate| !taken(candidate))
}

fn valid_content(name: &str, bytes: &[u8]) -> bool {
    match name.rsplit_once('.').map(|(_, extension)| extension) {
        Some("png") => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        Some("jpg" | "jpeg") => bytes.starts_with(b"\xff\xd8\xff"),
        Some("pdf") => bytes.starts_with(b"%PDF-"),
        Some("txt" | "csv") => {
            ![b"PK\x03\x04", b"PK\x05\x06", b"PK\x07\x08"]
                .iter()
                .any(|signature| bytes.starts_with(*signature))
                && !bytes.contains(&0)
                && str::from_utf8(bytes).is_ok()
        }
        _ => false,
    }
}

pub fn multipart_error(error: MultipartError) -> AppError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        AppError::PayloadTooLarge
    } else {
        AppError::bad_request("Malformed attachment upload")
    }
}

fn storage_error(error: io::Error) -> AppError {
    match error.kind() {
        io::ErrorKind::NotFound => AppError::NotFound,
        io::ErrorKind::AlreadyExists => {
            AppError::Conflict("Attachment name is unavailable".to_owned())
        }
        _ => AppError::internal(format!("attachment storage: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_names_for_windows_and_urls() {
        for (input, expected) in [
            ("../../Report.TXT", "report.txt"),
            ("..\\private\\Relação_nova.PDF", "private-relacao-nova.pdf"),
            ("a:b\0c.TXT", "a-b-c.txt"),
            ("--check- .PNG. ", "check.png"),
            ("CoN.pdf", "file-con.pdf"),
            ("AUX.csv", "file-aux.csv"),
            ("COM1.txt", "file-com1.txt"),
            ("lpt9.jpg", "file-lpt9.jpg"),
            ("com0.txt", "file-com0.txt"),
            ("a<b>c\"d|e?f*g.txt", "a-b-c-d-e-f-g.txt"),
        ] {
            assert_eq!(sanitize(input).as_deref(), Some(expected));
        }
        assert!(sanitize("... .txt").is_none());
        assert!(sanitize("<>|?*.txt").is_none());
        let edge = sanitize(&format!("{}-tail.txt", "a".repeat(NAME_LIMIT - 4))).unwrap();
        assert!(edge.len() <= NAME_LIMIT);
        assert!(!edge.trim_end_matches(".txt").ends_with('-'));
        assert!(sanitize("word.docx").is_none());
        assert!(!valid_document_id("../doc"));
        assert!(!valid_document_id("con"));
    }

    #[test]
    fn suffixes_fit_and_avoid_case_insensitive_collisions() {
        let long = sanitize(&format!("{}.JPEG", "á".repeat(135))).unwrap();
        assert_eq!(long.len(), NAME_LIMIT);
        assert!(long.ends_with(".jpeg"));
        let collision = available_name(&long, &[long.to_ascii_uppercase()]).unwrap();
        assert_eq!(collision.len(), NAME_LIMIT);
        assert!(collision.ends_with("-2.jpeg"));
        assert_eq!(
            available_name("file.txt", &["File.txt".into(), "FILE-2.TXT".into()]).as_deref(),
            Some("file-3.txt"),
        );
    }
}
