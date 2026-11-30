use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use shared::{Document, DocumentListItem, DocumentMeta, Role};
use thiserror::Error;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("missing front matter, the file must start with a --- line")]
    MissingFrontMatter,
    #[error("front matter is not closed by a second --- line")]
    UnterminatedFrontMatter,
    #[error("front matter is not valid metadata: {0}")]
    InvalidMetadata(String),
    #[error("invalid id {0:?}, use lowercase letters, digits and single hyphens")]
    InvalidId(String),
    #[error("title is empty")]
    EmptyTitle,
}

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("cannot read documents directory {}: {source}", .path.display())]
    ReadDir {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("cannot read document {}: {source}", .path.display())]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid document {}: {source}", .path.display())]
    Invalid { path: PathBuf, source: ParseError },
    #[error("duplicate document id {id:?} in {first} and {second}")]
    DuplicateId {
        id: String,
        first: String,
        second: String,
    },
}

pub(crate) struct IndexedDoc {
    pub(crate) document: Document,
    source: Option<PathBuf>,
    pub(crate) title_words: HashSet<String>,
    pub(crate) tag_words: HashSet<String>,
    pub(crate) department_words: HashSet<String>,
    pub(crate) body_terms: HashMap<String, u32>,
    preview: String,
}

impl IndexedDoc {
    pub(crate) fn in_department(&self, department: Option<&str>) -> bool {
        department.is_none_or(|name| name == self.document.meta.department)
    }

    fn new(document: Document, source: Option<PathBuf>) -> IndexedDoc {
        let meta = &document.meta;
        let title_words = tokenize(&normalize(&meta.title)).into_iter().collect();
        let tag_words = meta
            .tags
            .iter()
            .flat_map(|tag| tokenize(&normalize(tag)))
            .collect();
        let department_words = tokenize(&normalize(&meta.department)).into_iter().collect();
        let mut body_terms = HashMap::new();
        for term in tokenize(&normalize(&document.body)) {
            *body_terms.entry(term).or_insert(0) += 1;
        }
        let preview = crate::search::snippet(&document.body, &[]);
        IndexedDoc {
            document,
            source,
            preview,
            title_words,
            tag_words,
            department_words,
            body_terms,
        }
    }
}

#[derive(Default)]
pub struct Index {
    docs: Vec<IndexedDoc>,
}

impl Index {
    pub fn load_dir(dir: &Path) -> Result<Index, IndexError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(source) if source.kind() == ErrorKind::NotFound => {
                tracing::warn!(dir = %dir.display(), "documents directory not found, serving 0 documents");
                return Ok(Index::default());
            }
            Err(source) => {
                return Err(IndexError::ReadDir {
                    path: dir.to_owned(),
                    source,
                });
            }
        };

        let mut files = Vec::new();
        for entry in entries {
            let path = entry
                .map_err(|source| IndexError::ReadDir {
                    path: dir.to_owned(),
                    source,
                })?
                .path();
            let is_markdown = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("md"));
            if is_markdown && path.is_file() {
                files.push(path);
            }
        }
        files.sort();
        if files.is_empty() {
            tracing::warn!(dir = %dir.display(), "no documents found, serving 0 documents");
        }

        let mut sources = Vec::with_capacity(files.len());
        for path in files {
            let text = fs::read_to_string(&path).map_err(|source| IndexError::Read {
                path: path.clone(),
                source,
            })?;
            let document = parse_document(&text).map_err(|source| IndexError::Invalid {
                path: path.clone(),
                source,
            })?;
            sources.push((Some(path), document));
        }
        Index::from_sources(sources)
    }

    pub fn from_documents(documents: Vec<Document>) -> Result<Index, IndexError> {
        let sources = documents
            .into_iter()
            .map(|document| (None, document))
            .collect();
        Index::from_sources(sources)
    }

    fn from_sources(sources: Vec<(Option<PathBuf>, Document)>) -> Result<Index, IndexError> {
        let mut index = Index::default();
        let mut origins: HashMap<String, String> = HashMap::new();
        for (source, document) in sources {
            let id = document.meta.id.clone();
            let origin = source
                .as_ref()
                .map_or_else(|| id.clone(), |path| path.display().to_string());
            if let Some(first) = origins.get(&id) {
                return Err(IndexError::DuplicateId {
                    id,
                    first: first.clone(),
                    second: origin,
                });
            }
            origins.insert(id, origin);
            index.docs.push(IndexedDoc::new(document, source));
        }
        Ok(index)
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub(crate) fn visible(&self, role: Role) -> impl Iterator<Item = &IndexedDoc> {
        self.docs
            .iter()
            .filter(move |doc| role.can_read(doc.document.meta.access))
    }

    pub fn departments(&self, role: Role) -> Vec<String> {
        self.visible(role)
            .map(|doc| doc.document.meta.department.clone())
            .filter(|department| !department.is_empty())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    pub fn list_items(&self, role: Role, department: Option<&str>) -> Vec<DocumentListItem> {
        let mut items: Vec<_> = self
            .visible(role)
            .filter(|doc| doc.in_department(department))
            .map(|doc| DocumentListItem {
                meta: doc.document.meta.clone(),
                snippet: Some(doc.preview.clone()).filter(|text| !text.is_empty()),
            })
            .collect();
        items.sort_by(|a, b| {
            b.meta
                .updated
                .cmp(&a.meta.updated)
                .then_with(|| a.meta.id.cmp(&b.meta.id))
        });
        items
    }

    pub fn get(&self, role: Role, id: &str) -> Option<&Document> {
        self.visible(role)
            .find(|doc| doc.document.meta.id == id)
            .map(|doc| &doc.document)
    }

    pub(crate) fn source(&self, id: &str) -> Option<(&Document, &Path)> {
        let entry = self.docs.iter().find(|doc| doc.document.meta.id == id)?;
        Some((&entry.document, entry.source.as_deref()?))
    }

    pub(crate) fn put(&mut self, document: Document, path: PathBuf) {
        self.docs
            .retain(|entry| entry.document.meta.id != document.meta.id);
        self.docs.push(IndexedDoc::new(document, Some(path)));
    }

    pub fn list(&self, role: Role) -> Vec<DocumentMeta> {
        let mut metas: Vec<DocumentMeta> = self
            .visible(role)
            .map(|doc| doc.document.meta.clone())
            .collect();
        metas.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.id.cmp(&b.id)));
        metas
    }
}

