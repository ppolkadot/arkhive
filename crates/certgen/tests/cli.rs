use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn certgen(directory: &Path) -> Output {
    let output = Command::new(env!("CARGO_BIN_EXE_arkhive-certgen"))
        .current_dir(directory)
        .args(["--env-file", ".env"])
        .output()
        .unwrap();
    assert!(output.status.success(), "certgen failed");
    output
}

#[test]
fn creates_env_once_with_64_hex_digits_and_never_prints_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".env");
    let first = certgen(dir.path());
    let contents = fs::read_to_string(&path).unwrap();
    let secret = contents
        .strip_prefix("ARKHIVE_TOKEN_SECRET=")
        .and_then(|line| line.strip_suffix('\n'))
        .expect("expected one token secret with a trailing newline");
    assert_eq!(secret.len(), 64);
    assert!(secret.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let second = certgen(dir.path());
    assert!(fs::read_to_string(&path).unwrap() == contents);
    for (output, status) in [(first, "Created .env"), (second, "Kept existing .env")] {
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(status));
        assert!(!stdout.contains(secret));
        assert!(!String::from_utf8_lossy(&output.stderr).contains(secret));
    }
}

#[test]
fn leaves_an_existing_env_file_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".env");
    let contents = b"# Kept as written\r\nARKHIVE_USERS=\r\n";
    fs::write(&path, contents).unwrap();
    let output = certgen(dir.path());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Kept existing .env"));
    assert!(fs::read(path).unwrap() == contents);
}
