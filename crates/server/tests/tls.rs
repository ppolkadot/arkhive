mod common;

use std::sync::Arc;

use common::{TestServer, start};
use rustls::crypto::ring::default_provider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ProtocolVersion, RootCertStore, SupportedProtocolVersion};
use shared::HealthResponse;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

fn client_config(
    versions: &[&'static SupportedProtocolVersion],
    ca_pem: Option<&str>,
) -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    if let Some(pem) = ca_pem {
        roots
            .add(CertificateDer::from_pem_slice(pem.as_bytes()).unwrap())
            .unwrap();
    }
    let mut config = ClientConfig::builder_with_provider(Arc::new(default_provider()))
        .with_protocol_versions(versions)
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Arc::new(config)
}

async fn handshake(
    server: &TestServer,
    config: Arc<ClientConfig>,
) -> std::io::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let stream = TcpStream::connect(server.address).await?;
    let name = ServerName::try_from("127.0.0.1".to_owned()).unwrap();
    TlsConnector::from(config).connect(name, stream).await
}

#[tokio::test]
async fn tls12_only_client_cannot_connect() {
    let server = start().await;
    let config = client_config(&[&rustls::version::TLS12], Some(&server.ca_pem));
    assert!(handshake(&server, config).await.is_err());
}

#[tokio::test]
async fn client_without_the_ca_cannot_connect() {
    let server = start().await;
    let config = client_config(&[&rustls::version::TLS13], None);
    assert!(handshake(&server, config).await.is_err());

    let untrusting = reqwest::Client::builder()
        .tls_certs_only(Vec::<reqwest::Certificate>::new())
        .https_only(true)
        .build()
        .unwrap();
    let result = untrusting.get(server.url("/health")).send().await;
    assert!(result.is_err());
}

#[tokio::test]
async fn client_with_the_ca_negotiates_tls13_and_h2() {
    let server = start().await;
    let config = client_config(&[&rustls::version::TLS13], Some(&server.ca_pem));
    let stream = handshake(&server, config).await.unwrap();
    let (_, connection) = stream.get_ref();
    assert_eq!(
        connection.protocol_version(),
        Some(ProtocolVersion::TLSv1_3)
    );
    assert_eq!(connection.alpn_protocol(), Some(&b"h2"[..]));
}

#[tokio::test]
async fn http_requests_work_over_h2_and_http11() {
    let server = start().await;

    let response = server.get("/health", None).await;
    assert_eq!(response.status(), 200);
    assert_eq!(response.version(), reqwest::Version::HTTP_2);
    let health: HealthResponse = response.json().await.unwrap();
    assert_eq!(health.status, "ok");
    assert_eq!(health.version, env!("CARGO_PKG_VERSION"));

    let http1_only = reqwest::Client::builder()
        .tls_certs_only([reqwest::Certificate::from_pem(server.ca_pem.as_bytes()).unwrap()])
        .https_only(true)
        .http1_only()
        .build()
        .unwrap();
    let response = http1_only.get(server.url("/health")).send().await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.version(), reqwest::Version::HTTP_11);
}

#[tokio::test]
async fn plain_http_is_not_served() {
    let server = start().await;
    let mut stream = TcpStream::connect(server.address).await.unwrap();
    let request = b"GET /api/v1/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
    let _ = stream.write_all(request).await;
    let mut received = Vec::new();
    let _ = stream.read_to_end(&mut received).await;
    assert!(!received.starts_with(b"HTTP/"));
}
