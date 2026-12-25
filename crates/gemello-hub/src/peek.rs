//! What is inside a file the browser cannot show by itself: the text of
//! office documents and e-books, the list of an archive, the facts of a video
//! or a sound (through ffprobe). Read only, bounded in time and size.

use std::io::Read;
use std::path::Path;

use axum::{
    Json,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use gemello_core::{report, similar};
use serde::Serialize;

use crate::AppState;

/// Text shown at most (characters).
const MAX_TEXT: usize = 64 * 1024;
/// Archive members listed at most.
const MAX_ENTRIES: usize = 500;
/// An XML part of a document read at most (uncompressed bytes).
const MAX_PART: u64 = 32 << 20;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Peek {
    /// The words of a document, without its layout.
    Text { text: String, truncated: bool },
    /// The members of an archive.
    Archive {
        entries: Vec<Member>,
        total: usize,
        bytes: u64,
    },
    /// A video or a sound.
    Media {
        duration: Option<f64>,
        format: Option<String>,
        streams: Vec<String>,
    },
    /// Nothing more to show.
    None,
}

#[derive(Debug, Serialize)]
pub struct Member {
    pub name: String,
    pub size: u64,
    pub dir: bool,
}

pub(crate) async fn peek(State(s): State<AppState>, UrlPath(id): UrlPath<i64>) -> Response {
    let res = tokio::task::spawn_blocking(move || {
        let path = {
            let idx = s.index.get().ok()?;
            report::file_path(&idx, id).ok().flatten()
        }?;
        Some(look(&path))
    })
    .await;
    match res {
        Ok(Some(p)) => Json(p).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

fn ext_of(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

/// Office documents and e-books are zip archives of XML parts.
const DOCUMENTS: &[&str] = &[
    "docx", "docm", "dotx", "xlsx", "xlsm", "pptx", "pptm", "odt", "ott", "ods", "odp", "odg",
    "epub", "pages",
];

pub fn look(path: &Path) -> Peek {
    let ext = ext_of(path);
    if similar::VIDEO.contains(&ext.as_str()) || similar::AUDIO.contains(&ext.as_str()) {
        return media(path).unwrap_or(Peek::None);
    }
    let zip = std::fs::File::open(path)
        .ok()
        .and_then(|f| zip::ZipArchive::new(std::io::BufReader::new(f)).ok());
    let Some(mut zip) = zip else {
        return Peek::None;
    };
    if DOCUMENTS.contains(&ext.as_str())
        && let Some(text) = document_text(&mut zip)
        && !text.trim().is_empty()
    {
        let truncated = text.chars().count() > MAX_TEXT;
        let text = text.chars().take(MAX_TEXT).collect();
        return Peek::Text { text, truncated };
    }
    let total = zip.len();
    let mut bytes = 0;
    let mut entries = Vec::new();
    for i in 0..total {
        let Ok(f) = zip.by_index_raw(i) else { continue };
        bytes += f.size();
        if entries.len() < MAX_ENTRIES {
            entries.push(Member {
                name: f.name().to_string(),
                size: f.size(),
                dir: f.is_dir(),
            });
        }
    }
    Peek::Archive {
        entries,
        total,
        bytes,
    }
}

/// The XML parts holding a document's words, in reading order.
fn document_text<R: Read + std::io::Seek>(zip: &mut zip::ZipArchive<R>) -> Option<String> {
    let names: Vec<String> = zip.file_names().map(str::to_string).collect();
    let number = |n: &str| -> u32 {
        n.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or(0)
    };
    let mut parts: Vec<String> = if names.iter().any(|n| n == "word/document.xml") {
        vec!["word/document.xml".into()]
    } else if names.iter().any(|n| n == "content.xml") {
        vec!["content.xml".into()]
    } else if names.iter().any(|n| n == "xl/sharedStrings.xml") {
        vec!["xl/sharedStrings.xml".into()]
    } else {
        let mut slides: Vec<String> = names
            .iter()
            .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
            .cloned()
            .collect();
        slides.sort_by_key(|n| number(n));
        if slides.is_empty() {
            // E-books: their pages, in the archive's order.
            names
                .iter()
                .filter(|n| {
                    let l = n.to_lowercase();
                    l.ends_with(".xhtml") || l.ends_with(".html") || l.ends_with(".htm")
                })
                .cloned()
                .collect()
        } else {
            slides
        }
    };
    parts.truncate(200);
    let mut out = String::new();
    for p in parts {
        let Ok(f) = zip.by_name(&p) else { continue };
        let mut xml = String::new();
        if f.take(MAX_PART).read_to_string(&mut xml).is_err() {
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        strip(&xml, &mut out);
        if out.len() > MAX_TEXT * 4 {
            break;
        }
    }
    Some(out)
}

/// The text of XML or HTML: tags dropped, paragraphs and line breaks kept,
/// entities decoded.
pub fn strip(xml: &str, out: &mut String) {
    let mut rest = xml;
    let mut skip = false;
    while let Some(lt) = rest.find('<') {
        if !skip {
            entities(&rest[..lt], out);
        }
        let Some(gt) = rest[lt..].find('>') else {
            return;
        };
        let tag = &rest[lt + 1..lt + gt];
        rest = &rest[lt + gt + 1..];
        let closing = tag.starts_with('/');
        let name = tag
            .trim_start_matches('/')
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let local = name.rsplit(':').next().unwrap_or("");
        match local {
            "script" | "style" | "head" if !name.contains(':') => skip = !closing,
            // Paragraphs, headings, rows and cells of every format.
            "p" | "h" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "tr" | "si" | "div"
                if closing =>
            {
                out.push('\n')
            }
            "br" | "line-break" => out.push('\n'),
            "tab" | "td" | "th" if !closing => out.push('\t'),
            "s" if name.contains(':') => out.push(' '),
            _ => {}
        }
    }
    if !skip {
        entities(rest, out);
    }
}

fn entities(s: &str, out: &mut String) {
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let end = after.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| {
            let ent = &after[..e];
            let c = match ent {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => ent
                    .strip_prefix("#x")
                    .or_else(|| ent.strip_prefix("#X"))
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .or_else(|| ent.strip_prefix('#').and_then(|d| d.parse().ok()))
                    .and_then(char::from_u32),
            };
            c.map(|c| (c, e))
        });
        match decoded {
            Some((c, e)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
}

/// Duration, container and streams of a video or a sound, through ffprobe.
fn media(path: &Path) -> Option<Peek> {
    if !similar::ffprobe() {
        return None;
    }
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration,format_long_name:stream=codec_type,codec_long_name,codec_name,width,height,channels,sample_rate,r_frame_rate:stream_disposition=attached_pic",
            "-of",
            "json",
        ])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let format = &v["format"];
    let duration = format["duration"].as_str().and_then(|d| d.parse().ok());
    let streams = v["streams"]
        .as_array()
        .map(|a| a.iter().filter_map(stream).collect())
        .unwrap_or_default();
    Some(Peek::Media {
        duration,
        format: format["format_long_name"].as_str().map(str::to_string),
        streams,
    })
}

/// One stream, in a few words: "video · H.264 · 1920×1080 · 30 fps".
fn stream(s: &serde_json::Value) -> Option<String> {
    // A sound's cover is shown, not listed.
    if s["disposition"]["attached_pic"].as_u64() == Some(1) {
        return None;
    }
    let kind = s["codec_type"].as_str()?;
    let codec = s["codec_long_name"]
        .as_str()
        .or(s["codec_name"].as_str())
        .unwrap_or("?");
    let mut parts = vec![kind.to_string(), codec.to_string()];
    match kind {
        "video" => {
            if let (Some(w), Some(h)) = (s["width"].as_u64(), s["height"].as_u64()) {
                parts.push(format!("{w}×{h}"));
            }
            if let Some((n, d)) = s["r_frame_rate"].as_str().and_then(|r| r.split_once('/'))
                && let (Ok(n), Ok(d)) = (n.parse::<f64>(), d.parse::<f64>())
                && d > 0.0
                && n / d < 1000.0
            {
                parts.push(format!("{} fps", (n / d * 100.0).round() / 100.0));
            }
        }
        "audio" => {
            if let Some(c) = s["channels"].as_u64() {
                parts.push(format!("{c} ch"));
            }
            if let Some(r) = s["sample_rate"].as_str() {
                parts.push(format!("{r} Hz"));
            }
        }
        _ => {}
    }
    Some(parts.join(" · "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn xml_text() {
        let mut out = String::new();
        strip(
            r#"<w:body><w:p><w:r><w:t>Bonjour &amp; </w:t><w:tab/><w:t xml:space="preserve">à toi&#x21;</w:t></w:r></w:p><w:p><w:t>2</w:t></w:p></w:body>"#,
            &mut out,
        );
        assert_eq!(out, "Bonjour & \tà toi!\n2\n");
        let mut out = String::new();
        strip(
            "<html><head><title>x</title></head><body><h1>T</h1><p>a<br/>b</p><script>no</script></body></html>",
            &mut out,
        );
        assert_eq!(out, "T\na\nb\n");
    }

    #[test]
    fn documents_and_archives() {
        let dir = tempfile::tempdir().unwrap();
        let docx = dir.path().join("a.docx");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&docx).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("[Content_Types].xml", o).unwrap();
        z.start_file("word/document.xml", o).unwrap();
        z.write_all(
            b"<w:document><w:p><w:t>Hello</w:t></w:p><w:p><w:t>World</w:t></w:p></w:document>",
        )
        .unwrap();
        z.finish().unwrap();
        match look(&docx) {
            Peek::Text { text, truncated } => {
                assert_eq!(text, "Hello\nWorld\n");
                assert!(!truncated);
            }
            p => panic!("{p:?}"),
        }
        let plain = dir.path().join("b.zip");
        std::fs::copy(&docx, &plain).unwrap();
        match look(&plain) {
            Peek::Archive { entries, total, .. } => {
                assert_eq!(total, 2);
                assert_eq!(entries[1].name, "word/document.xml");
            }
            p => panic!("{p:?}"),
        }
        let txt = dir.path().join("c.bin");
        std::fs::write(&txt, b"nothing").unwrap();
        assert!(matches!(look(&txt), Peek::None));
    }
}
