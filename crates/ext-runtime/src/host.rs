//! Sandboxed Rhai extension host.
//!
//! Extensions run in a fresh `rhai::Engine` per call with operation, size and call-depth
//! limits. The only I/O available is the explicit `http_*` family (when the manifest
//! declares the `http` capability), DOM helpers backed by `scraper`, JSON helpers, and
//! pure utilities. No filesystem, process, environment or module import API is exposed.
//!
//! Script contract (all functions receive and return plain values):
//!
//! ```text
//! search(query: String)          -> [ { title, url, cover?, id? } ]
//! get_anime_info(url: String)    -> { title, description?, cover?, genres?, episodes? }
//! get_episodes(url: String)      -> [ { number, title?, url, audio? } ]
//! get_chapters(url: String)      -> [ { number, title?, url } ]
//! extract_stream(episode: String)-> { url, referer?, headers?, subtitles?, sniff? }
//! ```

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rhai::{Array, Dynamic, Engine, Map, Scope};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ExtError;
use crate::manifest::{Capability, Manifest};
use crate::sandbox::{require_capability, ScriptLimits};

const MAX_SCRIPT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_HTTP_BODY: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub year: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MediaInfo {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub episodes: Option<u32>,
    #[serde(default)]
    pub chapters: Option<u32>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub year: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EpisodeRef {
    pub number: f64,
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub audio: Option<String>,
    #[serde(default)]
    pub filler: bool,
    /// MyAnimeList id when the source exposes it; used for AniSkip lookups.
    #[serde(default)]
    pub mal_id: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterRef {
    pub number: f64,
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleTrack {
    pub url: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StreamSource {
    /// A direct media URL, or the embed page to hand to the WebView2 sniffer.
    pub url: String,
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub subtitles: Vec<SubtitleTrack>,
    /// When true (or when `url` is not obviously media), the host captures the real
    /// `.m3u8`/`.mp4` with an offscreen WebView2.
    #[serde(default)]
    pub sniff: bool,
    #[serde(default)]
    pub title: Option<String>,
}

impl StreamSource {
    pub fn looks_like_media(url: &str) -> bool {
        let lower = url.to_ascii_lowercase();
        lower.contains(".m3u8") || lower.contains(".mp4") || lower.contains(".webm")
    }
}

#[derive(Debug, Clone)]
pub struct LoadedExtension {
    pub manifest: Manifest,
    pub root: PathBuf,
}

impl LoadedExtension {
    pub fn entrypoint(&self) -> PathBuf {
        self.root.join(&self.manifest.entrypoint)
    }
}

/// Shared host resources. Construct once and clone the `Arc`.
pub struct ExtensionHost {
    limits: ScriptLimits,
    http: reqwest::blocking::Client,
}

impl std::fmt::Debug for ExtensionHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionHost")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl ExtensionHost {
    pub fn new(limits: ScriptLimits) -> Result<Self, ExtError> {
        limits.validate()?;
        let http = reqwest::blocking::Client::builder()
            .user_agent(crate::http::BROWSER_USER_AGENT)
            .timeout(Duration::from_millis(limits.http_timeout_ms))
            .connect_timeout(Duration::from_secs(10))
            .gzip(true)
            .brotli(true)
            .deflate(true)
            .build()
            .map_err(|e| ExtError::Http(e.to_string()))?;
        Ok(Self { limits, http })
    }

    pub fn with_defaults() -> Result<Self, ExtError> {
        Self::new(ScriptLimits::default())
    }

    pub fn limits(&self) -> ScriptLimits {
        self.limits
    }

    /// Load one extension directory (must contain `manifest.json`).
    pub fn load(&self, dir: &Path) -> Result<LoadedExtension, ExtError> {
        let manifest_path = dir.join("manifest.json");
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|e| ExtError::io(manifest_path.display().to_string(), e))?;
        let manifest = Manifest::parse(&text)?;
        let extension = LoadedExtension {
            manifest,
            root: dir.to_path_buf(),
        };
        if !extension.entrypoint().is_file() {
            return Err(ExtError::InvalidArchive(format!(
                "entrypoint {} is missing",
                extension.manifest.entrypoint
            )));
        }
        Ok(extension)
    }

    /// Discover every installed extension directory, skipping invalid ones.
    pub fn scan(&self, root: &Path) -> Vec<LoadedExtension> {
        let mut out = Vec::new();
        let Ok(entries) = std::fs::read_dir(root) else {
            return out;
        };
        for entry in entries.flatten() {
            if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                continue;
            }
            if let Ok(extension) = self.load(&entry.path()) {
                out.push(extension);
            }
        }
        out.sort_by(|a, b| a.manifest.name.cmp(&b.manifest.name));
        out
    }

    pub fn invoke(
        &self,
        extension: &LoadedExtension,
        capability: Capability,
        input: &Value,
    ) -> Result<Value, ExtError> {
        require_capability(&extension.manifest, capability)?;
        let function = match capability {
            Capability::Search => "search",
            Capability::Details => "get_anime_info",
            Capability::Episodes => "get_episodes",
            Capability::Chapters => "get_chapters",
            Capability::Pages => "get_pages",
            Capability::Sources => "extract_stream",
            Capability::Http => "probe",
        };
        self.invoke_named(extension, function, input)
    }

    pub fn invoke_named(
        &self,
        extension: &LoadedExtension,
        function: &str,
        input: &Value,
    ) -> Result<Value, ExtError> {
        let path = extension.entrypoint();
        let metadata = std::fs::metadata(&path)
            .map_err(|e| ExtError::io(path.display().to_string(), e))?;
        if metadata.len() > MAX_SCRIPT_BYTES {
            return Err(ExtError::Script(format!(
                "script is {} bytes, limit is {MAX_SCRIPT_BYTES}",
                metadata.len()
            )));
        }
        let source = std::fs::read_to_string(&path)
            .map_err(|e| ExtError::io(path.display().to_string(), e))?;

        let engine = self.engine(extension)?;
        let ast = engine
            .compile(source)
            .map_err(|e| ExtError::Script(format!("compile {}: {e}", extension.manifest.id)))?;
        let mut scope = Scope::new();
        let argument = value_to_dynamic(input);
        let result: Dynamic = engine
            .call_fn(&mut scope, &ast, function, (argument,))
            .map_err(|e| ExtError::Script(format!("{function}: {e}")))?;
        Ok(dynamic_to_value(&result))
    }

    pub fn search(&self, extension: &LoadedExtension, query: &str) -> Result<Vec<SearchHit>, ExtError> {
        let value = self.invoke(extension, Capability::Search, &Value::String(query.to_string()))?;
        parse_output(&value, "search")
    }

    pub fn info(&self, extension: &LoadedExtension, url: &str) -> Result<MediaInfo, ExtError> {
        let value = self.invoke(extension, Capability::Details, &Value::String(url.to_string()))?;
        parse_output(&value, "get_anime_info")
    }

    pub fn episodes(&self, extension: &LoadedExtension, url: &str) -> Result<Vec<EpisodeRef>, ExtError> {
        let value = self.invoke(extension, Capability::Episodes, &Value::String(url.to_string()))?;
        parse_output(&value, "get_episodes")
    }

    pub fn chapters(&self, extension: &LoadedExtension, url: &str) -> Result<Vec<ChapterRef>, ExtError> {
        let value = self.invoke(extension, Capability::Chapters, &Value::String(url.to_string()))?;
        parse_output(&value, "get_chapters")
    }

    pub fn pages(&self, extension: &LoadedExtension, url: &str) -> Result<Vec<String>, ExtError> {
        let value = self.invoke(extension, Capability::Pages, &Value::String(url.to_string()))?;
        parse_output(&value, "get_pages")
    }

    pub fn stream(&self, extension: &LoadedExtension, url: &str) -> Result<StreamSource, ExtError> {
        let value = self.invoke(extension, Capability::Sources, &Value::String(url.to_string()))?;
        let mut source: StreamSource = parse_output(&value, "extract_stream")?;
        if !StreamSource::looks_like_media(&source.url) {
            source.sniff = true;
        }
        if source.referer.is_none() {
            source.referer = Some(format!("https://{}/", crate::manifest::validate_domain(
                &extension.manifest.base_domain,
            )?));
        }
        Ok(source)
    }

    fn engine(&self, extension: &LoadedExtension) -> Result<Engine, ExtError> {
        let limits = self.limits;
        let mut engine = Engine::new();
        engine.set_max_operations(limits.max_operations);
        engine.set_max_call_levels(limits.max_call_depth);
        engine.set_max_string_size(limits.max_response_bytes.min(MAX_HTTP_BODY) * 2);
        engine.set_max_array_size(100_000);
        engine.set_max_map_size(10_000);
        engine.set_max_modules(0);
        engine.disable_symbol("eval");
        engine.disable_symbol("import");
        engine.disable_symbol("export");

        let base_host = crate::manifest::validate_domain(&extension.manifest.base_domain)?;
        let base_url = format!("https://{base_host}/");
        let base_for_fn = base_url.clone();
        engine.register_fn("base_url", move || base_for_fn.clone());
        let base_for_url = base_url.clone();
        engine.register_fn("abs_url", move |path: &str| -> String {
            if path.starts_with("http://") || path.starts_with("https://") {
                path.to_string()
            } else if path.starts_with("//") {
                format!("https:{path}")
            } else if path.starts_with('/') {
                format!("https://{base_host}{path}")
            } else {
                format!("https://{base_host}/{path}")
            }
        });

        // Pure helpers are always available.
        engine.register_fn("urlencode", |value: &str| -> String {
            let mut out = String::with_capacity(value.len());
            for byte in value.bytes() {
                match byte {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                        out.push(byte as char)
                    }
                    _ => out.push_str(&format!("%{byte:02X}")),
                }
            }
            out
        });
        engine.register_fn("base64_encode", |value: &str| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(value.as_bytes())
        });
        engine.register_fn("base64_decode", |value: &str| -> String {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD
                .decode(value.trim())
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default()
        });
        engine.register_fn("rc4_b64", |key: &str, value: &str| -> String {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.encode(rc4(key.as_bytes(), value.as_bytes()))
        });
        engine.register_fn("html_unescape", |value: &str| html_escape::decode_html_entities(value).into_owned());
        engine.register_fn("json_get", |body: &str, pointer: &str| -> String {
            match serde_json::from_str::<Value>(body) {
                Ok(value) => match value.pointer(pointer) {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => other.to_string(),
                    None => String::new(),
                },
                Err(_) => String::new(),
            }
        });
        engine.register_fn("json_parse", |body: &str| -> Dynamic {
            serde_json::from_str::<Value>(body)
                .map(|v| value_to_dynamic(&v))
                .unwrap_or(Dynamic::UNIT)
        });
        engine.register_fn("json_encode", |value: Dynamic| -> String {
            dynamic_to_value(&value).to_string()
        });

        let dom_selector = |html: &str, selector: &str| -> Option<scraper::Selector> {
            scraper::Selector::parse(selector).ok().filter(|_| !html.is_empty())
        };
        engine.register_fn("dom_text", move |html: &str, selector: &str| -> String {
            let Some(selector) = dom_selector(html, selector) else {
                return String::new();
            };
            let doc = scraper::Html::parse_document(html);
            doc.select(&selector)
                .map(|node| node.text().collect::<String>())
                .collect::<Vec<_>>()
                .join(" ")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        });
        engine.register_fn("dom_html", move |html: &str, selector: &str| -> String {
            let Some(selector) = dom_selector(html, selector) else {
                return String::new();
            };
            let doc = scraper::Html::parse_document(html);
            doc.select(&selector)
                .next()
                .map(|node| node.inner_html())
                .unwrap_or_default()
        });
        engine.register_fn("dom_attr", move |html: &str, selector: &str, attr: &str| -> String {
            let Some(selector) = dom_selector(html, selector) else {
                return String::new();
            };
            let doc = scraper::Html::parse_document(html);
            doc.select(&selector)
                .next()
                .and_then(|node| node.value().attr(attr).map(str::to_string))
                .unwrap_or_default()
        });
        engine.register_fn("dom_links", move |html: &str, selector: &str| -> Array {
            let Some(selector) = dom_selector(html, selector) else {
                return Array::new();
            };
            let doc = scraper::Html::parse_document(html);
            doc.select(&selector)
                .map(|node| {
                    let mut map = Map::new();
                    map.insert(
                        "text".into(),
                        Dynamic::from(
                            node.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "),
                        ),
                    );
                    map.insert(
                        "href".into(),
                        Dynamic::from(node.value().attr("href").unwrap_or_default().to_string()),
                    );
                    map.insert(
                        "src".into(),
                        Dynamic::from(node.value().attr("src").unwrap_or_default().to_string()),
                    );
                    Dynamic::from_map(map)
                })
                .collect()
        });
        engine.register_fn("dom_count", move |html: &str, selector: &str| -> i64 {
            let Some(selector) = dom_selector(html, selector) else {
                return 0;
            };
            scraper::Html::parse_document(html).select(&selector).count() as i64
        });

        if extension.manifest.requires(Capability::Http) {
            let client = self.http.clone();
            let referer = base_url.clone();
            let limits = self.limits;
            let http = Arc::new(HttpBridge {
                client,
                referer,
                max_body: limits.max_response_bytes.min(MAX_HTTP_BODY),
            });
            let h = http.clone();
            engine.register_fn("http_get", move |url: &str| -> Map {
                h.get(url, None)
            });
            let h = http.clone();
            engine.register_fn("http_get_ref", move |url: &str, referer: &str| -> Map {
                h.get(url, Some(referer))
            });
            let h = http.clone();
            engine.register_fn("http_get_headers", move |url: &str, headers: Map| -> Map {
                let headers: BTreeMap<String, String> = headers
                    .into_iter()
                    .filter_map(|(k, v)| v.into_string().ok().map(|v| (k.to_string(), v)))
                    .collect();
                h.get_with_headers(url, &headers)
            });
            let h = http.clone();
            engine.register_fn("http_post", move |url: &str, body: &str| -> Map {
                h.post(url, body)
            });
        }

        Ok(engine)
    }
}

