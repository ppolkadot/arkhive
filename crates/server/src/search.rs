use shared::{Role, SearchHit, SearchResponse};
use strsim::normalized_damerau_levenshtein;

use crate::index::{Index, IndexedDoc, normalize, normalize_with_offsets, tokenize};

const TITLE_EXACT: f64 = 3.0;
const TITLE_PREFIX: f64 = 2.0;
const TITLE_FUZZY: f64 = 1.5;
const TAG: f64 = 2.0;
const TAG_PREFIX: f64 = 1.25;
const TAG_FUZZY: f64 = 1.0;
const DEPARTMENT: f64 = 1.5;
const BODY_MAX_EXACT: f64 = 2.5;
const BODY_PREFIX: f64 = 0.75;
const BODY_FUZZY: f64 = 0.5;

const PREFIX_MIN_LEN: usize = 3;
const FUZZY_MIN_LEN: usize = 4;
const FUZZY_THRESHOLD: f64 = 0.8;
const STOP_WORDS: &[&str] = &[
    "de", "da", "do", "das", "dos", "a", "o", "as", "os", "e", "em", "para", "por", "com", "um",
    "uma", "the", "of", "and", "to", "in", "for", "on", "an",
];

const SNIPPET_LEN: usize = 160;
const SNIPPET_LEAD: usize = 40;
const ELLIPSIS: char = '\u{2026}';
const HEADING_SEPARATOR: &str = " \u{b7} ";

/// Result text and the matched word inside it, as character offsets.
pub struct Snippet {
    pub text: String,
    pub highlight: Option<(u32, u32)>,
}

pub fn search(index: &Index, role: Role, query: &str, limit: usize) -> SearchResponse {
    search_department(index, role, query, limit, None)
}

pub fn search_department(
    index: &Index,
    role: Role,
    query: &str,
    limit: usize,
    department: Option<&str>,
) -> SearchResponse {
    let query = query.trim();
    let tokens = query_tokens(query);

    let mut matches: Vec<(f64, &IndexedDoc)> = if tokens.is_empty() {
        Vec::new()
    } else {
        index
            .visible(role)
            .filter(|doc| doc.in_department(department))
            .filter_map(|doc| score(doc, &tokens).map(|value| (value, doc)))
            .collect()
    };
    matches.sort_by(|(score_a, a), (score_b, b)| {
        score_b
            .total_cmp(score_a)
            .then_with(|| b.document.meta.updated.cmp(&a.document.meta.updated))
            .then_with(|| a.document.meta.id.cmp(&b.document.meta.id))
    });

    let total = matches.len();
    let hits = matches
        .into_iter()
        .take(limit)
        .map(|(value, doc)| {
            let Snippet { text, highlight } = snippet_with_highlight(&doc.document.body, &tokens);
            SearchHit {
                meta: doc.document.meta.clone(),
                score: value as f32,
                snippet: text,
                highlight,
            }
        })
        .collect();

    SearchResponse {
        query: query.to_owned(),
        total,
        hits,
    }
}

pub fn query_tokens(query: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    for token in tokenize(&normalize(query)) {
        if !STOP_WORDS.contains(&token.as_str()) && !tokens.contains(&token) {
            tokens.push(token);
        }
    }
    tokens
}

fn score(doc: &IndexedDoc, tokens: &[String]) -> Option<f64> {
    let mut total = 0.0;
    for token in tokens {
        let token_len = token.chars().count();
        let mut token_score = if doc.title_words.contains(token) {
            TITLE_EXACT
        } else {
            approximate_score(
                &doc.title_words,
                token,
                token_len,
                Some(TITLE_PREFIX),
                TITLE_FUZZY,
            )
        };
        token_score += if doc.tag_words.contains(token) {
            TAG
        } else {
            approximate_score(
                &doc.tag_words,
                token,
                token_len,
                (token_len >= PREFIX_MIN_LEN).then_some(TAG_PREFIX),
                TAG_FUZZY,
            )
        };
        if doc.department_words.contains(token) {
            token_score += DEPARTMENT;
        }
        token_score += if let Some(&frequency) = doc.body_terms.get(token) {
            f64::from(frequency).ln_1p().clamp(1.0, BODY_MAX_EXACT)
        } else {
            approximate_score(
                doc.body_terms.keys(),
                token,
                token_len,
                (token_len >= PREFIX_MIN_LEN).then_some(BODY_PREFIX),
                BODY_FUZZY,
            )
        };
        if token_score == 0.0 {
            return None;
        }
        total += token_score;
    }
    Some(total)
}

