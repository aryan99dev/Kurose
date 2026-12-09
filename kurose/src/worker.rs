//! Background network work.
//!
//! The UI thread never blocks: every request runs on a scoped standard thread and
//! reports a `Msg` over an `mpsc` channel. Tokens are held in a shared mutex and only
//! moved into the AniList client for a single call.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use kurose_core::{ListStatus, Media, MediaId, MediaKind, MediaListEntry};
use kurose_ext_runtime::{
    capture_stream, ExtensionHost, LoadedExtension, SnifferConfig, StreamSource,
};
use kurose_sync::{AniListClient, HttpJson, HttpTransport, StoredTokens, TokenStore};

use crate::settings::Settings;

#[derive(Debug, Clone)]
pub struct ExtensionSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub domains: Vec<String>,
    pub capabilities: Vec<String>,
    pub path: PathBuf,
}

#[derive(Debug, Clone)]
pub struct ExtensionMatch {
    pub extension_id: String,
    pub title: String,
    pub url: String,
    pub info: kurose_ext_runtime::MediaInfo,
    pub episodes: Vec<kurose_ext_runtime::EpisodeRef>,
}

#[derive(Debug, Clone)]
pub struct ResolvedStream {
    pub source: StreamSource,
    pub episode_url: String,
}

#[derive(Debug)]
pub enum Msg {
    Trending(Vec<Media>),
    Popular(Vec<Media>),
    Search(Vec<Media>),
    Media(Box<Media>),
    Library(Vec<(Media, MediaListEntry)>),
    Viewer { id: u32, name: String },
    Extensions(Vec<ExtensionSummary>),
    ExtensionMatched(ExtensionMatch),
    ExtensionSearch(Vec<ExtensionMatch>),
    Stream(ResolvedStream),
    Status(String),
    Error(String),
    Done,
}

#[derive(Clone)]
pub struct Worker {
    tx: Sender<Msg>,
    tokens: Arc<Mutex<StoredTokens>>,
    settings: Arc<Mutex<Settings>>,
    token_store: TokenStore,
    extensions_dir: PathBuf,
}

impl Worker {
    pub fn new(
        tokens: StoredTokens,
        settings: Settings,
        token_store: TokenStore,
        extensions_dir: PathBuf,
    ) -> (Self, Receiver<Msg>) {
        let (tx, rx) = mpsc::channel();
        let worker = Self {
            tx,
            tokens: Arc::new(Mutex::new(tokens)),
            settings: Arc::new(Mutex::new(settings)),
            token_store,
            extensions_dir,
        };
        (worker, rx)
    }

    pub fn tokens(&self) -> StoredTokens {
        self.tokens.lock().map(|t| t.clone()).unwrap_or_default()
    }