struct HttpBridge {
    client: reqwest::blocking::Client,
    referer: String,
    max_body: usize,
}

impl HttpBridge {
    fn get(&self, url: &str, referer: Option<&str>) -> Map {
        let mut request = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, "text/html,application/json;q=0.9,*/*;q=0.8")
            .header(reqwest::header::REFERER, referer.unwrap_or(&self.referer));
        request = request.header("X-Requested-With", "XMLHttpRequest");
        self.execute(request)
    }

    fn get_with_headers(&self, url: &str, headers: &BTreeMap<String, String>) -> Map {
        let mut request = self.client.get(url);
        for (key, value) in headers {
            if let Ok(name) = reqwest::header::HeaderName::from_bytes(key.as_bytes()) {
                if let Ok(value) = reqwest::header::HeaderValue::from_str(value) {
                    request = request.header(name, value);
                }
            }
        }
        self.execute(request)
    }

    fn post(&self, url: &str, body: &str) -> Map {
        let request = self
            .client
            .post(url)
            .header(reqwest::header::REFERER, &self.referer)
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(body.to_string());
        self.execute(request)
    }

    fn execute(&self, request: reqwest::blocking::RequestBuilder) -> Map {
        let mut map = Map::new();
        match request.send() {
            Ok(response) => {
                let status = response.status().as_u16() as i64;
                let final_url = response.url().to_string();
                let mut body = String::new();
                let mut reader = response.take(self.max_body as u64 + 1);
                let _ = reader.read_to_string(&mut body);
                if body.len() > self.max_body {
                    body.truncate(self.max_body);
                }
                map.insert("status".into(), Dynamic::from(status));
                map.insert("url".into(), Dynamic::from(final_url));
                map.insert("body".into(), Dynamic::from(body));
            }
            Err(error) => {
                map.insert("status".into(), Dynamic::from(0_i64));
                map.insert("url".into(), Dynamic::from(request_url_placeholder()));
                map.insert("body".into(), Dynamic::from(error.to_string()));
            }
        }
        map
    }
}

