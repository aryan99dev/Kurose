---
name: dmca-safe-extensions
description: Rules for crates/ext-runtime, the decoupled .kext extension host with runtime-editable base_domain/mirror_domains, sandboxed Rhai/WASM scripts, and a WebView2 clearance fallback. Use when adding extension capabilities, manifest fields, import UX, or domain resolution.
---

# DMCA-safe extensions

## Core invariant

The Kurose binary contains **no content sites and no scrapers**. It ships a host that loads
user-supplied `.kext` packages from `%APPDATA%\Kurose\extensions\`. Development packages live
in gitignored `extensions-local/`. If a change would put a hostname, selector, or resolver in
tracked source, it is rejected.

## Package format

```
<extension>/
  manifest.json      # required, schema-validated, size-capped
  index.rhai         # or main.wasm; entrypoint named by manifest
  assets/            # optional icons (no remote fetches at load time)
```

Manifest (minimum): `id`, `name`, `version`, `api_version`, `entrypoint`, `language`
(`rhai`|`wasm`), `capabilities` (subset: `search`, `details`, `episodes`, `chapters`, `sources`,
`http`), `base_domain` (runtime-editable), `mirror_domains` (array, runtime-editable),
optional `webview_fallback` and `notes`. Validate `id` as reverse-DNS-ish slug; reject path
separators, `..`, absolute paths, symlinks escaping the extension dir, and unknown fields that
declare privileges. Cap manifest at 64 KiB; cap scripts at 1 MiB.

## Domain resolution

`DomainResolver` owns `base_domain` + ordered `mirror_domains`. Resolution order:
user override (settings, persisted in `settings.json`) → manifest base → mirrors in order.
Health-check lazily: a failed DNS/TLS/HTTP status marks the mirror `degraded` with exponential
backoff; never probe all mirrors on every request. Expose the editable fields in UI with
validation (scheme must be https unless the user explicitly enables local dev) and a "test"
action. Persist overrides separately from the package so updating an extension does not erase
them.

## Sandbox rules

- Rhai: fresh engine per extension, operation/recursion/depth limits, no file or process
  access, HTTP only through the host `http` capability with allowlisted schemes and a
  per-call timeout (10 s) and response cap (8 MiB). No OS APIs.
- WASM: WASI subset without filesystem/network preopens; host imports are the only I/O.
- The host exposes a narrow API: `log`, `http_get`, `json_parse`, `select` (declarative
  selector list, executed by the host), `cache_get/set` (namespaced, TTL). Scripts return
  **data**, never code, and never URLs the host will fetch blindly beyond `http_get` policy.
- Panics/errors from a script are caught at the boundary, logged with the extension id, and
  surfaced as a non-fatal UI error. One extension cannot crash the app.
- WebView2 fallback: offscreen, no persistent profile, no downloads, cookie clearing after
  clearance, only for pages the extension explicitly marks; never auto-solve CAPTCHAs.

## Import/update UX

Drag-drop or file picker of `.kext` (zip) → validate manifest → extract to temp → reject
symlinks/zip-slip → atomic rename into extensions dir → list with version, capabilities, and
domain editor. Updates require user confirmation when capabilities grow. Add removal that
deletes only the package directory.

## Tests

Manifest validation (valid, missing fields, bad id, oversize, unknown capability), zip-slip
rejection, domain fallback ordering, degraded backoff, script timeout/recursion cap, and a
repo-wide firewall test that fails if a blocked content hostname appears in tracked files.

## Firewall test contract

`cargo test -p kurose-ext-runtime firewall` plus a workspace test scan tracked `*.rs`,
`*.toml`, `*.json`, `*.md` (excluding `.agents/skills` examples and `.tmp-reference`) for a
denylist. The denylist itself is a test-only fixture, not shipped config.