    pub fn set_tokens(&self, tokens: StoredTokens) {
        if let Ok(mut guard) = self.tokens.lock() {
            *guard = tokens.clone();
        }
        let _ = self.token_store.save(&tokens);
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn spawn<F>(&self, job: F)
    where
        F: FnOnce(Worker) + Send + 'static,
    {
        let worker = self.clone();
        std::thread::spawn(move || job(worker));
    }

    fn anilist(&self) -> AniListClient<HttpTransport> {
        let transport = match HttpTransport::new() {
            Ok(transport) => transport,
            Err(_) => HttpTransport::new().expect("reqwest transport"),
        };
        let client = AniListClient::new(transport);
        match self.tokens().anilist {
            Some(token) => client.with_token(token),
            None => client,
        }
    }

    pub fn trending(&self, kind: MediaKind) {
        self.spawn(move |worker| {
            let client = worker.anilist();
            match client.trending(kind, 1) {
                Ok(page) => {
                    let media: Vec<Media> = page
                        .media
                        .into_iter()
                        .filter_map(|m| m.into_media().ok())
                        .collect();
                    let _ = worker.tx.send(Msg::Trending(media));
                }
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(format!("Trending: {error}")));
                }
            }
        });
    }

    pub fn popular(&self, kind: MediaKind) {
        self.spawn(move |worker| {
            let client = worker.anilist();
            match client.popular(kind, 1) {
                Ok(page) => {
                    let media: Vec<Media> = page
                        .media
                        .into_iter()
                        .filter_map(|m| m.into_media().ok())
                        .collect();
                    let _ = worker.tx.send(Msg::Popular(media));
                }
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(format!("Popular: {error}")));
                }
            }
        });
    }

    pub fn search(&self, query: String, kind: MediaKind) {
        self.spawn(move |worker| {
            if query.trim().is_empty() {
                return;
            }
            let client = worker.anilist();
            match client.search(&query, kind, 1) {
                Ok(page) => {
                    let media: Vec<Media> = page
                        .media
                        .into_iter()
                        .filter_map(|m| m.into_media().ok())
                        .collect();
                    let _ = worker.tx.send(Msg::Search(media));
                }
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(format!("Search: {error}")));
                }
            }
        });
    }

    pub fn media(&self, id: MediaId) {
        self.spawn(move |worker| {
            let client = worker.anilist();
            match client.media(id) {
                Ok(media) => {
                    let _ = worker.tx.send(Msg::Media(Box::new(media)));
                }
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(format!("Media: {error}")));
                }
            }
        });
    }

    pub fn library(&self) {
        self.spawn(move |worker| {
            let tokens = worker.tokens();
            let Some(_) = tokens.anilist else {
                let _ = worker
                    .tx
                    .send(Msg::Error("Sign in to AniList to load your library".into()));
                return;
            };
            let client = worker.anilist();
            let viewer = match client.viewer() {
                Ok(viewer) => viewer,
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(format!("AniList: {error}")));
                    return;
                }
            };
            let _ = worker.tx.send(Msg::Viewer {
                id: viewer.id,
                name: viewer.name.clone(),
            });
            let mut entries = Vec::new();
            for kind in [MediaKind::Anime, MediaKind::Manga] {
                if let Ok(collection) = client.list_collection(viewer.id, kind) {
                    entries.extend(collection.into_entries());
                }
            }
            let _ = worker.tx.send(Msg::Library(entries));
        });
    }

    pub fn login_anilist(&self, token: String) {
        self.spawn(move |worker| {
            let transport = match HttpTransport::new() {
                Ok(transport) => transport,
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(format!("HTTP: {error}")));
                    return;
                }
            };
            let client = AniListClient::new(transport).with_token(token.clone());
            match client.viewer() {
                Ok(viewer) => {
                    let mut tokens = worker.tokens();
                    tokens.anilist = Some(token);
                    tokens.anilist_user_id = Some(viewer.id);
                    tokens.anilist_user_name = Some(viewer.name.clone());
                    worker.set_tokens(tokens);
                    let _ = worker.tx.send(Msg::Viewer {
                        id: viewer.id,
                        name: viewer.name,
                    });
                    let _ = worker.tx.send(Msg::Status("Signed in to AniList".into()));
                }
                Err(error) => {
                    let _ = worker
                        .tx
                        .send(Msg::Error(format!("AniList sign-in failed: {error}")));
                }
            }
        });
    }

    pub fn logout_anilist(&self) {
        let mut tokens = self.tokens();
        tokens.anilist = None;
        tokens.anilist_user_id = None;
        tokens.anilist_user_name = None;
        self.set_tokens(tokens);
    }

    pub fn mal_login(&self, client_id: String, redirect_uri: String) {
        self.spawn(move |worker| {
            let result = crate::login::mal_pkce_login(&client_id, &redirect_uri);
            match result {
                Ok(tokens) => {
                    let mut stored = worker.tokens();
                    stored.mal = Some(tokens);
                    worker.set_tokens(stored);
                    let _ = worker.tx.send(Msg::Status("Signed in to MyAnimeList".into()));
                }
                Err(error) => {
                    let _ = worker
                        .tx
                        .send(Msg::Error(format!("MAL sign-in failed: {error}")));
                }
            }
        });
    }

    pub fn sync_progress(&self, media_id: MediaId, status: ListStatus, progress: u32) {
        self.spawn(move |worker| {
            let tokens = worker.tokens();
            let mut entry = MediaListEntry::new(media_id, status, now_ms());
            entry.progress = progress;
            entry.dirty = true;
            if let Some(_token) = tokens.anilist.as_ref() {
                let client = worker.anilist();
                if let Err(error) = client.push_entry(&entry) {
                    let _ = worker
                        .tx
                        .send(Msg::Error(format!("AniList progress: {error}")));
                    return;
                }
            }
            if let Some(mal) = tokens.mal.as_ref() {
                if let Ok(http) = HttpJson::new() {
                    let client = kurose_sync::MalClient::new(http, mal.access_token.clone());
                    let _ = client.push_entry(&entry);
                }
            }
            let _ = worker.tx.send(Msg::Done);
        });
    }

    pub fn refresh_extensions(&self) {
        let host = match ExtensionHost::with_defaults() {
            Ok(host) => host,
            Err(error) => {
                let _ = self.tx.send(Msg::Error(format!("Extension host: {error}")));
                return;
            }
        };
        let summaries: Vec<ExtensionSummary> = host
            .scan(&self.extensions_dir)
            .into_iter()
            .map(|ext: LoadedExtension| ExtensionSummary {
                id: ext.manifest.id.clone(),
                name: ext.manifest.name.clone(),
                version: ext.manifest.version.clone(),
                domains: std::iter::once(ext.manifest.base_domain.clone())
                    .chain(ext.manifest.mirror_domains.iter().cloned())
                    .collect(),
                capabilities: ext
                    .manifest
                    .capabilities
                    .iter()
                    .map(|c| c.label().to_string())
                    .collect(),
                path: ext.root,
            })
            .collect();
        let _ = self.tx.send(Msg::Extensions(summaries));
    }

    pub fn match_extension(&self, extension_id: String, title: String, kind: MediaKind) {
        self.spawn(move |worker| {
            let host = match ExtensionHost::with_defaults() {
                Ok(host) => host,
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(error.to_string()));
                    return;
                }
            };
            let Some(ext) = host
                .scan(&worker.extensions_dir)
                .into_iter()
                .find(|e| e.manifest.id == extension_id)
            else {
                let _ = worker
                    .tx
                    .send(Msg::Error("Extension is no longer installed".into()));
                return;
            };
            let hits = match host.search(&ext, &title) {
                Ok(hits) => hits,
                Err(error) => {
                    let _ = worker
                        .tx
                        .send(Msg::Error(format!("{} search: {error}", ext.manifest.name)));
                    return;
                }
            };
            let Some(hit) = hits.first() else {
                let _ = worker
                    .tx
                    .send(Msg::Error(format!("{} found no match", ext.manifest.name)));
                return;
            };
            let info = host.info(&ext, &hit.url).unwrap_or_default();
            let episodes = if kind == MediaKind::Anime {
                host.episodes(&ext, &hit.url).unwrap_or_default()
            } else {
                Vec::new()
            };
            let chapters = if kind != MediaKind::Anime {
                host.chapters(&ext, &hit.url)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|c| kurose_ext_runtime::EpisodeRef {
                        number: c.number,
                        url: c.url,
                        title: c.title,
                        audio: None,
                        filler: false,
                        mal_id: None,
                    })
                    .collect()
            } else {
                episodes.clone()
            };
            let _ = worker.tx.send(Msg::ExtensionMatched(ExtensionMatch {
                extension_id,
                title: hit.title.clone(),
                url: hit.url.clone(),
                info,
                episodes: chapters,
            }));
        });
    }

    pub fn extension_search(&self, query: String, kind: MediaKind) {
        self.spawn(move |worker| {
            let host = match ExtensionHost::with_defaults() {
                Ok(host) => host,
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(error.to_string()));
                    return;
                }
            };
            let mut matches = Vec::new();
            for ext in host.scan(&worker.extensions_dir) {
                let Ok(hits) = host.search(&ext, &query) else {
                    continue;
                };
                for hit in hits.into_iter().take(8) {
                    let info = host.info(&ext, &hit.url).unwrap_or_default();
                    let episodes = if kind == MediaKind::Anime {
                        host.episodes(&ext, &hit.url).unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    matches.push(ExtensionMatch {
                        extension_id: ext.manifest.id.clone(),
                        title: hit.title,
                        url: hit.url,
                        info,
                        episodes,
                    });
                }
            }
            let _ = worker.tx.send(Msg::ExtensionSearch(matches));
        });
    }

    pub fn resolve_stream(&self, extension_id: String, episode_url: String) {
        self.spawn(move |worker| {
            let host = match ExtensionHost::with_defaults() {
                Ok(host) => host,
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(error.to_string()));
                    return;
                }
            };
            let Some(ext) = host
                .scan(&worker.extensions_dir)
                .into_iter()
                .find(|e| e.manifest.id == extension_id)
            else {
                let _ = worker
                    .tx
                    .send(Msg::Error("Extension is no longer installed".into()));
                return;
            };
            let _ = worker
                .tx
                .send(Msg::Status(format!("Resolving {}…", ext.manifest.name)));
            let mut source = match host.stream(&ext, &episode_url) {
                Ok(source) => source,
                Err(error) => {
                    let _ = worker.tx.send(Msg::Error(format!(
                        "{} stream: {error}",
                        ext.manifest.name
                    )));
                    return;
                }
            };
            if source.sniff || !StreamSource::looks_like_media(&source.url) {
                let config = SnifferConfig::default();
                match capture_stream(&source.url, source.referer.as_deref(), &config) {
                    Ok(captured) => {
                        source.url = captured.url;
                        source.referer = captured.referer.or(source.referer);
                        if let Some(user_agent) = captured.user_agent {
                            source
                                .headers
                                .insert("User-Agent".into(), user_agent);
                        }
                        source.sniff = false;
                    }
                    Err(error) => {
                        let _ = worker.tx.send(Msg::Error(format!(
                            "Stream capture failed: {error}"
                        )));
                        return;
                    }
                }
            }
            let _ = worker.tx.send(Msg::Stream(ResolvedStream {
                source,
                episode_url,
            }));
        });
    }

    pub fn viewer(&self) {
        self.spawn(move |worker| {
            if worker.tokens().anilist.is_none() {
                return;
            }
            let client = worker.anilist();
            if let Ok(viewer) = client.viewer() {
                let _ = worker.tx.send(Msg::Viewer {
                    id: viewer.id,
                    name: viewer.name,
                });
            }
        });
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
