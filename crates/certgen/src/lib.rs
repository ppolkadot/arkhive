use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa,
    Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use time::{Duration, OffsetDateTime};

pub const CA_COMMON_NAME: &str = "Arkhive Local Development CA";
pub const SERVER_COMMON_NAME: &str = "arkhive-server";
pub const CA_VALIDITY_DAYS: i64 = 365 * 5;
pub const SERVER_VALIDITY_DAYS: i64 = 365;

const DEFAULT_HOSTS: [&str; 3] = ["localhost", "127.0.0.1", "::1"];
const BACKDATE: Duration = Duration::days(1);

#[derive(Debug)]
pub enum Error {
    InvalidHost(String),
    Certificate(rcgen::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::InvalidHost(host) => write!(f, "invalid host name or IP address: {host:?}"),
            Error::Certificate(source) => write!(f, "certificate error: {source}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::InvalidHost(_) => None,
            Error::Certificate(source) => Some(source),
        }
    }
}

impl From<rcgen::Error> for Error {
    fn from(source: rcgen::Error) -> Self {
        Error::Certificate(source)
    }
}

#[derive(Clone)]
pub struct CaPem {
    pub cert: String,
    pub key: String,
}

#[derive(Clone)]
pub struct ServerPem {
    pub cert: String,
    pub chain: String,
    pub key: String,
    pub sans: Vec<String>,
}

pub fn generate_ca() -> Result<CaPem, Error> {
    let key = KeyPair::generate()?;
    let now = OffsetDateTime::now_utc();

    let mut params = CertificateParams::default();
    params.distinguished_name = common_name(CA_COMMON_NAME);
    params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    params.not_before = now - BACKDATE;
    params.not_after = now + Duration::days(CA_VALIDITY_DAYS);

    let cert = params.self_signed(&key)?;
    Ok(CaPem {
        cert: cert.pem(),
        key: key.serialize_pem(),
    })
}

pub fn issue_server_cert(
    ca_cert_pem: &str,
    ca_key_pem: &str,
    extra_hosts: &[String],
) -> Result<ServerPem, Error> {
    let sans = server_sans(extra_hosts)?;
    let labels = sans.iter().map(san_label).collect();

    let ca_key = KeyPair::from_pem(ca_key_pem)?;
    let issuer = Issuer::from_ca_cert_pem(ca_cert_pem, ca_key)?;
    let key = KeyPair::generate()?;
    let now = OffsetDateTime::now_utc();

    let mut params = CertificateParams::default();
    params.distinguished_name = common_name(SERVER_COMMON_NAME);
    params.subject_alt_names = sans;
    params.is_ca = IsCa::ExplicitNoCa;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    params.use_authority_key_identifier_extension = true;
    params.not_before = now - BACKDATE;
    params.not_after = now + Duration::days(SERVER_VALIDITY_DAYS);

    let cert = params.signed_by(&key, &issuer)?.pem();
    let chain = format!("{}{}", with_trailing_newline(&cert), ca_cert_pem);
    Ok(ServerPem {
        cert,
        chain,
        key: key.serialize_pem(),
        sans: labels,
    })
}

pub fn server_sans(extra_hosts: &[String]) -> Result<Vec<SanType>, Error> {
    let hosts = DEFAULT_HOSTS
        .iter()
        .copied()
        .chain(extra_hosts.iter().map(String::as_str));
    let mut sans: Vec<SanType> = Vec::new();
    for host in hosts {
        let san = parse_host(host)?;
        if !sans.contains(&san) {
            sans.push(san);
        }
    }
    Ok(sans)
}

fn parse_host(host: &str) -> Result<SanType, Error> {
    let host = host.trim();
    if host.is_empty() {
        return Err(Error::InvalidHost(host.to_owned()));
    }
    if let Ok(ip) = IpAddr::from_str(host) {
        return Ok(SanType::IpAddress(ip));
    }
    host.to_owned()
        .try_into()
        .map(SanType::DnsName)
        .map_err(|_| Error::InvalidHost(host.to_owned()))
}

fn san_label(san: &SanType) -> String {
    match san {
        SanType::DnsName(name) => name.to_string(),
        SanType::IpAddress(ip) => ip.to_string(),
        other => format!("{other:?}"),
    }
}

fn common_name(name: &str) -> DistinguishedName {
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, name);
    dn
}

