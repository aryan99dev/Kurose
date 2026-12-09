//! Minimal EPUB 2/3 reader.
//!
//! Parses `META-INF/container.xml`, the OPF package (metadata, manifest, spine) and
//! extracts each spine item's text. Images and CSS are ignored; the reader renders
//! reflowable text with the app's typography. This is intentionally not a full EPUB
//! engine: it handles the common structure produced by light-novel publishers.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::Path;

use quick_xml::events::Event;
use quick_xml::Reader;

use crate::error::MediaError;

const MAX_ENTRY_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpubChapter {
    pub title: String,
    pub href: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpubBook {
    pub title: String,
    pub author: Option<String>,
    pub chapters: Vec<EpubChapter>,
}

impl EpubBook {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MediaError> {
        let bytes = std::fs::read(path.as_ref())
            .map_err(|e| MediaError::Epub(format!("{}: {e}", path.as_ref().display())))?;
        Self::from_bytes(&bytes)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, MediaError> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| MediaError::Epub(format!("not a zip: {e}")))?;

        let container = read_entry(&mut archive, "META-INF/container.xml")?;
        let opf_path = parse_container(&container)?;
        let opf = read_entry(&mut archive, &opf_path)?;
        let package = parse_opf(&opf)?;

        let base = opf_path
            .rsplit_once('/')
            .map(|(dir, _)| format!("{dir}/"))
            .unwrap_or_default();

        let mut chapters = Vec::new();
        for (index, idref) in package.spine.iter().enumerate() {
            let Some(href) = package.manifest.get(idref) else {
                continue;
            };
            let full = format!("{base}{href}");
            let html = match read_entry(&mut archive, &full) {
                Ok(html) => html,
                Err(_) => continue,
            };
            let text = html_to_text(&html);
            if text.trim().is_empty() {
                continue;
            }
            let title = package
                .titles
                .get(idref)
                .cloned()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| format!("Chapter {}", index + 1));
            chapters.push(EpubChapter {
                title,
                href: full,
                text,
            });
        }

        if chapters.is_empty() {
            return Err(MediaError::Epub("EPUB has no readable spine items".into()));
        }
        Ok(Self {
            title: package.title.unwrap_or_else(|| "Untitled".into()),
            author: package.author,
            chapters,
        })
    }

    pub fn chapter(&self, index: usize) -> Option<&EpubChapter> {
        self.chapters.get(index)
    }
}

fn read_entry<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<String, MediaError> {
    let mut file = archive
        .by_name(name)
        .map_err(|_| MediaError::Epub(format!("missing entry {name}")))?;
    if file.size() > MAX_ENTRY_BYTES {
        return Err(MediaError::Epub(format!("entry {name} is too large")));
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_ENTRY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| MediaError::Epub(format!("{name}: {e}")))?;
    if bytes.len() as u64 > MAX_ENTRY_BYTES {
        return Err(MediaError::Epub(format!("entry {name} is too large")));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn parse_container(xml: &str) -> Result<String, MediaError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    loop {
        match reader.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                if e.local_name().as_ref() == b"rootfile" {
                    for attr in e.attributes().flatten() {
                        if attr.key.as_ref() == b"full-path" {
                            let value = attr
                                .unescape_value()
                                .map_err(|e| MediaError::Epub(e.to_string()))?;
                            return Ok(value.into_owned());
                        }
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(MediaError::Epub(format!("container.xml: {e}"))),
            _ => {}
        }
    }
    Err(MediaError::Epub("container.xml has no rootfile".into()))
}

#[derive(Default)]
struct Package {
    title: Option<String>,
    author: Option<String>,
    manifest: BTreeMap<String, String>,
    titles: BTreeMap<String, String>,
    spine: Vec<String>,
}

fn parse_opf(xml: &str) -> Result<Package, MediaError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut package = Package::default();
    let mut current_text = String::new();
    let mut in_metadata = false;
    let mut in_nav = false;
    let mut nav_label: Option<String> = None;
    let mut nav_href: Option<String> = None;
    let mut last_href: Option<String> = None;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                match e.local_name().as_ref() {
                    b"metadata" => in_metadata = true,
                    b"nav" => in_nav = true,
                    b"a" if in_nav => {
                        nav_href = attr_value(&e, b"href");
                        nav_label = None;
                    }
                    b"text" if in_nav => current_text.clear(),
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => match e.local_name().as_ref() {
                b"item" => {
                    if let (Some(id), Some(href)) =
                        (attr_value(&e, b"id"), attr_value(&e, b"href"))
                    {
                        package.manifest.insert(id, href);
                    }
                }
                b"itemref" => {
                    if let Some(idref) = attr_value(&e, b"idref") {
                        package.spine.push(idref);
                    }
                }
                _ => {}
            },
            Ok(Event::Text(text)) => {
                if in_metadata || in_nav {
                    current_text.push_str(
                        &text
                            .unescape()
                            .map_err(|e| MediaError::Epub(e.to_string()))?,
                    );
                }
            }
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"metadata" => in_metadata = false,
                b"nav" => in_nav = false,
                b"text" if in_nav => {
                    if let (Some(href), Some(label)) = (nav_href.take(), nav_label.take()) {
                        package.titles.insert(href, label);
                    }
                }
                b"a" if in_nav => {
                    if let (Some(href), Some(label)) = (nav_href.take(), nav_label.take()) {
                        package.titles.insert(href, label);
                    }
                }
                b"title" if in_metadata => {
                    package.title = Some(current_text.trim().to_string());
                    current_text.clear();
                }
                b"creator" if in_metadata => {
                    package.author = Some(current_text.trim().to_string());
                    current_text.clear();
                }
                _ => {}
            },
            Ok(Event::Eof) => break,
            Err(e) => return Err(MediaError::Epub(format!("OPF: {e}"))),
            _ => {}
        }
        if in_nav && nav_label.is_none() && !current_text.trim().is_empty() {
            nav_label = Some(current_text.trim().to_string());
        }
        let _ = last_href.take();
    }

    // The nav document is a separate file; map its labels by href basename.
    if !package.titles.is_empty() {
        let by_href = package.titles.clone();
        let mut resolved = BTreeMap::new();
        for (idref, href) in &package.manifest {
            if let Some(label) = by_href.get(href) {
                resolved.insert(idref.clone(), label.clone());
            }
        }
        package.titles = resolved;
    }
    Ok(package)
}

