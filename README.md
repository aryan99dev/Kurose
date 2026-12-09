# Kurose – Native Windows Anime & Manga Reader

Kurose is a native Windows 10/11 application for reading anime, manga, and light novels. Built with Rust, it delivers a GPU-rendered experience using the `eframe`/`wgpu` backend and `egui` for the UI layer.

## Features

### GPU-Rendered Application Shell
- Native Windows window with Mica/Acrylic vibrancy support
- GPU-accelerated rendering pipeline via `wgpu`
- Smooth transitions and animations using `egui` and custom shaders

### Routed User Interface
- **Home** – Hero carousels, continue-watching row, quick-launch cards
- **Search** – AniList-first search with domain-based extensions
- **Media Detail** – Anime/manga info, episode lists, cover/banner galleries
- **Library** – Watch history, progress tracking, status management
- **Extensions** – Manage domain-based `.kext` packages; add domains manually
- **Settings** – AniList/MAL configuration, Discord RPC, general preferences
- **Player HUD** – libmpv-embedded player with glassmorphic controls
  - Play/pause, seek/chapters, server/quality selection
  - Sub/dub audio track switching
  - Playback speed with pitch correction
  - Fullscreen toggle

### Real Trackers & Authentication
- **AniList** – Implicit grant OAuth (no PKCE, no secret stored in binary)
- **MyAnimeList** – Code+PKCE authorization flow with token refresh
- **Discord Rich Presence** – IPC named-pipe connection, activity updates
- **DPAPI** – Windows credentials store for token persistence

### Extensible Extension System
- Sandboxed Rhai runtime with safe APIs: `http_get`, `dom_text`, `dom_attr`, `json_get`, `json_parse`, `json_encode`, `urlencode`, `rc4_b64`
- WebView2 stream sniffer for `.m3u8`/`.mp4` streams (captures Referer/User-Agent)
- Extension capabilities: `search`, `get_anime_info`, `get_episodes`, `get_chapters`, `extract_stream`, `get_pages`
- Generic extension generator (`kurose --e2e`) creates `.kext` packages from a domain
- Extensions stored in `%APPDATA%\Kurose\extensions\`
- Generated extensions are gitignored; no hardcoded streaming domains in tracked files

### Playback & Reading
- **libmpv Embedding** – Full-featured media player with track switching, volume, and speed controls
- **AniSkip** – Automatic intro/outro skipping based on server-supplied timing data
- **Manga Reader** – Webtoon support with LTR/RTL layout modes, double-page spreading, prefetch navigation
- **EPUB Reader** – Container/OPF/spine parsing; text extraction with formatting preservation
- **Resumable Downloads** – HTTP Range downloads; ffmpeg HLS muxing for offline viewing
- **Progress Sync** – 80% debounced sync to AniList/MAL server

### Import & Setup
- **Add Domain** – Prompt for a video/streaming site domain; generates a `.kext` package with search/episodes/stream routes
- **MAL Loopback PKCE** – Opens browser for authorization; returns to `kurose://auth`
- **First-run Wizard** – Guides through AniList/MAL setup the first time the app launches

## Building & Running

### Prerequisites
- Rust toolchain (`rustc 1.70+` recommended)
- `scripts/dev-env.sh` sources the MinGW toolchain
- WebView2 runtime installed (Windows 10/11 or separate installer)
- ffmpeg available on `PATH` for download muxing

### Commands
```bash
# Source the development environment
source scripts/dev-env.sh

# Headless self-check (Milestone 1)
cargo run -- --smoke

# Native motion preview (Milestone 1)
cargo run -- --preview

# Native app window (default; same as --gpu)
cargo run

# End-to-end local extension tests
cargo run -- --e2e
```

### Release Build
```bash
cargo build --release -p kurose
# Produces kurose.exe in target/release/

# Build the self-contained installer (installs to %LOCALAPPDATA%\Kurose,
# creates Start Menu + Desktop shortcuts, and launches the app):
cd installer && cargo build --release
# Output: installer/target/release/KuroseSetup.exe
# Release asset: dist/KuroseSetup.exe
```

## Technical Notes

- **UI Isolation** – The `ui` crate depends only on `core`; all GPU/routing logic lives in the binary (`kurose/src/app.rs`, `kurose/src/main.rs`)
- **Extension Sandbox** – Rhai scripts cannot FS-access or process-spawn; all HTTP goes through a bounded client with rate-limiting and browser-style headers
- **Firewall** – `cargo test --workspace` includes a firewall test that rejects extensions embedding site manifests or content domains in tracked source
- **No PKCE/Scopes on AniList** – Per design, AniList uses implicit grant without PKCE or scope negotiation
- **MAL PKCE** – Standard code flow with PKCE; token refresh handled automatically

## Project Structure

```
kurose/           – Binary crate (eframe/wgpu shell + egui UI)
crates/core/      – Core data types: Cache, Media, MediaListEntry, Palette, MaterialRoles
crates/sync/      – AniList/MAL/Discord trackers; HTTP transport; token store
crates/ext-runtime/ – Rhai host, WebView2 sniffer, manifest validation, sandbox limits
crates/media/     – libmpv binding, EPUB reader, download engine, AniSkip client
crates/ui/        – GPU probe, theming, utility widgets
```

## License

MIT OR Apache-2.0 (dual-licensed like the Rust project)