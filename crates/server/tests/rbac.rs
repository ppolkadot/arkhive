mod common;

use common::{SECRET_WORD, json, start};
use shared::{ApiError, Document, DocumentMeta, ErrorCode, SearchResponse};

const INTERNAL_IDS: [&str; 2] = ["salary-bands", "incident-runbook"];

#[tokio::test]
async fn guest_gets_same_404_for_internal_and_missing_documents() {
    let server = start().await;
    let guest = server.guest_token().await;

    let forbidden = server
        .get("/documents/incident-runbook", Some(&guest))
        .await;
    let missing = server
        .get("/documents/no-such-document", Some(&guest))
        .await;
    assert_eq!(forbidden.status(), 404);
    assert_eq!(missing.status(), 404);
    assert_eq!(forbidden.headers().len(), missing.headers().len());
    let forbidden_body = forbidden.bytes().await.unwrap();
    let missing_body = missing.bytes().await.unwrap();
    assert_eq!(forbidden_body, missing_body);

    let error: ApiError = serde_json::from_slice(&forbidden_body).unwrap();
    assert_eq!(error.code, ErrorCode::NotFound);
    assert!(!String::from_utf8_lossy(&forbidden_body).contains(SECRET_WORD));
}

#[tokio::test]
async fn staff_reads_internal_documents() {
    let server = start().await;
    let staff = server.staff_token().await;
    for id in INTERNAL_IDS {
        let response = server.get(&format!("/documents/{id}"), Some(&staff)).await;
        assert_eq!(response.status(), 200, "{id}");
        let document: Document = json(response).await;
        assert_eq!(document.meta.id, id);
        assert!(!document.body.is_empty());
    }
}

#[tokio::test]
async fn guest_reads_public_documents() {
    let server = start().await;
    let guest = server.guest_token().await;
    let response = server.get("/documents/password-policy", Some(&guest)).await;
    assert_eq!(response.status(), 200);
    let document: Document = json(response).await;
    assert_eq!(document.meta.title, "Password Policy");
    assert!(document.body.contains("password manager"));
}

#[tokio::test]
async fn document_endpoints_require_authentication() {
    let server = start().await;
    for path in ["/documents", "/documents/password-policy", "/search?q=vpn"] {
        let response = server.get(path, None).await;
        assert_eq!(response.status(), 401, "{path}");
    }
}

#[tokio::test]
async fn guest_search_for_internal_term_finds_nothing_and_leaks_nothing() {
    let server = start().await;
    let guest = server.guest_token().await;

    let response = server.search(SECRET_WORD, &guest).await;
    assert_eq!(response.status(), 200);
    let raw = response.text().await.unwrap();
    let search: SearchResponse = serde_json::from_str(&raw).unwrap();
    assert_eq!(search.query, SECRET_WORD);
    let rest = without_query(&raw);
    assert!(!rest.contains(SECRET_WORD), "{rest}");
    assert!(!rest.contains("Escalation"), "{rest}");
    assert_eq!(search.total, 0);
    assert!(search.hits.is_empty());

    let partial = server.search("zephyr", &guest).await;
    assert_eq!(partial.status(), 200);
    let raw = partial.text().await.unwrap();
    let rest = without_query(&raw);
    assert!(!rest.contains(SECRET_WORD), "{rest}");
    assert!(!rest.contains("incident-runbook"), "{rest}");
    let parsed: SearchResponse = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed.total, 0);
}

#[tokio::test]
async fn guest_search_never_matches_internal_titles_tags_or_bodies() {
    let server = start().await;
    let guest = server.guest_token().await;
    for query in [
        "escalation runbook",
        "oncall",
        "severity incident",
        "salary",
        "compensation",
    ] {
        let response = server.search(query, &guest).await;
        let search: SearchResponse = json(response).await;
        assert_eq!(search.total, 0, "{query}");
        assert!(search.hits.is_empty(), "{query}");
    }
}

#[tokio::test]
async fn staff_search_finds_internal_documents() {
    let server = start().await;
    let staff = server.staff_token().await;
    let search: SearchResponse = json(server.search(SECRET_WORD, &staff).await).await;
    assert_eq!(search.total, 1);
    assert_eq!(search.hits[0].meta.id, "incident-runbook");
    assert!(search.hits[0].snippet.contains(SECRET_WORD));
}

#[tokio::test]
async fn guest_document_list_excludes_internal() {
    let server = start().await;
    let guest = server.guest_token().await;
    let response = server.get("/documents", Some(&guest)).await;
    assert_eq!(response.status(), 200);
    let raw = response.text().await.unwrap();
    assert!(!raw.contains(SECRET_WORD));
    let metas: Vec<DocumentMeta> = serde_json::from_str(&raw).unwrap();
    assert!(metas.iter().any(|meta| meta.id == "password-policy"));
    for meta in &metas {
        assert!(!INTERNAL_IDS.contains(&meta.id.as_str()), "{}", meta.id);
        assert_eq!(meta.access, shared::AccessLevel::Public);
    }
}

#[tokio::test]
async fn staff_document_list_includes_everything_newest_first() {
    let server = start().await;
    let staff = server.staff_token().await;
    let guest = server.guest_token().await;
    let staff_list: Vec<DocumentMeta> = json(server.get("/documents", Some(&staff)).await).await;
    let guest_list: Vec<DocumentMeta> = json(server.get("/documents", Some(&guest)).await).await;

    for id in INTERNAL_IDS {
        assert!(staff_list.iter().any(|meta| meta.id == id), "{id}");
    }
    assert_eq!(staff_list.len(), guest_list.len() + INTERNAL_IDS.len());
    assert!(
        staff_list
            .windows(2)
            .all(|pair| pair[0].updated >= pair[1].updated)
    );
    assert_eq!(staff_list[0].id, "incident-runbook");
}

fn without_query(raw: &str) -> String {
    let mut value: serde_json::Value = serde_json::from_str(raw).unwrap();
    if let Some(object) = value.as_object_mut() {
        object.remove("query");
    }
    value.to_string()
}
