---
name: dantotsu-full-audit
description: Rules for auditing the Dantotsu reference app file by file (Kotlin/Java, XML layouts, resources, OAuth flows, GraphQL documents) and maintaining Kurose's parity matrix. Use when tracing a reference feature, checking parity, or adding an audit finding.
---

# Dantotsu full audit

## Ground truth first

The reference lives in gitignored `.tmp-reference/Dantotsu` (shallow clone). It is a **Jetpack
Views + ViewPager2 app with a small Compose surface**, not a MotionLayout app. Verify before
assuming a framework: check `app/build.gradle.kts` and `res/anim/` (only 8 files) before
attributing behaviour to `res/animator/`, `res/transition/`, or `MotionScene` — those
directories do not exist in the reference. Record what is there, not what the brief expects.

## Audit method

1. **Inventory before reading.** Count and list: `*.kt`, `*.java`, `res/layout`, `res/anim`,
   `res/menu`, `res/navigation`, `assets/`, `aidl/`. Use the counts as a coverage budget.
2. **Trace by feature, not by folder.** For a feature, find: entry point (Activity/Fragment/
   adapter), layout XML, state holder/ViewModel/service, network documents, prefs keys, and
   string resources. Write down every file path you actually opened.
3. **Every claim gets a file:line.** Findings without a path are hypotheses, not findings.
   Note negative findings too ("no `res/transition/`; shared elements are
   `ActivityOptionsCompat.makeSceneTransitionAnimation` in `MediaAdaptor.kt:700`").
4. **Protocols:** copy request/response *shapes* (field names, types, nullability), never
   tokens, client secrets, or user data. Document auth grant type, storage, refresh, and
   error handling. Reimplement independently; do not paste Kotlin into Rust.
5. **Animations:** for each, record trigger, property, from→to, duration, interpolator or
   spring parameters, and overlap/stagger. Android `ObjectAnimator`/`ViewPropertyAnimator`
   defaults (`accelerate_decelerate`, 300 ms) must be stated explicitly when relied on.
6. **Screens:** enumerate Activities + Fragments + bottom sheets, then map each to a Kurose
   route and view model. Unmapped screens stay in the parity matrix as `missing`.

## Required coverage list (do not silently skip)

- Auth: AniList implicit grant (`response_type=token`, custom scheme callback, token parse in
  `connections/anilist/Login.kt`), MAL, MangaBaka, ComicK OAuth2 code exchange, Discord RPC.
- AniList documents: home sections, media details (characters/staff/relations/recommendations),
  lists, search/filter, notifications, forum/threads, reviews, activity feed, stats, mutations
  (status/score/progress/favorite/list options), rate limiter, request coalescer, response cache.
- UI: onboarding/login, Home, Anime, Manga, Novel, Profile, stats, notifications, offline,
  downloads, settings hierarchy, search + advanced filters, calendar, forum, media list editor.
- Players/readers: mpv + ExoPlayer + cast controllers, gestures, AniSkip, speed, tracks,
  subtitle dialog, manga reader modes/settings, novel reader settings, Readium.
- Downloads: anime/manga/novel services, DASH/HLS/range downloaders, aggregator, queue UI.
- Resources: every `res/anim/*.xml`, `anim_splash.xml`, layouts' `android:animateLayoutChanges`,
  adapter item animations, custom views (`ColorEditor`, charts, kenburns, webgpuviewer).

## Output format

Append to `AUDIT.md` under the relevant feature heading:

```
### <Feature>
Reference: <paths with line numbers>
Behaviour: <observable contract, precise>
Edge cases: <errors, empty, offline, rate limit, resume>
Kurose target: <crate/route/module> | status: parity | partial | missing | n/a
Notes: <licensing/DMCA concerns; anything intentionally not replicated>
```

Update `ARCHITECTURE.md` only for stable conclusions, not raw notes.

## Honesty rules

- A file list is not a file audit. Do not claim "every file inspected" when only seeded
  greps ran; say "targeted audit, N files opened, coverage listed".
- Never infer animation parameters from a library name alone.
- Keep the reference disposable: no build step may read `.tmp-reference/`.
