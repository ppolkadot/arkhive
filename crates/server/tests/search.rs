mod common;

use common::{TestServer, json, start};
use shared::api::{DEFAULT_SEARCH_LIMIT, MAX_QUERY_LEN, MAX_SEARCH_LIMIT};
use shared::{ApiError, ErrorCode, SearchResponse};

async fn staff_search(server: &TestServer, query: &str) -> SearchResponse {
    let token = server.staff_token().await;
    let response = server.search(query, &token).await;
    assert_eq!(response.status(), 200, "{query}");
    json(response).await
}

fn ids(response: &SearchResponse) -> Vec<&str> {
    response
        .hits
        .iter()
        .map(|hit| hit.meta.id.as_str())
        .collect()
}

#[tokio::test]
async fn accents_are_folded() {
    let server = start().await;
    for query in [
        "politica ferias",
        "Pol\u{ed}tica de F\u{e9}rias",
        "POLITICA",
    ] {
        let response = staff_search(&server, query).await;
        assert_eq!(response.hits[0].meta.id, "politica-ferias", "{query}");
        assert_eq!(response.hits[0].meta.title, "Pol\u{ed}tica de F\u{e9}rias");
    }
}

#[tokio::test]
async fn stop_words_only_give_an_empty_response() {
    let server = start().await;
    let response = staff_search(&server, "de a e the and").await;
    assert_eq!(response.total, 0);
    assert!(response.hits.is_empty());
}

#[tokio::test]
async fn typo_in_title_outranks_typo_in_body() {
    let server = start().await;
    let response = staff_search(&server, "pasword").await;
    assert_eq!(ids(&response), ["password-policy", "vpn-guide"]);
}

#[tokio::test]
async fn prefixes_match_title_words() {
    let server = start().await;
    let response = staff_search(&server, "polit").await;
    assert_eq!(ids(&response), ["politica-ferias"]);
}

#[tokio::test]
async fn title_matches_outrank_body_matches() {
    let server = start().await;
    let response = staff_search(&server, "password").await;
    assert_eq!(ids(&response), ["password-policy", "vpn-guide"]);
    assert!(response.hits[0].score > response.hits[1].score);
}

#[tokio::test]
async fn every_query_word_must_match() {
    let server = start().await;
    let both = staff_search(&server, "vpn password").await;
    assert_eq!(ids(&both), ["vpn-guide"]);
    let impossible = staff_search(&server, "vpn nonexistentword").await;
    assert_eq!(impossible.total, 0);
    assert!(impossible.hits.is_empty());
}

#[tokio::test]
async fn blank_query_is_a_bad_request() {
    let server = start().await;
    let token = server.staff_token().await;
    for path in ["/search", "/search?q=", "/search?q=%20%20%20"] {
        let response = server.get(path, Some(&token)).await;
        assert_eq!(response.status(), 400, "{path}");
        let error: ApiError = json(response).await;
        assert_eq!(error.code, ErrorCode::BadRequest, "{path}");
    }
}

#[tokio::test]
async fn overlong_query_is_a_bad_request() {
    let server = start().await;
    let token = server.staff_token().await;

    let too_long = "a".repeat(MAX_QUERY_LEN + 1);
    let response = server.search(&too_long, &token).await;
    assert_eq!(response.status(), 400);
    let error: ApiError = json(response).await;
    assert_eq!(error.code, ErrorCode::BadRequest);

    let longest = "a".repeat(MAX_QUERY_LEN);
    assert_eq!(server.search(&longest, &token).await.status(), 200);
}

#[tokio::test]
async fn limit_is_clamped_and_total_is_not() {
    let server = start().await;
    let token = server.staff_token().await;

    let default: SearchResponse = json(server.search("bulk", &token).await).await;
    assert_eq!(default.total, 55);
    assert_eq!(default.hits.len(), DEFAULT_SEARCH_LIMIT);

    for (limit, expected) in [("1", 1), ("0", 1), ("7", 7), ("1000", MAX_SEARCH_LIMIT)] {
        let response = server
            .client
            .get(server.url("/search"))
            .query(&[("q", "bulk"), ("limit", limit)])
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200, "limit={limit}");
        let body: SearchResponse = json(response).await;
        assert_eq!(body.hits.len(), expected, "limit={limit}");
        assert_eq!(body.total, 55, "limit={limit}");
    }
}

