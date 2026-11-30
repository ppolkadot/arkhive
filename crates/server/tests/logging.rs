mod common;

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use reqwest::StatusCode;
use serde_json::json;
use shared::Document;

#[derive(Clone, Default)]
struct Buffer(Arc<Mutex<Vec<u8>>>);

impl Write for Buffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn document_logs_omit_credentials_and_content() {
    const PASSWORD: &str = "logging-password-canary-8810";
    const TITLE: &str = "Uppercase Title Canary 4259";
    const BODY: &str = "Logging body canary 3391";
    let buffer = Buffer::default();
    let writer = buffer.clone();
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_span_events(tracing_subscriber::fmt::format::FmtSpan::FULL)
        .with_writer(move || writer.clone())
        .try_init()
        .unwrap();

    let server = common::start_with_accounts(
        vec![common::record(
            "writer",
            PASSWORD,
            shared::Role::Staff,
            true,
        )],
        "",
    )
    .await;
    let token = server.login_token("writer", PASSWORD).await;
    let response = server.client.post(server.url("/documents")).bearer_auth(&token)
        .json(&json!({"title":TITLE,"department":"Operations","tags":[],"access":"internal","body":BODY}))
        .send().await.unwrap();
    assert_eq!(response.status(), StatusCode::CREATED);
    let document: Document = common::json(response).await;
    let response = server
        .get(&format!("/documents/{}", document.meta.id), Some(&token))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    drop(response);
    drop(server);

    let bytes = buffer.0.lock().unwrap();
    let logs = std::str::from_utf8(&bytes).unwrap();
    assert!(
        logs.lines()
            .any(|line| line.contains("audit:") && line.contains("action=\"create\""))
    );
    assert!(
        logs.lines()
            .any(|line| line.contains("access:") && line.contains("action=\"view\""))
    );
    for canary in [PASSWORD, &token, TITLE, BODY] {
        assert!(!logs.contains(canary));
    }
}
