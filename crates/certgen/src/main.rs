use std::error::Error;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use certgen::{CaPem, ServerPem, generate_ca, issue_server_cert};
use clap::Parser;
use ring::rand::{SecureRandom, SystemRandom};
use zeroize::Zeroizing;

#[derive(Parser)]
#[command(name = "arkhive-certgen", version, about)]
struct Cli {
    #[arg(long, value_name = "DIR", default_value = "certs")]
    out: PathBuf,

    #[arg(long = "host", value_name = "NAME_OR_IP")]
    hosts: Vec<String>,

    #[arg(long, value_name = "PATH")]
    env_file: Option<PathBuf>,

    #[arg(long)]
    force: bool,
}

struct Paths {
    ca_cert: PathBuf,
    ca_key: PathBuf,
    server_cert: PathBuf,
    server_key: PathBuf,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(&cli.out)?;
    let paths = Paths {
        ca_cert: cli.out.join("ca.pem"),
        ca_key: cli.out.join("ca.key"),
        server_cert: cli.out.join("server.pem"),
        server_key: cli.out.join("server.key"),
    };

    let existing = if cli.force {
        None
    } else {
        load_ca(&paths.ca_cert, &paths.ca_key)?
    };
    let reused = existing.is_some();
    let ca = match existing {
        Some(ca) => ca,
        None => {
            let ca = generate_ca()?;
            write_file(&paths.ca_cert, &ca.cert, false)?;
            write_file(&paths.ca_key, &ca.key, true)?;
            ca
        }
    };

    let server = issue_server_cert(&ca.cert, &ca.key, &cli.hosts)?;
    write_file(&paths.server_cert, &server.chain, false)?;
    write_file(&paths.server_key, &server.key, true)?;

    print_summary(reused, &paths, &server);
    if let Some(path) = cli.env_file {
        let created = create_env_file(&path).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", path.display()))
        })?;
        if created {
            println!("Created {}", path.display());
        } else {
            println!("Kept existing {}", path.display());
        }
    }
    Ok(())
}

fn create_env_file(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let mut secret = Zeroizing::new([0u8; 32]);
    SystemRandom::new()
        .fill(secret.as_mut())
        .map_err(|_| io::Error::other("could not generate a token secret"))?;
    let mut encoded = Zeroizing::new([0u8; 64]);
    hex::encode_to_slice(secret.as_ref(), encoded.as_mut()).map_err(io::Error::other)?;

    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(b"ARKHIVE_TOKEN_SECRET=")?;
    file.write_all(encoded.as_ref())?;
    file.write_all(b"\n")?;
    match file.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error),
    }
}

fn load_ca(cert_path: &Path, key_path: &Path) -> Result<Option<CaPem>, Box<dyn Error>> {
    if !cert_path.is_file() || !key_path.is_file() {
        return Ok(None);
    }
    Ok(Some(CaPem {
        cert: fs::read_to_string(cert_path)?,
        key: fs::read_to_string(key_path)?,
    }))
}

fn write_file(path: &Path, contents: &str, private: bool) -> Result<(), Box<dyn Error>> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options.open(path)?;
    file.write_all(contents.as_bytes())?;
    Ok(())
}

fn print_summary(reused: bool, paths: &Paths, server: &ServerPem) {
    let ca_state = if reused { "reused" } else { "created" };
    println!("CA {ca_state}");
    println!("  certificate: {}", paths.ca_cert.display());
    println!("  key:         {}", paths.ca_key.display());
    println!("server certificate issued");
    println!("  chain:       {}", paths.server_cert.display());
    println!("  key:         {}", paths.server_key.display());
    println!("  SANs:        {}", server.sans.join(", "));
}
