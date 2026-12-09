# Kurose architecture & reference audit

Status: **Step 1 complete; Step 2 targeted audit complete; Milestone 1 foundation complete
(GPU renderer and routed shell pending).**
Reference: `itsmechinmoy/Dantotsu` at `main` (`aa2e542`), shallow clone in gitignored
`.tmp-reference/Dantotsu`. Findings below cite files that were actually opened or grepped;
this is a targeted audit, not a line-by-line copy of all 664 Kotlin files.

## 1. What the reference actually is

- Native Android, **Jetpack Views** (XML layouts, `ViewBinding`, Groupie/RecyclerView)
  with a small Compose surface (`androidx.compose.ui` only appears in three Kotlin files).
- Navigation is **not** Jetpack Navigation/MotionLayout: `MainActivity` hosts a
  `ViewPager2` with `FragmentStateAdapter` and an `AnimatedBottomBar`
  (`nl.joery.animatedbottombar`, vendored AAR).
- `res/anim/` contains 8 files; **there is no `res/animator/`, `res/transition/`, or
  `MotionScene`**. The brief's assumed MotionLayout/transition files do not exist in the
  reference. Rich motion comes from library defaults, `ObjectAnimator`, `ActivityOptionsCompat`
  shared elements, `circularReveal`, and adapters.
- 190 layout XMLs, 538 XML files, 664 Kotlin files, 1292 tracked files.

Consequence: Kurose recreates the *observable* workflow and motion language, not a literal
resource mapping. Kurose's motion system is deliberately richer (one time-driven engine), but
the parity matrix tracks reference behaviour, not imagined XML.

## 2. Audit findings

### 2.1 Authentication & session

| Grant | Evidence | Behaviour |
|---|---|---|
| AniList | `connections/anilist/Anilist.kt:298-305`; `connections/anilist/Login.kt` | **Implicit grant**, `client_id=14959`, `response_type=token`; browser redirects to the app scheme; token is parsed from fragment/query (`access_token`) and saved. No PKCE, no refresh token. |
| AniList token storage | `Anilist.kt:314-323` | `PrefManager` (app prefs), not Credential Manager. Token expiry inferred from API, not a refresh flow (`getTokenExpiryDays`, `Anilist.kt:360`). |
| MAL | `connections/mal/Login.kt` | OAuth (own activity), token stored via prefs. |
| MangaBaka | `connections/mangabaka/Login.kt` | Own login activity/token. |
| ComicK | `connections/comick/Comick.kt:28-119`, `Login.kt` | OAuth2 **authorization code** at `comick.dev/api/auth/oauth2`, token exchange POST to `/token`. |
| Discord RPC | `connections/discord/RPCManager.kt`, `DiscordPresenceMapper.kt` | Local IPC presence with AniList/MAL buttons; cover image asset keys. |

**Kurose decision (verified):** AniList supports only the implicit grant and the
authorization-code grant **with a client secret**; it has no PKCE, scopes, or refresh tokens
(`docs.anilist.co/guide/auth`). A desktop binary must not ship a secret, so the built-in
AniList profile uses `response_type=token` and the documented Auth Pin page for manual paste,
with an optional loopback/custom-scheme capture. Tokens are stored with Windows DPAPI;
expiry means re-login. Generic PKCE is implemented for public-client trackers (MAL, ComicK)
and is never claimed for AniList. This is a correction to the original brief's assumption,
recorded in `AUDIT.md`.

### 2.2 AniList GraphQL surface

Documents are string-built in `connections/anilist/AnilistQueries.kt` and
`AnilistMutations.kt` (not `.graphql` files). Observed families:

- Media: details (characters, staff, relations, recommendations, reviews, external links,
  streaming episodes, trailer, tags, rankings, stats), search with filters, seasonal/trending/
  popular, airing schedule, genre/studio/author/character pages.
- User: profile, lists (with custom lists, score formats), stats (formats/statuses/scores/
  lengths/release years/genres/tags/countries/voice actors/staff/studios), activity feed,
  followers/following, reviews, favourites.
- Mutations: save entry (status/score/progress/dates/notes/repeat/private), delete entry,
  toggle favourite, list options, follow, like, thread/comment mutations, notifications
  (mark read, subscribe), custom lists.
- Infrastructure: `AnilistRateLimiter.kt`, `AnilistRequestCoalescer.kt`,
  `AnilistResponseCache.kt` — rate-limit awareness, in-flight de-duplication, response cache.
