use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustls::ServerConfig;
use rustls::crypto::ring::default_provider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TlsError {
    #[error("{what} file {} not found, run `cargo run -p certgen` to create certificates", .path.display())]
    Missing { what: &'static str, path: PathBuf },
    #[error("cannot read {what} file {}: {reason}", .path.display())]
    Unreadable {
        what: &'static str,
        path: PathBuf,
        reason: String,
    },
    #[error("no certificate found in {}", .0.display())]
    NoCertificate(PathBuf),
    #[error("tls configuration rejected: {0}")]
    Config(#[from] rustls::Error),
}

pub fn server_config(cert_path: &Path, key_path: &Path) -> Result<Arc<ServerConfig>, TlsError> {
    let chain = load_chain(cert_path)?;
    let key = load_key(key_path)?;
    let mut config = ServerConfig::builder_with_provider(Arc::new(default_provider()))
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(chain, key)?;
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

fn load_chain(path: &Path) -> Result<Vec<CertificateDer<'static>>, TlsError> {
    ensure_exists("certificate", path)?;
    let chain = CertificateDer::pem_file_iter(path)
        .map_err(|error| unreadable("certificate", path, &error))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| unreadable("certificate", path, &error))?;
    if chain.is_empty() {
        return Err(TlsError::NoCertificate(path.to_owned()));
    }
    Ok(chain)
}

fn load_key(path: &Path) -> Result<PrivateKeyDer<'static>, TlsError> {
    ensure_exists("private key", path)?;
    PrivateKeyDer::from_pem_file(path).map_err(|error| unreadable("private key", path, &error))
}

fn ensure_exists(what: &'static str, path: &Path) -> Result<(), TlsError> {
    if path.is_file() {
        Ok(())
    } else {
        Err(TlsError::Missing {
            what,
            path: path.to_owned(),
        })
    }
}

fn unreadable(what: &'static str, path: &Path, error: &dyn std::fmt::Display) -> TlsError {
    TlsError::Unreadable {
        what,
        path: path.to_owned(),
        reason: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_files_point_to_certgen() {
        let error = server_config(Path::new("nope.pem"), Path::new("nope.key"))
            .err()
            .unwrap();
        assert!(matches!(error, TlsError::Missing { .. }));
        assert!(error.to_string().contains("cargo run -p certgen"));
    }
}