fn attr_value(element: &quick_xml::events::BytesStart<'_>, key: &[u8]) -> Option<String> {
    element
        .attributes()
        .flatten()
        .find(|attr| attr.key.as_ref() == key)
        .and_then(|attr| attr.unescape_value().ok().map(|v| v.into_owned()))
}

/// Convert XHTML to readable plain text, preserving paragraph breaks.
pub fn html_to_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len() / 2);
    let mut in_skip = false;
    let mut in_body = false;
    let bytes = html.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let end = html[i..].find('>').map(|offset| i + offset).unwrap_or(bytes.len());
            let tag = &html[i + 1..end];
            let lower = tag.to_ascii_lowercase();
            let name = lower
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()
                .unwrap_or("");
            match name {
                "script" | "style" | "head" => in_skip = !lower.starts_with('/'),
                "body" => in_body = !lower.starts_with('/'),
                "p" | "div" | "br" | "h1" | "h2" | "h3" | "h4" | "li" | "tr" => {
                    if !out.ends_with("\n\n") {
                        out.push('\n');
                    }
                }
                _ => {}
            }
            i = end + 1;
            continue;
        }
        if !in_skip && in_body {
            let next = html[i..].find('<').map(|offset| i + offset).unwrap_or(bytes.len());
            let chunk = &html[i..next];
            let decoded = html_escape::decode_html_entities(chunk);
            for ch in decoded.chars() {
                if ch == '\r' {
                    continue;
                }
                if ch == '\n' {
                    out.push(' ');
                } else {
                    out.push(ch);
                }
            }
            i = next;
        } else {
            i += 1;
        }
    }
    let mut cleaned = String::with_capacity(out.len());
    let mut blank_lines = 0;
    for line in out.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            blank_lines += 1;
            if blank_lines <= 1 {
                cleaned.push('\n');
            }
        } else {
            blank_lines = 0;
            cleaned.push_str(&line);
            cleaned.push('\n');
        }
    }
    cleaned.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn build_epub() -> Vec<u8> {
        let mut buffer = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buffer);
            let options = SimpleFileOptions::default();
            let files: &[(&str, &str)] = &[
                (
                    "META-INF/container.xml",
                    r#"<?xml version="1.0"?>
                    <container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#,
                ),
                (
                    "OEBPS/content.opf",
                    r#"<?xml version="1.0"?>
                    <package><metadata><title>Test Novel</title><creator>Author</creator></metadata>
                    <manifest>
                      <item id="c1" href="ch1.xhtml" media-type="application/xhtml+xml"/>
                      <item id="c2" href="ch2.xhtml" media-type="application/xhtml+xml"/>
                    </manifest>
                    <spine><itemref idref="c1"/><itemref idref="c2"/></spine></package>"#,
                ),
                (
                    "OEBPS/ch1.xhtml",
                    r#"<html><head><style>p{}</style></head><body><h1>One</h1><p>Hello &amp; welcome.</p><script>bad()</script></body></html>"#,
                ),
                (
                    "OEBPS/ch2.xhtml",
                    r#"<html><body><p>Second chapter.</p></body></html>"#,
                ),
            ];
            for (name, content) in files {
                zip.start_file(*name, options).unwrap();
                zip.write_all(content.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
        }
        buffer.into_inner()
    }

    #[test]
    fn parses_spine_and_strips_markup() {
        let book = EpubBook::from_bytes(&build_epub()).unwrap();
        assert_eq!(book.title, "Test Novel");
        assert_eq!(book.author.as_deref(), Some("Author"));
        assert_eq!(book.chapters.len(), 2);
        assert!(book.chapters[0].text.contains("Hello & welcome."));
        assert!(!book.chapters[0].text.contains("bad()"));
        assert!(!book.chapters[0].text.contains("<p>"));
        assert_eq!(book.chapters[1].text, "Second chapter.");
    }

    #[test]
    fn rejects_non_zip() {
        assert!(EpubBook::from_bytes(b"not an epub").is_err());
    }

    #[test]
    fn html_to_text_keeps_paragraphs() {
        let text = html_to_text("<body><p>A</p><p>B</p></body>");
        assert_eq!(text, "A\nB");
    }
}