fn with_trailing_newline(pem: &str) -> String {
    if pem.ends_with('\n') {
        pem.to_owned()
    } else {
        format!("{pem}\n")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rustls::RootCertStore;
    use rustls::client::WebPkiServerVerifier;
    use rustls::client::danger::ServerCertVerifier;
    use rustls::crypto::ring::default_provider;
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};

    use super::*;

    fn verifier_for(ca_pem: &str) -> Arc<WebPkiServerVerifier> {
        let mut roots = RootCertStore::empty();
        roots
            .add(CertificateDer::from_pem_slice(ca_pem.as_bytes()).unwrap())
            .unwrap();
        WebPkiServerVerifier::builder_with_provider(Arc::new(roots), Arc::new(default_provider()))
            .build()
            .unwrap()
    }

    fn verify(
        verifier: &WebPkiServerVerifier,
        chain_pem: &str,
        server_name: &str,
    ) -> Result<(), rustls::Error> {
        let mut certs = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let leaf = certs.remove(0);
        let name = ServerName::try_from(server_name).unwrap();
        verifier
            .verify_server_cert(&leaf, &certs, &name, &[], UnixTime::now())
            .map(|_| ())
    }

    fn issue(ca: &CaPem, hosts: &[&str]) -> ServerPem {
        let hosts: Vec<String> = hosts.iter().map(|h| (*h).to_owned()).collect();
        issue_server_cert(&ca.cert, &ca.key, &hosts).unwrap()
    }

    #[test]
    fn leaf_verifies_for_localhost_and_loopback_addresses() {
        let ca = generate_ca().unwrap();
        let server = issue(&ca, &[]);
        let verifier = verifier_for(&ca.cert);
        for name in ["localhost", "127.0.0.1", "::1"] {
            verify(&verifier, &server.chain, name).unwrap();
        }
    }

    #[test]
    fn leaf_alone_verifies_without_chain() {
        let ca = generate_ca().unwrap();
        let server = issue(&ca, &[]);
        let verifier = verifier_for(&ca.cert);
        verify(&verifier, &server.cert, "localhost").unwrap();
    }

    #[test]
    fn leaf_rejects_unlisted_host() {
        let ca = generate_ca().unwrap();
        let server = issue(&ca, &[]);
        let verifier = verifier_for(&ca.cert);
        assert!(verify(&verifier, &server.chain, "evil.example").is_err());
        assert!(verify(&verifier, &server.chain, "10.1.2.3").is_err());
    }

    #[test]
    fn leaf_rejects_other_ca() {
        let ca = generate_ca().unwrap();
        let other = generate_ca().unwrap();
        let server = issue(&ca, &[]);
        let verifier = verifier_for(&other.cert);
        assert!(verify(&verifier, &server.chain, "localhost").is_err());
    }

    #[test]
    fn extra_hosts_are_covered() {
        let ca = generate_ca().unwrap();
        let server = issue(&ca, &["files.internal.test", "192.168.1.20"]);
        let verifier = verifier_for(&ca.cert);
        for name in ["localhost", "files.internal.test", "192.168.1.20"] {
            verify(&verifier, &server.chain, name).unwrap();
        }
        assert_eq!(
            server.sans,
            [
                "localhost",
                "127.0.0.1",
                "::1",
                "files.internal.test",
                "192.168.1.20"
            ]
        );
    }

    #[test]
    fn duplicate_hosts_are_listed_once() {
        let ca = generate_ca().unwrap();
        let server = issue(&ca, &["localhost", "127.0.0.1"]);
        assert_eq!(server.sans, ["localhost", "127.0.0.1", "::1"]);
    }

    #[test]
    fn reissue_with_existing_ca_still_verifies() {
        let ca = generate_ca().unwrap();
        let first = issue(&ca, &[]);
        let second = issue(&ca, &["files.internal.test"]);
        assert_ne!(first.key, second.key);
        assert_ne!(first.cert, second.cert);
        let verifier = verifier_for(&ca.cert);
        verify(&verifier, &first.chain, "localhost").unwrap();
        verify(&verifier, &second.chain, "localhost").unwrap();
        verify(&verifier, &second.chain, "files.internal.test").unwrap();
    }

    #[test]
    fn chain_is_leaf_then_ca() {
        let ca = generate_ca().unwrap();
        let server = issue(&ca, &[]);
        assert!(server.chain.starts_with(server.cert.trim_end()));
        assert!(server.chain.ends_with(&ca.cert));
        let count = CertificateDer::pem_slice_iter(server.chain.as_bytes()).count();
        assert_eq!(count, 2);
    }

    #[test]
    fn invalid_hosts_are_rejected() {
        let ca = generate_ca().unwrap();
        for host in ["", "  ", "bad host\u{e9}"] {
            let result = issue_server_cert(&ca.cert, &ca.key, &[host.to_owned()]);
            assert!(matches!(result, Err(Error::InvalidHost(_))), "{host:?}");
        }
    }

    #[test]
    fn garbage_ca_is_rejected() {
        assert!(issue_server_cert("nope", "nope", &[]).is_err());
    }
}