pub fn parse_document(text: &str) -> Result<Document, ParseError> {
    let (front, body) = split_front_matter(text)?;
    let meta: DocumentMeta = serde_json::from_str(front)
        .map_err(|error| ParseError::InvalidMetadata(error.to_string()))?;
    validate_meta(&meta)?;
    validate_date(front, &meta)?;
    let body = body.replace("\r\n", "\n");
    let revision = hex::encode(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()));
    Ok(Document {
        meta,
        body,
        revision,
    })
}

fn split_front_matter(text: &str) -> Result<(&str, &str), ParseError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = text.split_inclusive('\n');
    let first = lines.next().ok_or(ParseError::MissingFrontMatter)?;
    if first.trim_end() != "---" {
        return Err(ParseError::MissingFrontMatter);
    }
    let start = first.len();
    let mut offset = start;
    for line in lines {
        if line.trim_end() == "---" {
            return Ok((&text[start..offset], &text[offset + line.len()..]));
        }
        offset += line.len();
    }
    Err(ParseError::UnterminatedFrontMatter)
}

fn validate_meta(meta: &DocumentMeta) -> Result<(), ParseError> {
    if !is_valid_id(&meta.id) {
        return Err(ParseError::InvalidId(meta.id.clone()));
    }
    if meta.title.trim().is_empty() {
        return Err(ParseError::EmptyTitle);
    }
    Ok(())
}

fn validate_date(front: &str, meta: &DocumentMeta) -> Result<(), ParseError> {
    #[derive(Deserialize)]
    struct DateField {
        updated: String,
    }

    let DateField { updated } = serde_json::from_str(front)
        .map_err(|error| ParseError::InvalidMetadata(error.to_string()))?;
    if shared::parse_iso_date(&updated) != Some(meta.updated) {
        return Err(ParseError::InvalidMetadata(
            "updated must use YYYY-MM-DD".to_owned(),
        ));
    }
    Ok(())
}

pub(crate) fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}

pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        push_normalized(ch, &mut out);
    }
    out
}

pub(crate) fn normalize_with_offsets(text: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut offsets = Vec::with_capacity(text.len());
    for (offset, ch) in text.char_indices() {
        let before = out.len();
        push_normalized(ch, &mut out);
        let produced = out[before..].chars().count();
        offsets.extend(std::iter::repeat_n(offset, produced));
    }
    (out, offsets)
}

fn push_normalized(ch: char, out: &mut String) {
    out.extend(
        std::iter::once(ch)
            .nfd()
            .filter(|decomposed| !is_combining_mark(*decomposed))
            .flat_map(char::to_lowercase),
    );
}

