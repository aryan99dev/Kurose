# Kurose — Agent & Contributor Rules

Kurose is a native Windows 10/11 (Rust) media-tracking and library client. It recreates the
*workflow* and *visual language* of Dantotsu (AniList-first tracking, multi-service library,
manga/novel readers, local playback) with an independent codebase. It is **not** a port: no
Kotlin, Java, XML, or Dantotsu source is copied, and no third-party content source ships.

## Workspace layout (Cargo workspace — do not restructure without an ADR)

```
crates/
  core/         domain types, config, errors, SQLite cache, palette/quantization
  sync/         AniList GraphQL client, OAuth2/PKCE, trackers (MAL, MangaBaka, ComicK), Discord RPC
  ext-runtime/  DMCA-safe .kext host: manifest, domain resolution, sandboxed scripting
  media/        playback state machine, AniSkip, readers (manga/novel), download queue
  ui/           design tokens, motion engine, layout/state, renderer-agnostic view models
kurose/         binary crate: window bootstrap, wiring, CLI/smoke entry points
```

Dependency direction is inward: `ui`/`sync`/`media`/`ext-runtime` may depend on `core`;
`core` depends on nothing in the workspace. The binary depends on all of them. No cycles.

## DMCA firewall (hard rule)

Tracked files and the compiled binary must not contain:

- hardcoded anime/manga/streaming site domains, mirrors, scrapers, or selectors;
- bundled site definitions, episode source resolvers, or proxy endpoints for content sites;
- scraped content, cover art, or third-party extension binaries.

Content access belongs exclusively to **user-imported `.kext` extensions** living in
`%APPDATA%\Kurose\extensions\` (development copies in gitignored `extensions-local/`).
Extensions are loaded at runtime from the user's filesystem; the binary only knows the
manifest schema and the sandbox interface. Metadata comes from AniList/tracker APIs.
`cargo test` includes a firewall test that greps tracked sources for blocked hostnames.

`.tmp-reference/` is a gitignored clean-room audit workspace. Nothing from it is copied into
tracked files; it may be deleted at any time and the build must not depend on it.

## Error handling

- Library errors: `thiserror` enums, one per crate boundary, with `#[source]` where a cause
  exists. No `Box<dyn Error>` in public APIs. `anyhow` is permitted only in the binary crate
  and tests.
- No `unwrap()`/`expect()`/`panic!()` in library code paths reachable from user input or I/O.
  Use `?`, `Option` combinators, or explicit fallbacks. `expect()` is acceptable only for
  compile-time invariants and is documented inline.
- Never discard an error silently. Log with context at the boundary that owns recovery.
- Parsing untrusted input (manifests, extension output, JSON) is fallible and bounded:
  size limits, timeout limits, and strict schema validation.

## Verification (mandatory after every milestone and after any non-trivial edit)

On this machine, run `source scripts/dev-env.sh` first: the system MinGW is 32-bit only, so a
portable 64-bit MinGW in gitignored `.tools/mingw64` supplies `CC`/`CXX`/`AR` for bundled
SQLite. A fresh clone needs that toolchain (or any 64-bit C compiler) placed there.

```
cargo check --workspace
cargo test --workspace
```

Both must pass with **zero errors**. Warnings are treated as debt: fix or justify. Do not
weaken or delete a failing test to get green; fix the cause. If a check cannot run in the
current environment, report it as not run — never as passing.

Optional focused checks while iterating:

```
cargo test -p kurose-core palette
cargo test -p kurose-ui motion
cargo clippy --workspace --all-targets -- -D warnings
```

## Motion & UI conventions

- All animation is driven by explicit time (`f32` seconds) and evaluated as pure functions
  (`Motion::sample(t) -> f32`) so it is deterministic and unit-testable at 60/120 Hz.
- Duration/easing tokens live in `crates/ui/src/motion/tokens.rs`, not inline magic numbers.
- Respect `prefers-reduced-motion`: all non-essential motion collapses to a ≤100 ms fade.
- Frame work is allocation-free on the hot path where practical. No blocking I/O on the UI
  thread. Animation state belongs to the UI crate, never to `core`.

## Network & storage

- All HTTP goes through `sync`'s transport abstraction; timeouts, retry with jitter, and
  rate limiting (AniList: respect `X-RateLimit-*`, back off on 429) are mandatory.
- Tokens are stored encrypted (Windows DPAPI) and never logged. Do not put tokens in URLs
  that are persisted or printed.
- SQLite access is serialized behind one connection (or a small pool) with migrations.
  Queries are parameterized; no string-built SQL.

## Skills

Project skills live in `.agents/skills/`. Read the relevant one before working in its area:

| Skill | Use for |
|---|---|
| `rea` | clean-room architecture/animation/protocol tracing (scoped) |
| `dantotsu-full-audit` | the reference audit and parity matrix |
| `fluid-multi-curve-motion` | motion primitives and transitions |
| `dmca-safe-extensions` | extension runtime, domains, sandboxing |
| `native-media-readers` | libmpv, manga/novel readers, downloads |

## Commit hygiene

Small, single-purpose commits. `cargo fmt --check` before committing. Reference the affected
crate(s) in the subject. Never commit `.tmp-reference/`, `extensions-local/`, tokens, or
generated binaries.