fn approximate_score<'a>(
    words: impl IntoIterator<Item = &'a String>,
    token: &str,
    token_len: usize,
    prefix: Option<f64>,
    fuzzy: f64,
) -> f64 {
    let mut best = 0.0;
    for word in words {
        if let Some(prefix) = prefix
            && word.starts_with(token)
        {
            return prefix;
        }
        if best == 0.0 && is_fuzzy_match(token, token_len, word) {
            best = fuzzy;
        }
    }
    best
}

fn is_fuzzy_match(token: &str, token_len: usize, word: &str) -> bool {
    if token_len < FUZZY_MIN_LEN {
        return false;
    }
    let word_len = word.chars().count();
    token_len.min(word_len) as f64 / token_len.max(word_len) as f64 >= FUZZY_THRESHOLD
        && normalized_damerau_levenshtein(token, word) >= FUZZY_THRESHOLD
}

pub fn snippet(body: &str, tokens: &[String]) -> String {
    snippet_with_highlight(body, tokens).text
}

pub fn snippet_with_highlight(body: &str, tokens: &[String]) -> Snippet {
    if tokens.is_empty() {
        let mut chars = body.chars();
        let head: String = chars.by_ref().take(SNIPPET_LEN - 1).collect();
        let mut text = clean(&head);
        if chars.next().is_some() {
            text.push(ELLIPSIS);
        }
        return Snippet {
            text,
            highlight: None,
        };
    }
    let chars: Vec<char> = body.chars().collect();
    let total = chars.len();
    let (normalized, offsets) = normalize_with_offsets(body);

    let anchor = first_match(&normalized, tokens).map(|(start, end)| {
        let start_index = normalized[..start].chars().count();
        let end_index = start_index + normalized[start..end].chars().count();
        let start_byte = offsets[start_index];
        let end_byte = offsets.get(end_index).copied().unwrap_or(body.len());
        (
            body[..start_byte].chars().count(),
            body[..end_byte].chars().count(),
        )
    });

    let (anchor_start, anchor_end) = anchor.unwrap_or_default();
    let match_len = anchor_end - anchor_start;
    let lead = SNIPPET_LEAD.min(SNIPPET_LEN.saturating_sub(match_len));
    let mut start = anchor_start.saturating_sub(lead);
    let mut end = (start + SNIPPET_LEN).min(total);
    start = end.saturating_sub(SNIPPET_LEN);
    if start > 0
        && !chars[start - 1].is_whitespace()
        && let Some(gap) = chars[start..anchor_start]
            .iter()
            .position(|ch| ch.is_whitespace())
    {
        start += gap + 1;
    }
    let match_end = anchor_end.min(end);
    if end < total
        && !chars[end].is_whitespace()
        && let Some(gap) = chars[match_end..end]
            .iter()
            .rposition(|ch| ch.is_whitespace())
    {
        end = match_end + gap;
    }

    let window: String = chars[start..end].iter().collect();
    let (mut text, spans) = clean_with_spans(&window);
    let lead_chars = usize::from(start > 0);
    let highlight = anchor.and_then(|_| {
        let first = anchor_start.checked_sub(start)?;
        let last = match_end.checked_sub(start)?.checked_sub(1)?;
        let from = spans.get(first)?.0;
        let to = spans.get(last)?.1;
        (from < to).then(|| ((from + lead_chars) as u32, (to + lead_chars) as u32))
    });
    if start > 0 {
        text.insert(0, ELLIPSIS);
    }
    if end < total {
        text.push(ELLIPSIS);
    }
    Snippet { text, highlight }
}

fn first_match(normalized: &str, tokens: &[String]) -> Option<(usize, usize)> {
    find_word(normalized, |word| tokens.iter().any(|token| token == word)).or_else(|| {
        find_word(normalized, |word| {
            tokens.iter().any(|token| {
                let token_len = token.chars().count();
                (token_len >= PREFIX_MIN_LEN && word.starts_with(token.as_str()))
                    || is_fuzzy_match(token, token_len, word)
            })
        })
    })
}

