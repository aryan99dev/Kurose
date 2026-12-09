# Kurose

A native Windows 10/11 recreation of Dantotsu's AniList-first media workflow, written in
Rust. Kurose tracks anime, manga and light novels through AniList (and other trackers),
reads manga/EPUB locally, and plays video through libmpv — while keeping all content
sources out of the binary in user-installed extensions.

> **Status: Milestone 1 foundation.** The workspace, brand/icon pipeline, SQLite cache, OKLab
> palette engine, motion engine, AniList auth/document layer and playback/reader/download
> state machines are implemented and tested (137 tests). The UI shell is currently a native
> framebuffer **preview** (`--preview`), not the final GPU renderer. The routed app shell,
> live tracker backends, mpv embedding and extension script engines are Milestones 2–4 and
> are **not** done. See `ARCHITECTURE.md` and `AUDIT.md` for the exact parity matrix.

## Quick start

```bash
git clone <this repo> kurose && cd kurose
cargo run -p kurose -- --smoke      # headless end-to-end self-check
cargo run -p kurose -- --preview    # native splash/motion/palette preview (Esc to quit)
cargo run -p kurose -- --preview --reduced-motion
cargo test --workspace
```

Requirements: Rust 1.80+ and a 64-bit C compiler for bundled SQLite. On this machine the
system MinGW is 32-bit only, so a portable 64-bit MinGW lives in gitignored `.tools/mingw64`;
run `source scripts/dev-env.sh` before Cargo. A Windows SDK is only needed if you later embed
the icon as an executable resource (not required today).

## Workspace

| Crate | Responsibility |
|---|---|
| `crates/core` | domain model, `%APPDATA%\Kurose` paths, SQLite cache, OKLab palette |
| `crates/sync` | AniList GraphQL documents/client, OAuth (implicit + generic PKCE), tracker trait |
| `crates/ext-runtime` | `.kext` manifest, domain/mirror resolver, zip-slip-safe import, sandbox policy |
| `crates/media` | playback state machine, 80% progress reporter, AniSkip, readers, download queue |
| `crates/ui` | design tokens, geometry, time-driven motion engine (curves, springs, flings, transitions) |
| `kurose` | binary, build-time SVG→PNG/ICO pipeline, smoke check, preview shell |

## Brand & icon pipeline

`assets/logo.svg` is rendered by `kurose/build.rs` with `resvg` into PNGs at
16/24/32/48/64/128/256 px, a multi-resolution `kurose.ico`, and a raw RGBA bitmap used for
the window icon and splash preview. Artifacts land in Cargo's `OUT_DIR`; the `.ico` path is
printed by `kurose --help`. `rc.exe` is intentionally not required, so builds work without
the Windows SDK; embedding the icon into the `.exe` (and tray) is an installer concern for a
later milestone.

## Design & safety rules

- **DMCA firewall:** tracked code contains no content hostnames, selectors or scrapers.
  Content access is exclusively user-imported `.kext` packages under
  `%APPDATA%\Kurose\extensions\` (development copies in gitignored `extensions-local/`).
  `cargo test` runs a scan that fails if a denylisted host appears in `crates/` or `kurose/`.
- **Errors:** `thiserror` per crate, no `unwrap`/`expect` on user or I/O paths in libraries.
- **Motion:** pure samplers over elapsed seconds; reduced-motion collapses movement to a
  ≤100 ms fade; tokens live in `crates/ui/src/motion/tokens.rs`.
- **Tokens:** AniList tokens are stored with Windows DPAPI (implementation lands with the
  login UI); they are never logged or placed in URLs that get persisted.

## Documentation

- `ARCHITECTURE.md` — audited reference behaviour, system design, motion mapping, milestones.
- `AUDIT.md` — per-feature parity matrix with the reference file evidence.
- `AGENTS.md` — contribution rules (workspace, DMCA, errors, verification).
- `.agents/skills/` — `rea`, `dantotsu-full-audit`, `fluid-multi-curve-motion`,
  `dmca-safe-extensions`, `native-media-readers`.

## License

MIT for Kurose code. Dantotsu is GPL-3.0 and is used only as a behavioural reference; no
reference source is copied. Kurose ships no third-party content or site definitions.
