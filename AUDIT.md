# Dantotsu → Kurose parity matrix

Reference: `itsmechinmoy/Dantotsu` `main` @ `aa2e542`, cloned to gitignored
`.tmp-reference/Dantotsu`. This is a **targeted** audit: the coverage below lists every
area examined and every file opened or grepped. Screens/resources not listed were not
claimed as audited.

Status values: `parity` (workflow + visual behaviour recreated), `partial` (data/model
exists, UI pending), `missing`, `extension` (deliberately richer than the reference),
`n/a` (not replicated for licensing/clean-room reasons).

## Auth & trackers

| Feature | Reference evidence | Kurose | Status |
|---|---|---|---|
| AniList login | `Anilist.kt:298-305`, `Login.kt` | implicit grant, Auth Pin/loopback, DPAPI | partial (flow utility done) |
| Token storage | `Anilist.kt:314-323` prefs | DPAPI design; provider pending | partial |
| Token expiry | `Anilist.kt:360` `getTokenExpiryDays` | re-login policy | partial |
| MAL login | `connections/mal/Login.kt` | generic PKCE helper | partial |
| MangaBaka | `connections/mangabaka/Login.kt` | `TrackerService` | partial |
| ComicK OAuth2 code | `Comick.kt:28-119` | generic code+PKCE helper | partial |
| Discord RPC | `RPCManager.kt`, `DiscordPresenceMapper.kt` | not started | missing |
| Rate limit / coalescing / cache | `AnilistRateLimiter.kt`, `...Coalescer.kt`, `...ResponseCache.kt` | rate-limit type + coalesce key; client | partial |

## AniList documents

| Area | Evidence | Kurose | Status |
|---|---|---|---|
| Viewer, media, search | `AnilistQueries.kt` string builders | typed documents + variables | parity (client) |
| Save/delete/favourite entry | `AnilistMutations.kt` | save/delete/toggle documents | partial |
| Lists, stats, activity, forum, notifications | `AnilistQueries.kt` 600–2530 | models not yet | missing |
| Home sections | `HomeFragment.kt:379-478` | not started | missing |

## Screens

Reference activities: 53 (list captured in `ARCHITECTURE.md` §2.3). Main tabs are
Home / Anime / Manga / Novel / Profile via `ViewPager2` (`MainActivity.kt:724-758`).
All 53 are `missing` in the UI today except the preview shell; routes are specified in
`ARCHITECTURE.md` §2.3. No screen is claimed as parity.

## Motion (reference → Kurose)

| Reference motion | Evidence | Kurose primitive | Status |
|---|---|---|---|
| Tab paging | `ViewPager2`, `MainActivity.kt:280-300` | SharedAxisX | parity (engine) |
| Bottom bar indicator | vendored AnimatedBottomBar | ElasticPill | extension |
| Card → details | `MediaAdaptor.kt:700` et al. | ContainerTransform | parity (engine) |
| Slide screens | `res/anim/slide_*` 300 ms | SharedAxisX/Y | parity |
| Pop scale | `bounce_zoom.xml`, `over_shoot.xml` | overshoot easing / spring | parity |
| Double-tap seek | `PlayerGestureManager.kt:174-200` 800 ms | logo/seek reveal timing | partial (timing tokens) |
| Splash draw + exit | `anim_splash.xml`, `MainActivity.kt:236-264` | LogoDraw + preview | parity (sampler) |
| Dynamic colour | `materialKolor`, `ThemeManager.kt` | OKLab palette + 350 ms morph | parity (engine) |
| Stagger, blur header, carousel, shimmer | not present in reference | Stagger, HeroParallax, CarouselFocus, Shimmer | extension |

Corrections to the brief: the reference has **no** `res/animator/`, `res/transition/`,
`MotionScene`, custom item animator staggering, Gaussian-blur header ramp, elastic navbar
code, or double-page spread mode. Its manga reader supports horizontal/vertical paging and
RTL (`MangaReaderActivity.kt:1088-1181`). `res/anim/` has 8 files; `anim_splash.xml` is an
animated vector.

## Players / readers / downloads

| Feature | Evidence | Kurose | Status |
|---|---|---|---|
| mpv playback state | `MpvPlayerActivity` + `player/*` | `Player` state machine | parity (state only) |
| Speed 0.25–3× | `MpvPlayerActivity.kt:1379-1387` | validated setter | parity |
| AniSkip | `PlayerAniSkipManager.kt`, `others/AniSkip` | schedule/hints | partial |
| 80% progress sync | `PlayerProgressManager.kt` (behaviour) | reporter with threshold + debounce | parity (logic) |
| Manga modes | `MangaReaderActivity.kt` | Webtoon/LTR/RTL/spread model | partial |
| Novel/EPUB | Readium in `novel/` | not started | missing |
| Downloads | `download/video/*`, services | resumable queue state | partial |
| Extension model | Aniyomi-derived (`eu/kanade`, `aniyomi/`) | own `.kext` host | extension (new schema) |

## Coverage honesty

Opened/grepped for this audit: `app/build.gradle.kts`, `MainActivity.kt`,
`connections/anilist/{Anilist,Login,AnilistQueries,AnilistMutations}.kt`,
`connections/{comick,mal,mangabaka,discord}/*.kt`, `home/{HomeFragment,LoginFragment}.kt`,
`media/MediaAdaptor.kt`, `media/anime/player/{PlayerGestureManager,DantotsuPlayerManager}.kt`,
`media/anime/MpvPlayerActivity.kt`, `media/manga/mangareader/MangaReaderActivity.kt`,
`media/novel/novelreader/*`, `download/**`, `settings/**`, `res/anim/*`,
`res/drawable/anim_splash.xml`, `res/layout` index, activity/fragment inventory.
Not read line by line: the remaining ~600 Kotlin files (forum, comments, widgets, torrent,
together, shizuku, aniyomi internals). They remain `missing/unaudited`, not parity.
