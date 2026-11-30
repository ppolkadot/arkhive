use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, html};
use shared::Document;
use tempfile::TempDir;

use crate::i18n::{Key, Lang, date, t};

pub fn open(session_dir: &mut Option<TempDir>, lang: Lang, document: &Document) -> io::Result<()> {
    let dir = match session_dir {
        Some(dir) => dir,
        None => session_dir.insert(
            tempfile::Builder::new()
                .prefix("arkhive-print-")
                .tempdir()?,
        ),
    };
    if !is_directory(dir.path()) {
        return Err(io::Error::other("invalid print directory"));
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path = dir.path().join(file_name(nanos));
    let url =
        reqwest::Url::from_file_path(&path).map_err(|()| io::Error::other("invalid print path"))?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)?;
    let written = file.write_all(render(lang, document).as_bytes());
    drop(file);
    if let Err(error) = written {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    let browser_path = path.clone();
    if let Err(error) = std::thread::Builder::new().spawn(move || {
        if webbrowser::open(url.as_str()).is_err() {
            let _ = fs::remove_file(browser_path);
        }
    }) {
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

pub fn purge_legacy_files() {
    let dir = print_dir();
    if !is_directory(&dir) {
        return;
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name
                .to_str()
                .and_then(|name| name.strip_prefix("print-")?.strip_suffix(".html"))
                .is_some_and(|nanos| nanos.parse::<u128>().is_ok())
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

fn print_dir() -> PathBuf {
    std::env::temp_dir().join("arkhive-print")
}

fn is_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return false;
            }
        }
        metadata.is_dir()
    })
}

fn file_name(nanos: u128) -> String {
    format!("print-{nanos}.html")
}

fn render(lang: Lang, document: &Document) -> String {
    let meta = &document.meta;
    let title = escape(&meta.title);
    let department = escape(&meta.department);
    let updated = escape(&date(lang, meta.updated));
    let tags = escape(&meta.tags.join(", "));
    let language = match lang {
        Lang::En => "en",
        Lang::Pt => "pt-BR",
    };
    let mut page = format!(
        r#"<!doctype html>
<html lang="{language}">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<title>{title}</title>
<style>
body {{ max-width: 70ch; margin: 2rem auto; padding: 0 1rem; font: 16px/1.5 system-ui, sans-serif; }}
h1, h2, h3 {{ line-height: 1.2; break-after: avoid; }}
pre {{ white-space: pre-wrap; }}
table {{ border-collapse: collapse; }}
td, th {{ border: 1px solid #777; padding: 0.25rem 0.5rem; }}
@media print {{ body {{ max-width: none; margin: 0; padding: 0; }} }}
</style>
</head>
<body>
<header><h1>{title}</h1><p>{department} · {} {updated}</p>"#,
        t(lang, Key::Updated),
    );
    if let Some(due) = meta.review_due {
        page.push_str(&format!(
            "<p>{} {}</p>",
            t(lang, Key::ReviewDate),
            escape(&date(lang, due))
        ));
    }
    if !tags.is_empty() {
        page.push_str(&format!("<p>{tags}</p>"));
    }
    page.push_str("</header><main>");
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events = Parser::new_ext(&document.body, options).filter_map(|event| match event {
        Event::Html(raw) | Event::InlineHtml(raw) => Some(Event::Text(raw)),
        Event::Start(Tag::Link { .. } | Tag::Image { .. })
        | Event::End(TagEnd::Link | TagEnd::Image) => None,
        other => Some(other),
    });
    html::push_html(&mut page, events);
    page.push_str("</main></body></html>");
    page
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&#39;"),
            ch => escaped.push(ch),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn print_page_escapes_metadata_and_keeps_only_passive_content() {
        let document: Document = serde_json::from_value(serde_json::json!({
            "meta": {
                "id":"guide","title":"<script> \"quoted\"","department":"Ops & \"Support\"",
                "tags":["<svg>"],"access":"public","updated":"2026-02-02"
            },
            "body":"<script>alert(1)</script>\\n\\nSafe <b>inline</b>\\n\\n[Visit](javascript:alert%281%29) ![Caption](https://invalid.invalid/pic.png)"
                .replace("\\n", "\n"),
        })).unwrap();
        let html = render(Lang::En, &document);
        for text in [
            "&lt;script&gt; &quot;quoted&quot;",
            "Ops &amp; &quot;Support&quot;",
            "&lt;svg&gt;",
            "&lt;script&gt;alert(1)&lt;/script&gt;",
            "&lt;b&gt;inline&lt;/b&gt;",
            "Visit Caption",
            "default-src 'none'; style-src 'unsafe-inline'",
        ] {
            assert!(html.contains(text), "{text}");
        }
        for text in ["<script", "<img", "href=", "src=", "javascript:", "https:"] {
            assert!(!html.contains(text), "{text}");
        }
    }
}
