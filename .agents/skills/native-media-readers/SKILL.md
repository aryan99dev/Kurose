---
name: native-media-readers
description: Rules for crates/media: embedded libmpv playback (hwdec, libass, tracks, speed, AniSkip, PiP), manga reader modes and prefetch, EPUB/novel rendering, and the download manager. Use when touching player state, readers, or offline downloads.
---

# Native media & readers

## Playback (libmpv)

- Backend: embedded libmpv via a thin FFI wrapper (`mpv_create`, render API or wid embedding),
  `hwdec=auto-safe` preferring `d3d11va`, then `nvdec`. Surface loss/device reset must recreate
  the render target, not the player. Audio: WASAPI, track switching without restart.
- Subtitles: libass on; load embedded and sidecar `.ass`/`.ssa`/`.srt`; keep styling from ASS
  (do not flatten to plain text); allow font provider from system + extension-bundled fonts.
- Playback state machine (in `media`, pure and testable): `Idle → Loading → Buffering ⇄
  Playing ⇄ Paused → Ended | Failed`. Every transition carries a reason; errors are typed.
  The UI observes state, never drives libmpv properties directly.
- Speed 0.25×–3.0× with pitch correction (`audio-pitch-correction=yes`); persist per-media
  speed separately from global default.
- Chapters and AniSkip: fetch stamps via the AniSkip API using AniList/MAL ids + episode;
  OP/ED pills appear from timestamp with enter/exit motion; skip sets position to segment end
  once, records the skip, never loops.
- Progress sync: report at 80% watched threshold **and** on pause/stop/close, debounced
  (≥10 s between writes). Offline queue replays when online. Never double-count: keep a
  per-episode synced flag + last position.
- PiP: Windows thumbnail/window-based PiP; keep controller state; release GPU resources on
  close. No blocking calls on the render thread.

## Manga reader

- Modes: Webtoon (continuous vertical, lazy strip), RTL paged, LTR paged, double-page spread
  (cover-aware pairing). Mode is per-series persisted.
- Prefetch: current ±1 page mandatory, 3 pages ahead when fast-scrolling; cap memory and
  evict offscreen pages. Decode on worker threads, upload on the render thread.
- Offline CBZ: read central directory, stream entries, no full extraction; support image
  ordering, and graceful handling of corrupt entries.
- Zoom: pinch with focal-point anchoring; double-tap zoom to point; pan bounded by image
  edges; page-turn uses velocity-aware snap. Never fight the vertical scroll in Webtoon mode.

## Novel reader (EPUB)

- Parse container/OPF/spine, render chapters (not whole book); CSS subset sanitized; images
  and ruby preserved. Fonts: bundled + system picker; line height, margins, justification;
  themes light/sepia/dark/AMOLED via tokens; page or scroll mode.
- Position saved as (spine index, progression 0..1) with tolerance for reflow changes.

## Downloads

- Queue is persisted (SQLite), resumable, and bounded by a concurrency setting (default 3).
  Downloads are content-agnostic: the extension supplies a direct URL/manifest; the manager
  handles it.
- HTTP range resume with ETag/Last-Modified validation; DASH/HLS only when explicitly
  provided; verify final size; write to `.part` then atomic rename; checksum when supplied.
- Per-task states: `Queued → Running ⇄ Paused → Completed | Failed`, with retry/backoff and
  cancellation that releases file handles. Disk-space preflight; never exceed user quota.
- UI shows aggregate progress and per-item speed/ETA; completion is a single event, not a poll.

## Tests

State machine transitions (including failure/retry), 80% sync debounce, chapter/AniSkip edge
cases (missing stamps, overlapping OP/ED), reader mode/prefetch invariants, resume with
mismatched ETag → restart cleanly, and cancellation leaves no partial file.