- Home sections: continue watching/reading, trending, seasonal, recently updated, recommendations
  (`home/HomeFragment.kt:379-478`).

**Kurose decision:** typed request structs + a document builder per operation (no string
interpolation of user values), normalized cache keyed by media id, ETag-less GraphQL with
`X-RateLimit-*` handling, 429 backoff, and request coalescing by document+variables hash.

### 2.3 Screens (Activities → Kurose routes)

Reference activities (53 incl. helpers): Main, MediaDetails, MediaListView, Search, Calendar,
Genre, Studio, Author, CharacterDetails, Review/ReviewView, Profile, List, Feed, Follow,
Notification, SingleStat, Forum, ThreadView, Status (stories), MpvPlayer, MangaReader,
NovelReader, WatchRoom, Settings, SettingsScreen, UserInterfaceSettings, ReaderSettings,
Extensions, DownloadQueue, FAQ, Calc, ImageSearch, Crash, ParserTest, MarkdownCreator, plus
five login activities and offline/download fragments.

Main tabs (`MainActivity.kt:724-758`): Home (login-gated per service), Anime, Manga, Novel,
Profile; tab set varies with `MediaServiceType` (AniList/MAL/MangaBaka/ComicK).

Bottom sheets (25): filter, book, chapters, current reader settings, custom, developers,
direct torrent, Discord RPC, extension test settings, font picker, GIF picker, Google Fonts,
image, media list (2 sizes), proxy, recycler, search, search filter, selector, settings,
source search, add repository.

**Kurose routes:** `home`, `anime`, `manga`, `novel`, `profile`, `media/:id`,
`media/:id/watch/:ep`, `media/:id/read/:ch`, `media/:id/novel/:ch`, `search`,
`search/filters`, `calendar`, `studio/:id`, `staff/:id`, `character/:id`, `reviews/:id`,
`forum`, `forum/:thread`, `notifications`, `downloads`, `settings/*`, `extensions`,
`login/:service`. Settings is a nested `SharedAxisZ` stack, not one giant activity.

### 2.4 Motion audit (every reference animation found)

| Reference | File | Parameters | Kurose primitive |
|---|---|---|---|
| Splash logo vector draw + exit | `res/drawable/anim_splash.xml`; `MainActivity.kt:236-264` | animated-vector; exit translateY 0→−h, `AnticipateInterpolator`, 200 ms | SVG stroke-dashoffset draw; anticipate-overshoot 200 ms exit |
| Splash delay | `MainActivity.kt:238-246` | 200 ms after start | timeline delay token |
| Tab paging | `MainActivity.kt:280-300`, `ViewPager2` | default pager scroll, no custom interpolator | SharedAxisX 300 ms |
| Bottom bar indicator | vendored `AnimatedBottomBar` (`item_navbar.xml`) | library spring/tab select | elastic pill, leading-edge-faster |
| Shared element (media card → details) | `MediaAdaptor.kt:700`, `CharacterAdapter.kt:51`, `StudioAdapter.kt:49`, `AuthorAdapter.kt:49`, `Stories.kt:412` | `makeSceneTransitionAnimation`, Android default move/fade | container transform 450 ms |
| Activity reload | `Functions.kt:474-489` | fade in/out (system) | Standard crossfade 200 ms |
| Slide in/out screens | `res/anim/slide_in_left/right`, `slide_out_left/right`, `slide_up/down` | translate 100%↔0, **300 ms**, default accelerate-decelerate | SharedAxisX/Y |
| Overshoot pop | `res/anim/bounce_zoom.xml`, `over_shoot.xml` | scale 0.3→1.0, 1000 ms, overshoot tension 1.4 | spring pop / overshoot curve |
| Player double-tap seek | `PlayerGestureManager.kt:174-200` | circular reveal 800 ms, card alpha 300 ms, text 150 ms, ±10 s | radial seek ripple |
| Fast-seek pill | `PlayerGestureManager.kt:352-355` | `%.2fx` speed label, compound drawable anim | seek ripple + label |
| Reader settings sheets | `res/anim/slide_up.xml` | 300 ms | SharedAxisY sheet |
| Status stories | `Stories.kt:412` | shared element + progress bars | container transform + progress |
| Settings list changes | `SettingsScreenActivity.kt:50`; `ChoiceSheet.kt:148` | item animator disabled | staggered cascade for content lists only |
| Image loading transitions | Glide + kenburns (`libs.kenburns`, `activity_media.xml`) | crossfade / Ken Burns pan-zoom | artwork crossfade + subtle parallax |
| Dynamic color | `materialKolor`, `themes/ThemeManager.kt`, `util/ColorEditor.kt` | Material You palette from cover | OKLab palette morph 350 ms |
| Splash pre-S | `MainActivity.kt:237-247` | 200 ms hold, anticipated exit | same |