fn request_url_placeholder() -> String {
    String::new()
}

fn parse_output<T: DeserializeOwned>(value: &Value, function: &str) -> Result<T, ExtError> {
    serde_json::from_value(value.clone())
        .map_err(|e| ExtError::InvalidOutput(format!("{function}: {e}")))
}

fn value_to_dynamic(value: &Value) -> Dynamic {
    match value {
        Value::Null => Dynamic::UNIT,
        Value::Bool(b) => Dynamic::from(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Dynamic::from(i)
            } else if let Some(f) = n.as_f64() {
                Dynamic::from(f)
            } else {
                Dynamic::UNIT
            }
        }
        Value::String(s) => Dynamic::from(s.clone()),
        Value::Array(items) => {
            let array: Array = items.iter().map(value_to_dynamic).collect();
            Dynamic::from_array(array)
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                out.insert(key.as_str().into(), value_to_dynamic(item));
            }
            Dynamic::from_map(out)
        }
    }
}

fn dynamic_to_value(value: &Dynamic) -> Value {
    if value.is_unit() {
        return Value::Null;
    }
    if let Some(b) = value.clone().try_cast::<bool>() {
        return Value::Bool(b);
    }
    if let Some(i) = value.clone().try_cast::<i64>() {
        return Value::Number(i.into());
    }
    if let Some(f) = value.clone().try_cast::<f64>() {
        return serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null);
    }
    if let Some(s) = value.clone().try_cast::<String>() {
        return Value::String(s);
    }
    if let Some(array) = value.clone().try_cast::<Array>() {
        return Value::Array(array.iter().map(dynamic_to_value).collect());
    }
    if let Some(map) = value.clone().try_cast::<Map>() {
        let mut out = serde_json::Map::new();
        for (key, item) in map {
            out.insert(key.to_string(), dynamic_to_value(&item));
        }
        return Value::Object(out);
    }
    Value::String(value.to_string())
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    if key.is_empty() {
        return data.to_vec();
    }
    let mut state: [u8; 256] = [0; 256];
    for (index, slot) in state.iter_mut().enumerate() {
        *slot = index as u8;
    }
    let mut j = 0usize;
    for i in 0..256 {
        j = (j + state[i] as usize + key[i % key.len()] as usize) % 256;
        state.swap(i, j);
    }
    let (mut i, mut j) = (0usize, 0usize);
    data.iter()
        .map(|byte| {
            i = (i + 1) % 256;
            j = (j + state[i] as usize) % 256;
            state.swap(i, j);
            byte ^ state[(state[i] as usize + state[j] as usize) % 256]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kurose-host-{}-{}-{tag}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn extension(dir: &Path, extra_caps: &str, script: &str) -> LoadedExtension {
        let manifest = format!(
            r#"{{
                "id": "dev.example.hosttest",
                "name": "Host test",
                "version": "1.0.0",
                "api_version": 1,
                "entrypoint": "index.rhai",
                "language": "rhai",
                "capabilities": ["search", "details", "episodes", "sources" {extra_caps}],
                "base_domain": "example.com"
            }}"#
        );
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        std::fs::write(dir.join("index.rhai"), script).unwrap();
        ExtensionHost::with_defaults().unwrap().load(dir).unwrap()
    }

    #[test]
    fn script_contract_round_trips() {
        let dir = temp_dir("contract");
        let ext = extension(
            &dir,
            "",
            r#"
fn search(q) {
    [#{ title: "Result " + q, url: "https://example.com/watch/1", cover: "https://img.test/a.jpg" }]
}
fn get_anime_info(url) { #{ title: "Info", description: "d", episodes: 12 } }
fn get_episodes(url) {
    [#{ number: 1, url: "https://example.com/ep/1" },
     #{ number: 2.5, url: "https://example.com/ep/2.5", title: "Special" }]
}
fn extract_stream(episode) { #{ url: "https://cdn.example.com/master.m3u8", sniff: false } }
"#,
        );
        let host = ExtensionHost::with_defaults().unwrap();
        let hits = host.search(&ext, "frieren").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, "Result frieren");
        let info = host.info(&ext, "https://example.com/watch/1").unwrap();
        assert_eq!(info.episodes, Some(12));
        let episodes = host.episodes(&ext, "https://example.com/watch/1").unwrap();
        assert_eq!(episodes.len(), 2);
        assert_eq!(episodes[1].number, 2.5);
        let stream = host.stream(&ext, "https://example.com/ep/1").unwrap();
        assert_eq!(stream.url, "https://cdn.example.com/master.m3u8");
        assert!(!stream.sniff);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn embed_urls_are_marked_for_sniffing() {
        let dir = temp_dir("sniff");
        let ext = extension(
            &dir,
            "",
            r#"fn extract_stream(url) { #{ url: "https://player.example.com/e/1", sniff: true } }"#,
        );
        let host = ExtensionHost::with_defaults().unwrap();
        let stream = host.stream(&ext, "https://example.com/ep/1").unwrap();
        assert!(stream.sniff);
        assert!(stream.referer.unwrap().contains("example.com"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_capability_is_rejected() {
        let dir = temp_dir("cap");
        // Create a manifest with ONLY search capability (no episodes, details, sources)
        let manifest_content = r#"{
            "id": "dev.example.hosttest",
            "name": "Host test",
            "version": "1.0.0",
            "api_version": 1,
            "entrypoint": "index.rhai",
            "language": "rhai",
            "capabilities": ["search"],
            "base_domain": "example.com"
        }"#;
        let manifest_path = dir.join("manifest.json");
        std::fs::write(&manifest_path, manifest_content).unwrap();
        let ext = LoadedExtension {
            manifest: Manifest::parse(&std::fs::read_to_string(&manifest_path).unwrap()).unwrap(),
            root: dir.to_path_buf(),
        };
        let host = ExtensionHost::with_defaults().unwrap();
        assert!(matches!(
            host.episodes(&ext, "x"),
            Err(ExtError::MissingCapability(_, "episodes"))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dom_and_json_helpers_work() {
        let dir = temp_dir("helpers");
        let ext = extension(
            &dir,
            "",
            r#"
fn search(q) {
    let html = `<div class="card"><a href="/watch/1">Frieren</a><img src="/c.jpg"></div>`;
    let title = dom_text(html, "a");
    let href = dom_attr(html, "a", "href");
    let count = dom_count(html, ".card");
    let json = json_get("{\"data\":{\"x\":\"y\"}}", "/data/x");
    [#{ title: title, url: abs_url(href), cover: abs_url(dom_attr(html, "img", "src")), id: json + ":" + count }]
}
"#,
        );
        let host = ExtensionHost::with_defaults().unwrap();
        let hits = host.search(&ext, "q").unwrap();
        assert_eq!(hits[0].title, "Frieren");
        assert_eq!(hits[0].url, "https://example.com/watch/1");
        assert_eq!(hits[0].id.as_deref(), Some("y:1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rc4_matches_known_vector() {
        // Verified against the site's own JS implementation.
        assert_eq!(
            {
                use base64::Engine as _;
                base64::engine::general_purpose::STANDARD.encode(rc4(b"simple-hash", b"6351"))
            },
            "Idet1A=="
        );
    }

    #[test]
    fn runaway_scripts_hit_the_operation_limit() {
        let dir = temp_dir("runaway");
        let ext = extension(&dir, "", r#"fn search(q) { let x = 0; loop { x += 1; } }"#);
        let host = ExtensionHost::with_defaults().unwrap();
        assert!(host.search(&ext, "q").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn scan_finds_valid_directories_only() {
        let root = temp_dir("scan");
        let good = root.join("good");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::write(good.join("manifest.json"), r#"{
            "id": "dev.example.scan", "name": "Scan", "version": "1.0.0",
            "api_version": 1, "entrypoint": "index.rhai", "language": "rhai",
            "capabilities": ["search"], "base_domain": "example.com"
        }"#).unwrap();
        std::fs::write(good.join("index.rhai"), "fn search(q) { [] }").unwrap();
        std::fs::create_dir_all(root.join("bad")).unwrap();
        let host = ExtensionHost::with_defaults().unwrap();
        let found = host.scan(&root);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].manifest.id, "dev.example.scan");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn writes_inside_a_script_are_impossible() {
        let dir = temp_dir("nofs");
        let mut file = std::fs::File::create(dir.join("index.rhai")).unwrap();
        // The engine exposes no file API; evaluate a hostile call and confirm failure.
        file.write_all(b"fn search(q) { read_file(\"/etc/passwd\") }").unwrap();
        drop(file);
        std::fs::write(
            dir.join("manifest.json"),
            r#"{"id":"dev.example.nofs","name":"No FS","version":"1.0.0","api_version":1,
                "entrypoint":"index.rhai","language":"rhai","capabilities":["search"],
                "base_domain":"example.com"}"#,
        )
        .unwrap();
        let host = ExtensionHost::with_defaults().unwrap();
        let ext = host.load(&dir).unwrap();
        assert!(host.search(&ext, "q").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