fn find_word(normalized: &str, matches: impl Fn(&str) -> bool) -> Option<(usize, usize)> {
    let mut word_start: Option<usize> = None;
    let sentinel = (normalized.len(), ' ');
    for (position, ch) in normalized.char_indices().chain(std::iter::once(sentinel)) {
        if ch.is_alphanumeric() {
            word_start.get_or_insert(position);
        } else if let Some(start) = word_start.take() {
            let word = &normalized[start..position];
            if matches(word) {
                return Some((start, position));
            }
        }
    }
    None
}

fn clean(text: &str) -> String {
    clean_with_spans(text).0
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    None,
    Space,
    Heading,
}

/// Strips Markdown marks and collapses whitespace. A heading line is joined to the
/// next text with a separator. Also returns, for each input character, where it
/// landed in the output as a character range (empty when it was dropped).
fn clean_with_spans(text: &str) -> (String, Vec<(usize, usize)>) {
    let mut out = String::new();
    let mut length = 0usize;
    let mut spans = Vec::with_capacity(text.len());
    let mut gap = Gap::None;
    let mut line_start = true;
    let mut heading = false;
    let mut line_has_text = false;
    for ch in text.chars() {
        if ch == '\n' {
            let next = if heading && line_has_text {
                Gap::Heading
            } else {
                Gap::Space
            };
            gap = gap.max(next);
            line_start = true;
            heading = false;
            line_has_text = false;
            spans.push((length, length));
            continue;
        }
        if ch == '#' && line_start {
            heading = true;
            spans.push((length, length));
            continue;
        }
        if matches!(ch, '#' | '*' | '`' | '>' | '~') {
            spans.push((length, length));
            continue;
        }
        if ch.is_whitespace() || ch == '|' {
            gap = gap.max(Gap::Space);
            spans.push((length, length));
            continue;
        }
        if length > 0 {
            match gap {
                Gap::Heading => {
                    out.push_str(HEADING_SEPARATOR);
                    length += HEADING_SEPARATOR.chars().count();
                }
                Gap::Space => {
                    out.push(' ');
                    length += 1;
                }
                Gap::None => {}
            }
        }
        gap = Gap::None;
        line_start = false;
        line_has_text = true;
        out.push(ch);
        spans.push((length, length + 1));
        length += 1;
    }
    (out, spans)
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use shared::{AccessLevel, Document, DocumentMeta};

    use super::*;

    fn doc(
        id: &str,
        title: &str,
        tags: &[&str],
        access: AccessLevel,
        updated: (i32, u32, u32),
        body: &str,
    ) -> Document {
        Document {
            revision: String::new(),
            meta: DocumentMeta {
                id: id.to_owned(),
                title: title.to_owned(),
                department: "Operations".to_owned(),
                tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
                access,
                updated: NaiveDate::from_ymd_opt(updated.0, updated.1, updated.2).unwrap(),
                review_due: None,
            },
            body: body.to_owned(),
        }
    }

    fn index_of(docs: Vec<Document>) -> Index {
        Index::from_documents(docs).unwrap()
    }

    fn ids(response: &SearchResponse) -> Vec<&str> {
        response
            .hits
            .iter()
            .map(|hit| hit.meta.id.as_str())
            .collect()
    }

    fn public(id: &str, title: &str, body: &str) -> Document {
        doc(id, title, &[], AccessLevel::Public, (2026, 1, 1), body)
    }

    #[test]
    fn query_tokens_are_folded_and_deduplicated() {
        assert_eq!(
            query_tokens("  Política,  politica FÉRIAS "),
            ["politica", "ferias"]
        );
        assert!(query_tokens("?!").is_empty());
    }

    #[test]
    fn portuguese_queries_fold_accents_and_ignore_stop_words() {
        let index = index_of(vec![public("ferias", "Política de Férias", "texto")]);
        for query in [
            "politica ferias",
            "POLÍTICA DE FÉRIAS",
            "a política para as férias",
        ] {
            assert_eq!(search(&index, Role::Staff, query, 10).total, 1, "{query}");
        }
    }

    #[test]
    fn prefixes_and_typos_match_tags_and_body_with_lower_weights() {
        let index = index_of(vec![
            public("body", "Hygiene", "Check the equipment before work."),
            doc(
                "tag",
                "Cleaning",
                &["equipment"],
                AccessLevel::Public,
                (2026, 1, 1),
                "",
            ),
            public("title", "Equipment", ""),
        ]);
        for query in ["equip", "equipmnt"] {
            let response = search(&index, Role::Staff, query, 10);
            assert_eq!(ids(&response), ["title", "tag", "body"]);
        }
    }

    #[test]
    fn title_exact_beats_prefix_beats_fuzzy_beats_body() {
        let index = index_of(vec![
            public("body", "Unrelated", "contains password once"),
            public("fuzzy", "Pasword Rules", ""),
            public("prefix", "Passwords Guide", ""),
            public("exact", "Password Guide", ""),
        ]);
        let response = search(&index, Role::Staff, "password", 10);
        assert_eq!(ids(&response), ["exact", "prefix", "fuzzy", "body"]);
    }

    #[test]
    fn exact_scores_use_documented_weights() {
        let index = index_of(vec![
            doc(
                "a",
                "Alpha",
                &["beta"],
                AccessLevel::Public,
                (2026, 1, 1),
                "",
            ),
            public("c", "Gamma", "delta delta delta"),
        ]);
        let title = search(&index, Role::Staff, "alpha", 1);
        assert!((title.hits[0].score - 3.0).abs() < 1e-6);
        let tag = search(&index, Role::Staff, "beta", 1);
        assert!((tag.hits[0].score - 2.0).abs() < 1e-6);
        let department = search(&index, Role::Staff, "operations", 1);
        assert!((department.hits[0].score - 1.5).abs() < 1e-6);
        let body = search(&index, Role::Staff, "delta", 1);
        assert!((body.hits[0].score - 4f32.ln()).abs() < 1e-6);
    }

    #[test]
    fn exact_body_word_beats_body_prefix() {
        let index = index_of(vec![
            public("prefix", "One", "lotes"),
            public("exact", "Two", "lote"),
        ]);
        assert_eq!(
            ids(&search(&index, Role::Staff, "lote", 10)),
            ["exact", "prefix"]
        );
    }

    #[test]
    fn short_tokens_need_whole_words_outside_titles() {
        let index = index_of(vec![
            public("box", "Caixa", "abrir bandeja"),
            public("b", "Caixa", "turno b"),
        ]);
        assert_eq!(ids(&search(&index, Role::Staff, "caixa b", 10)), ["b"]);
        assert_eq!(search(&index, Role::Staff, "ba", 10).total, 0);
    }

    #[test]
    fn snippet_centres_on_prefix_and_typo_matches() {
        let body = format!("{} armazenamento seco", "x ".repeat(120));
        assert!(snippet(&body, &["armazen".to_owned()]).contains("armazenamento"));
        assert!(snippet(&body, &["armazenamneto".to_owned()]).contains("armazenamento"));
    }

    #[test]
    fn fuzzy_matches_typos_in_long_tokens_only() {
        let index = index_of(vec![public("pw", "Password Policy", "")]);
        assert_eq!(search(&index, Role::Staff, "pasword", 10).total, 1);
        assert_eq!(search(&index, Role::Staff, "pasword polcy", 10).total, 1);
        assert_eq!(search(&index, Role::Staff, "zzzzword", 10).total, 0);
        let short = index_of(vec![public("cat", "Cats", "")]);
        assert_eq!(search(&short, Role::Staff, "cta", 10).total, 0);
    }

    #[test]
    fn prefix_matches_title_words() {
        let index = index_of(vec![public("pw", "Password Policy", "")]);
        assert_eq!(search(&index, Role::Staff, "pass", 10).total, 1);
        assert_eq!(search(&index, Role::Staff, "pol", 10).total, 1);
        assert_eq!(search(&index, Role::Staff, "word", 10).total, 0);
    }

    #[test]
    fn every_token_must_match() {
        let index = index_of(vec![
            public("a", "Remote Work", "laptop vpn"),
            public("b", "Remote Access", "token"),
        ]);
        assert_eq!(ids(&search(&index, Role::Staff, "remote vpn", 10)), ["a"]);
        assert_eq!(search(&index, Role::Staff, "remote zebra", 10).total, 0);
        assert_eq!(search(&index, Role::Staff, "remote", 10).total, 2);
    }

    #[test]
    fn blank_token_query_matches_nothing() {
        let index = index_of(vec![public("a", "Alpha", "x")]);
        for query in [" -- ", "de das para com", "the and to an"] {
            let response = search(&index, Role::Staff, query, 10);
            assert_eq!(response.total, 0);
            assert!(response.hits.is_empty());
        }
    }

    #[test]
    fn ties_sort_by_updated_then_id() {
        let index = index_of(vec![
            doc("b", "Holiday", &[], AccessLevel::Public, (2026, 1, 1), ""),
            doc("a", "Holiday", &[], AccessLevel::Public, (2026, 1, 1), ""),
            doc("c", "Holiday", &[], AccessLevel::Public, (2026, 6, 1), ""),
            doc("d", "Holiday", &[], AccessLevel::Public, (2025, 1, 1), ""),
        ]);
        let response = search(&index, Role::Staff, "holiday", 10);
        assert_eq!(ids(&response), ["c", "a", "b", "d"]);
    }

    #[test]
    fn limit_cuts_hits_but_not_total() {
        let docs = (0..5)
            .map(|n| public(&format!("d{n}"), "Holiday", ""))
            .collect();
        let index = index_of(docs);
        let response = search(&index, Role::Staff, "holiday", 2);
        assert_eq!(response.total, 5);
        assert_eq!(response.hits.len(), 2);
    }

    #[test]
    fn guest_never_sees_internal_documents() {
        let index = index_of(vec![
            public("open", "Public Notes", "zephyr"),
            doc(
                "closed",
                "Zephyr Plans",
                &["zephyr"],
                AccessLevel::Internal,
                (2026, 1, 1),
                "zephyr zephyr",
            ),
        ]);
        let guest = search(&index, Role::Guest, "zephyr", 10);
        assert_eq!(ids(&guest), ["open"]);
        assert_eq!(guest.total, 1);
        let staff = search(&index, Role::Staff, "zephyr", 10);
        assert_eq!(staff.total, 2);
        for query in ["plans", "pla", "palns"] {
            assert_eq!(search(&index, Role::Guest, query, 10).total, 0);
            assert_eq!(ids(&search(&index, Role::Staff, query, 10)), ["closed"]);
        }
    }

    #[test]
    fn snippet_centres_on_first_match() {
        let body = format!("{} needle {}", "filler ".repeat(40), "tail ".repeat(40));
        let text = snippet(&body, &["needle".to_owned()]);
        assert!(text.contains("needle"));
        assert!(text.starts_with(ELLIPSIS));
        assert!(text.ends_with(ELLIPSIS));
        assert!(text.chars().count() <= SNIPPET_LEN + 2);
    }

    #[test]
    fn snippet_keeps_original_accents() {
        let body = "Introdução geral. A política de férias aplica-se a toda a equipe.";
        let text = snippet(body, &["ferias".to_owned()]);
        assert!(text.contains("férias"));
    }

    #[test]
    fn snippet_keeps_a_match_with_decomposed_accents() {
        let word = "e\u{301}".repeat(65);
        let body = format!("{} {word} {}", "lead ".repeat(20), "tail ".repeat(20));
        let text = snippet(&body, &["e".repeat(65)]);
        assert!(text.contains(&word));
        assert!(text.chars().count() <= SNIPPET_LEN + 2);
    }

    #[test]
    fn snippet_without_body_match_is_body_start() {
        let body = "word ".repeat(100);
        let text = snippet(&body, &["absent".to_owned()]);
        assert!(text.starts_with("word word"));
        assert!(text.ends_with(ELLIPSIS));
        assert!(text.chars().count() <= SNIPPET_LEN + 1);
    }

    #[test]
    fn short_body_is_returned_whole() {
        assert_eq!(snippet("short body", &["body".to_owned()]), "short body");
        assert_eq!(snippet("", &["x".to_owned()]), "");
    }

    #[test]
    fn snippet_strips_markdown_and_collapses_whitespace() {
        let body = "# Title\n\n**Bold**   and `code`\n\n> quote | cell";
        let text = snippet(body, &["bold".to_owned()]);
        assert_eq!(text, "Title \u{b7} Bold and code quote cell");
    }

    #[test]
    fn heading_is_joined_to_the_next_line_with_a_separator() {
        assert_eq!(
            snippet("# Intro\nFirst step", &[]),
            "Intro \u{b7} First step"
        );
        assert_eq!(
            snippet("## Intro  \n\n\nFirst step\nsecond line", &[]),
            "Intro \u{b7} First step second line"
        );
        assert_eq!(snippet("plain\nlines", &[]), "plain lines");
        assert_eq!(snippet("# Only a heading", &[]), "Only a heading");
        assert_eq!(snippet("text\n#\nmore", &[]), "text more");
    }

    fn highlighted(body: &str, token: &str) -> (String, String) {
        let found = snippet_with_highlight(body, &[token.to_owned()]);
        let (from, to) = found.highlight.expect("highlight");
        let word: String = found
            .text
            .chars()
            .skip(from as usize)
            .take((to - from) as usize)
            .collect();
        (found.text, word)
    }

    #[test]
    fn highlight_covers_the_matched_word_after_cleaning() {
        let (text, word) = highlighted("# Title\n\n**Bold**   and `code`\n\n> quote", "code");
        assert_eq!(text, "Title \u{b7} Bold and code quote");
        assert_eq!(word, "code");
        let (_, word) = highlighted("# Title\n\nBody text", "body");
        assert_eq!(word, "Body");
    }

    #[test]
    fn highlight_keeps_original_accents_and_counts_the_leading_ellipsis() {
        let body = format!(
            "{} Pol\u{ed}tica de F\u{e9}rias {}",
            "x ".repeat(80),
            "y ".repeat(80)
        );
        let (text, word) = highlighted(&body, "ferias");
        assert!(text.starts_with(ELLIPSIS));
        assert!(text.ends_with(ELLIPSIS));
        assert_eq!(word, "F\u{e9}rias");
    }

    #[test]
    fn highlight_follows_prefix_matches_and_multibyte_text() {
        let body = "\u{65e5}\u{672c}\u{8a9e} ".repeat(60) + "armazenamento seco";
        let (_, word) = highlighted(&body, "armazen");
        assert_eq!(word, "armazenamento");
    }

    #[test]
    fn highlight_is_absent_without_a_body_match() {
        let found = snippet_with_highlight("word ".repeat(100).as_str(), &["absent".to_owned()]);
        assert!(found.highlight.is_none());
        assert!(snippet_with_highlight("body", &[]).highlight.is_none());
    }

    #[test]
    fn search_hit_carries_the_highlight() {
        let index = index_of(vec![public("a", "Alpha", "# Steps\nWash the equipment")]);
        let hit = &search(&index, Role::Staff, "equipment", 5).hits[0];
        assert_eq!(hit.snippet, "Steps \u{b7} Wash the equipment");
        assert_eq!(hit.highlight, Some((17, 26)));
        let title_only = index_of(vec![public("b", "Equipment", "plain text")]);
        let hit = &search(&title_only, Role::Staff, "equipment", 5).hits[0];
        assert_eq!(hit.highlight, None);
    }

    #[test]
    fn snippet_is_safe_on_multibyte_text() {
        let body = "日本語のテキスト ".repeat(60) + "終わり needle 終わり";
        let text = snippet(&body, &["needle".to_owned()]);
        assert!(text.contains("needle"));
        assert!(text.chars().count() <= SNIPPET_LEN + 2);
    }

    #[test]
    fn search_hit_snippet_is_populated() {
        let index = index_of(vec![public("a", "Alpha", "the quick brown fox")]);
        let response = search(&index, Role::Staff, "fox", 5);
        assert_eq!(response.hits[0].snippet, "the quick brown fox");
        assert_eq!(response.query, "fox");
    }

    #[test]
    fn bundled_documents_are_searchable_and_follow_role_visibility() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/documents");
        let index = Index::load_dir(&dir).unwrap();
        assert_eq!(index.visible(Role::Staff).count(), 18);
        assert_eq!(index.visible(Role::Guest).count(), 12);
        let public = search(&index, Role::Guest, "política de férias", 10);
        assert_eq!(public.hits[0].meta.id, "politica-de-ferias");
        let private = search(&index, Role::Staff, "revisão de faixas salariais", 10);
        assert_eq!(private.hits[0].meta.id, "faixas-salariais");
        assert_eq!(
            search(&index, Role::Guest, "revisão de faixas salariais", 10).total,
            0
        );
    }
}