pub fn tokenize(text: &str) -> Vec<String> {
    text.split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use shared::AccessLevel;

    use super::*;

    const META: &str = r#"{"id":"leave-policy","title":"Leave Policy","department":"People","tags":["hr","leave"],"access":"public","updated":"2026-03-14"}"#;

    fn doc_text(meta: &str, body: &str) -> String {
        format!("---\n{meta}\n---\n{body}")
    }

    fn document(id: &str, access: AccessLevel) -> Document {
        Document {
            revision: String::new(),
            meta: DocumentMeta {
                id: id.to_owned(),
                title: format!("Title {id}"),
                department: "Ops".to_owned(),
                tags: vec![],
                access,
                updated: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
                review_due: None,
            },
            body: "body".to_owned(),
        }
    }

    #[test]
    fn rejects_noncanonical_and_impossible_review_dates() {
        for value in ["2028-2-29", "02028-02-29", "2027-02-29"] {
            let mut meta = serde_json::from_str::<serde_json::Value>(META).unwrap();
            meta["review_due"] = serde_json::json!(value);
            assert!(parse_document(&doc_text(&meta.to_string(), "body")).is_err());
        }
    }

    #[test]
    fn normalize_folds_accents_and_case() {
        assert_eq!(normalize("Política de Férias"), "politica de ferias");
        assert_eq!(normalize("AÇÃO Coração"), "acao coracao");
        assert_eq!(normalize("Ünïcödé"), "unicode");
    }

    #[test]
    fn normalize_drops_standalone_combining_marks() {
        assert_eq!(normalize("e\u{301}cole"), "ecole");
        assert_eq!(normalize("\u{130}stanbul"), "istanbul");
        assert_eq!(normalize("\u{1fbc}\u{345}"), "α");
    }

    #[test]
    fn normalize_keeps_plain_text() {
        assert_eq!(normalize("already plain 123"), "already plain 123");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn normalize_offsets_point_at_source_chars() {
        let text = "Férias de São João";
        let (normalized, offsets) = normalize_with_offsets(text);
        assert_eq!(normalized, "ferias de sao joao");
        assert_eq!(offsets.len(), normalized.chars().count());
        let sao = normalized.find("sao").unwrap();
        let original = offsets[normalized[..sao].chars().count()];
        assert_eq!(&text[original..original + 4], "São");
    }

    #[test]
    fn tokenize_splits_on_non_alphanumeric() {
        assert_eq!(
            tokenize("hello, world!! vpn-setup  v2.0"),
            ["hello", "world", "vpn", "setup", "v2", "0"]
        );
        assert!(tokenize(" -- ").is_empty());
    }

    #[test]
    fn parses_lf_document() {
        let parsed = parse_document(&doc_text(META, "\n# Heading\n\nText here.\n")).unwrap();
        assert_eq!(parsed.meta.id, "leave-policy");
        assert_eq!(parsed.meta.tags, ["hr", "leave"]);
        assert_eq!(parsed.meta.access, AccessLevel::Public);
        assert_eq!(parsed.body, "\n# Heading\n\nText here.\n");
    }

    #[test]
    fn parses_crlf_document() {
        let text = format!("---\r\n{META}\r\n---\r\nLine one\r\nLine two\r\n");
        let parsed = parse_document(&text).unwrap();
        assert_eq!(parsed.meta.title, "Leave Policy");
        assert_eq!(parsed.body, "Line one\nLine two\n");
    }

    #[test]
    fn parses_document_with_bom() {
        let text = format!("\u{feff}---\n{META}\n---\nBody");
        assert_eq!(parse_document(&text).unwrap().body, "Body");
    }

    #[test]
    fn parses_multiline_json() {
        let meta = "{\n  \"id\": \"a\",\n  \"title\": \"A\",\n  \"department\": \"D\",\n  \"tags\": [],\n  \"access\": \"internal\",\n  \"updated\": \"2026-01-02\"\n}";
        let parsed = parse_document(&doc_text(meta, "x")).unwrap();
        assert_eq!(parsed.meta.access, AccessLevel::Internal);
    }

    #[test]
    fn updated_date_requires_four_digit_year_and_padding() {
        for date in ["26-03-14", "2026-3-14", "+12026-03-14", "2026-02-30"] {
            let meta = META.replace("2026-03-14", date);
            assert!(matches!(
                parse_document(&doc_text(&meta, "body")),
                Err(ParseError::InvalidMetadata(_))
            ));
        }
    }

    #[test]
    fn preserves_markdown_indentation_and_newlines() {
        let body = "    indented code\n\n";
        let parsed = parse_document(&doc_text(META, body)).unwrap();
        assert_eq!(parsed.body, body);
    }

    #[test]
    fn body_may_contain_horizontal_rules() {
        let parsed = parse_document(&doc_text(META, "one\n---\ntwo")).unwrap();
        assert_eq!(parsed.body, "one\n---\ntwo");
    }

    #[test]
    fn missing_front_matter_is_rejected() {
        let result = parse_document("# Just markdown\n");
        assert!(matches!(result, Err(ParseError::MissingFrontMatter)));
        assert!(matches!(
            parse_document(""),
            Err(ParseError::MissingFrontMatter)
        ));
    }

    #[test]
    fn unterminated_front_matter_is_rejected() {
        let result = parse_document(&format!("---\n{META}\nBody"));
        assert!(matches!(result, Err(ParseError::UnterminatedFrontMatter)));
    }

    #[test]
    fn bad_json_is_rejected() {
        let result = parse_document(&doc_text("{not json}", "x"));
        assert!(matches!(result, Err(ParseError::InvalidMetadata(_))));
        let result = parse_document(&doc_text(r#"{"id":"a"}"#, "x"));
        assert!(matches!(result, Err(ParseError::InvalidMetadata(_))));
    }

    #[test]
    fn bad_ids_are_rejected() {
        for id in [
            "",
            "Upper",
            "has space",
            "-lead",
            "trail-",
            "dou--ble",
            "under_score",
            "../etc",
            "caf\u{e9}",
        ] {
            let meta = META.replace("leave-policy", id);
            let result = parse_document(&doc_text(&meta, "x"));
            assert!(matches!(result, Err(ParseError::InvalidId(_))), "{id:?}");
        }
    }

    #[test]
    fn good_ids_are_accepted() {
        for id in ["a", "a1", "leave-policy", "2026-q1-stock", "x-1-y-2"] {
            let meta = META.replace("leave-policy", id);
            assert!(parse_document(&doc_text(&meta, "x")).is_ok(), "{id:?}");
        }
    }

    #[test]
    fn empty_title_is_rejected() {
        let meta = META.replace("Leave Policy", "   ");
        let result = parse_document(&doc_text(&meta, "x"));
        assert!(matches!(result, Err(ParseError::EmptyTitle)));
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let result = Index::from_documents(vec![
            document("same", AccessLevel::Public),
            document("same", AccessLevel::Internal),
        ]);
        assert!(matches!(result, Err(IndexError::DuplicateId { id, .. }) if id == "same"));
    }

    #[test]
    fn visibility_follows_role() {
        let index = Index::from_documents(vec![
            document("open", AccessLevel::Public),
            document("closed", AccessLevel::Internal),
        ])
        .unwrap();
        assert_eq!(index.visible(Role::Guest).count(), 1);
        assert_eq!(index.visible(Role::Staff).count(), 2);
        assert!(index.get(Role::Guest, "open").is_some());
        assert!(index.get(Role::Guest, "closed").is_none());
        assert!(index.get(Role::Staff, "closed").is_some());
        assert!(index.get(Role::Staff, "missing").is_none());
        assert_eq!(index.list(Role::Guest).len(), 1);
    }

    #[test]
    fn missing_and_empty_directories_give_empty_index() {
        let dir = tempfile::tempdir().unwrap();
        assert!(
            Index::load_dir(&dir.path().join("absent"))
                .unwrap()
                .is_empty()
        );
        assert!(Index::load_dir(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn load_dir_reads_markdown_only() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a.md"), doc_text(META, "body")).unwrap();
        fs::write(dir.path().join("notes.txt"), "ignored").unwrap();
        let index = Index::load_dir(dir.path()).unwrap();
        assert_eq!(index.len(), 1);
    }

    #[test]
    fn load_dir_names_the_bad_file() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("good.md"), doc_text(META, "body")).unwrap();
        fs::write(dir.path().join("broken.md"), "no front matter").unwrap();
        let error = Index::load_dir(dir.path()).err().unwrap();
        assert!(error.to_string().contains("broken.md"));
    }

    #[test]
    fn load_dir_names_both_files_on_duplicate_id() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("one.md"), doc_text(META, "a")).unwrap();
        fs::write(dir.path().join("two.md"), doc_text(META, "b")).unwrap();
        let message = Index::load_dir(dir.path()).err().unwrap().to_string();
        assert!(message.contains("one.md") && message.contains("two.md"));
    }
}
