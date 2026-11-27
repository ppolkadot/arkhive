use std::error::Error;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use certgen::{CaPem, ServerPem, generate_ca, issue_server_cert};
use clap::Parser;

#[derive(Parser)]
#[command(name = "arkhive-certgen", version, about)]
struct Cli {
    #[arg(long, value_name = "DIR", default_value = "certs")]
    out: PathBuf,

    #[arg(long = "host", value_name = "NAME_OR_IP")]
    hosts: Vec<String>,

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

    report(reused, &paths, &server);
    Ok(())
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

fn report(reused: bool, paths: &Paths, server: &ServerPem) {
    let ca_state = if reused { "reused" } else { "created" };
    println!("CA {ca_state}");
    println!("  certificate: {}", paths.ca_cert.display());
    println!("  key:         {}", paths.ca_key.display());
    println!("server certificate issued");
    println!("  chain:       {}", paths.server_cert.display());
    println!("  key:         {}", paths.server_key.display());
    println!("  SANs:        {}", server.sans.join(", "));
}