Not found in reference (do not claim as parity work): MotionLayout scenes, `res/transition`,
RecyclerView item decorators for stagger, explicit Gaussian-blur header ramp, elastic navbar
code (library-internal), double-page spread toggle (pager supports RTL/vertical only,
`MangaReaderActivity.kt:1088-1181`). Kurose implements these as new, clearly-labelled motion
features; the parity matrix marks them "extension" not "parity".

### 2.5 Players, readers, downloads

- Player: `MpvPlayerActivity` + `player/` managers (Dantotsu, Progress, AniSkip, Subtitle,
  Cast, Discord, Gesture). mpv lib + ExoPlayer + Cast + MPD parser deps. Speed persisted per
  media (`MpvPlayerActivity.kt:1379-1387`); AniSkip stamps via `others/AniSkip`.
- Manga: `MangaReaderActivity` horizontal/vertical pager, RTL layout direction, per-mode
  settings dialog, SubsamplingScaleImageView, CBZ/archive deps.
- Novel: `NovelReaderActivity` with Readium (EPUB/PDF), font size multiplier, line height,
  margins, themes, settings dialog.
- Downloads: anime/manga/novel services + `download/video/` (DASH, HLS, direct range, fast
  downloader, progress aggregator), queue activity, offline fragments.
- Extensions: Aniyomi-derived extension model (`java/eu/kanade/tachiyomi`, `aniyomi/`),
  extension repos, per-extension preference fragments.

**Kurose decision:** libmpv embedded with `hwdec=auto-safe`/d3d11va; playback state machine in
`media` (pure, tested); AniSkip client; manga reader modes Webtoon/LTR/RTL/spread with
prefetch; EPUB renderer; resumable download queue. Content URLs come only from user `.kext`
extensions.

## 3. Kurose system design

```
kurose (bin) ── ui (design system, motion, routes, view models)
     │              │
     ├── sync ──────┼── media ── ext-runtime
     └──────────────┴── core (domain, cache, palette, config, errors)
```

- **core**: `Media`, `MediaListEntry`, `Progress`, `Ids`; config paths
  (`%APPDATA%\Kurose`); SQLite cache (media, lists, progress queue, downloads); palette
  extraction + OKLab roles.
- **sync**: AniList auth (implicit grant + pin/loopback, DPAPI storage), generic PKCE for
  trackers that support it, typed document builders, transport trait, rate limiter, cache;
  tracker adapters behind a `Tracker` trait; Discord RPC behind a feature so headless builds
  don't need IPC.
- **ext-runtime**: manifest schema, zip-slip-safe `.kext` import, domain resolver with
  mirrors and backoff, capability-scoped host API, script runner trait (Rhai behind `rhai`
  feature; WASM/WebView2 behind their features). **No site data in tree.**
- **media**: player state machine, progress reporter (80% + debounced), AniSkip segment
  logic, reader layout models, download queue state machine.
- **ui**: motion engine (pure, tested), design tokens, route/view-model descriptors.

### DMCA boundary

Tracked code contains the *schema* and the *host*, never a content site. `extensions-local/`
is gitignored for development of user extensions (e.g. the Milestone 3 reference extension);
the shipped binary loads only `%APPDATA%\Kurose\extensions\`. A workspace test scans tracked
files for a denylist of content hostnames and fails on a hit.

## 4. Milestones

| Milestone | Scope | Status |
|---|---|---|
| 0 | Brand assets, rea skill, AGENTS.md, 4 skills, audit | **done** |
| 1 | Workspace, icon pipeline, SQLite cache, palette, motion engine | **foundation done**; native preview, GPU renderer pending |
| 2 | AniList PKCE login + GraphQL client, trackers, UI parity | not started |
| 3 | `.kext` host + user extension for a reference site | not started |
| 4 | libmpv, readers, downloads | not started |

Milestones 2–4 require native UI/media milestones that are intentionally not claimed as done
here. `AUDIT.md` holds per-feature notes; `ARCHITECTURE.md` holds stable decisions.