#[tokio::test]
async fn unparsable_limit_is_a_bad_request() {
    let server = start().await;
    let token = server.staff_token().await;
    for limit in ["abc", "-1", "1.5"] {
        let response = server
            .client
            .get(server.url("/search"))
            .query(&[("q", "bulk"), ("limit", limit)])
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 400, "limit={limit}");
        let error: ApiError = json(response).await;
        assert_eq!(error.code, ErrorCode::BadRequest);
    }
}

#[tokio::test]
async fn snippets_contain_the_match_and_stay_short() {
    let server = start().await;
    let response = staff_search(&server, "reimbursement").await;
    assert_eq!(ids(&response), ["expense-claims"]);
    let snippet = &response.hits[0].snippet;
    assert!(snippet.contains("reimbursement"), "{snippet}");
    assert!(
        snippet.chars().count() <= 170,
        "{}",
        snippet.chars().count()
    );
    assert!(!snippet.contains(['#', '*', '`', '\n']), "{snippet}");
}

fn highlighted(snippet: &str, range: (u32, u32)) -> String {
    snippet
        .chars()
        .skip(range.0 as usize)
        .take((range.1 - range.0) as usize)
        .collect()
}

#[tokio::test]
async fn highlight_marks_the_match_inside_the_snippet() {
    let server = start().await;
    let response = staff_search(&server, "reimbursement").await;
    let hit = &response.hits[0];
    let range = hit.highlight.expect("highlight");
    assert_eq!(highlighted(&hit.snippet, range), "reimbursement");

    let response = staff_search(&server, "ferias").await;
    let hit = &response.hits[0];
    let range = hit.highlight.expect("highlight");
    assert_eq!(
        highlighted(&hit.snippet, range).to_lowercase(),
        "f\u{e9}rias"
    );
}

#[tokio::test]
async fn heading_and_next_paragraph_are_separated() {
    let server = start().await;
    let response = staff_search(&server, "submit").await;
    let hit = &response.hits[0];
    assert_eq!(hit.meta.id, "expense-claims");
    assert!(
        hit.snippet
            .starts_with("Expense Claims \u{b7} Submit every receipt"),
        "{}",
        hit.snippet
    );
    assert_eq!(
        highlighted(&hit.snippet, hit.highlight.expect("highlight")),
        "Submit"
    );
}

#[tokio::test]
async fn highlight_is_optional_on_the_wire() {
    let server = start().await;
    let token = server.staff_token().await;
    let body: serde_json::Value = json(server.search("pasword", &token).await).await;
    let mut older = body.clone();
    for hit in older["hits"].as_array_mut().unwrap() {
        hit.as_object_mut().unwrap().remove("highlight");
    }
    let parsed: SearchResponse = serde_json::from_value(older).unwrap();
    assert!(parsed.hits.iter().all(|hit| hit.highlight.is_none()));
}

#[tokio::test]
async fn snippet_keeps_original_accents() {
    let server = start().await;
    let response = staff_search(&server, "ferias").await;
    let hit = &response.hits[0];
    assert_eq!(hit.meta.id, "politica-ferias");
    assert!(hit.snippet.contains("f\u{e9}rias"), "{}", hit.snippet);
}

#[tokio::test]
async fn result_order_is_deterministic() {
    let server = start().await;
    let token = server.staff_token().await;
    let mut bodies = Vec::new();
    for _ in 0..3 {
        let response = server.search("holiday", &token).await;
        assert_eq!(response.status(), 200);
        bodies.push(response.bytes().await.unwrap());
    }
    assert!(bodies.windows(2).all(|pair| pair[0] == pair[1]));

    let response: SearchResponse = serde_json::from_slice(&bodies[0]).unwrap();
    assert_eq!(ids(&response), ["holiday-a", "holiday-b", "holiday-old"]);
    assert_eq!(response.query, "holiday");
}

#[tokio::test]
async fn query_is_trimmed_in_the_response() {
    let server = start().await;
    let response = staff_search(&server, "  vpn  ").await;
    assert_eq!(response.query, "vpn");
    assert_eq!(ids(&response), ["vpn-guide"]);
}
