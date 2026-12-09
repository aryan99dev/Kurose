---
name: fluid-multi-curve-motion
description: Rules for the Kurose motion engine in crates/ui/src/motion. Use when adding or changing easing curves, springs, flings, container transforms, shared-axis transitions, parallax headers, staggered reveals, elastic pills, or player/reader micro-interactions.
---

# Fluid multi-curve motion

Kurose animates from **one time-driven engine** in `crates/ui/src/motion/`. Every primitive is
a distinct type — no single generic spring doing everything, and no ad-hoc easing in widgets.

## Architecture rules

- `Motion` samples progress from elapsed seconds: `fn sample(&self, t: f32) -> f32`. Pure,
  deterministic, no clocks inside curves. The frame loop owns time.
- A `Timeline` composes tracks (`delay`, `duration`, per-property curve) and yields a
  `SampleSet` per frame. Stagger is a `Timeline` feature, not duplicated per list widget.
- One frame source: the renderer asks the UI state for animations and gets immutable samples.
  Animations never mutate domain (`core`) state; they interpolate presentation values.
- 60–120 Hz: target frame budget 8.3 ms at 120 Hz. No allocation in `sample`; preallocate
  track scratch. Never sleep to fake timing; use the compositor's vsync timestamp.
- Reduced motion: `MotionPrefs::reduced` returns a ≤100 ms linear fade and zero translate/
  scale. Every transition must honour it.

## Curve tokens (`motion/tokens.rs`)

| Token | Cubic bezier |
|---|---|
| Standard | (0.2, 0.0, 0.0, 1.0) |
| EmphasizedDecelerate | (0.05, 0.7, 0.1, 1.0) |
| EmphasizedAccelerate | (0.3, 0.0, 0.8, 0.15) |
| LegacyDecelerate | (0.0, 0.0, 0.2, 1.0) |
| Linear | (0.0, 0.0, 1.0, 1.0) |

Overshoot / AnticipateOvershoot: tension 1.4, factor 1.0 (reference `over_shoot.xml`).
Implement as a curve adapter around the standard interpolator, clamped only where the
product requires (e.g. opacity must clamp to 0..1; scale must not).

Springs: damped harmonic oscillator with `stiffness`, `damping_ratio`, `mass`; integrate with
fixed sub-steps (≤1/240 s) and quit at velocity+displacement epsilon. Expose
`SpringSpec::critically_damped`, `::underdamped`, `::overdamped`. Never let an underdamped
spring drive a value the renderer cannot represent (negative scale on text).

Fling/decay: `v(t) = v0 * exp(-friction * t)`, distance integrated analytically; stop when
|v| < threshold. Used for scroll fling and carousel snap, not for UI emphasis.

Durations belong in tokens (ms): micro 100/150, small 200, medium 300, large 400, hero 450,
palette morph 350.

## Required primitives

1. **Container transform** (poster → details): interpolate bounding rect, corner radius
   16→0 px, artwork crop, and scrim opacity; background crossfade behind the morph. Rect and
   radius use EmphasizedDecelerate; scrim uses Standard. 450 ms.
2. **Collapsing parallax hero**: banner translates at 0.5× scroll; Gaussian blur radius and
   tonal scrim ramp with collapse fraction; clearlogo/title scales down; floating actions
   morph into a docked frosted bar. Blur must be progressive and GPU-budgeted (downsample).
3. **SharedAxis X**: horizontal slide ±30 px + fade, 300 ms Emphasized pair, for main tabs
   (Home, Anime, Manga, Novel, Profile). **Y**: vertical lift for sheets/dialogs. **Z**: depth
   scale 0.92→1.0 + fade for nested pages (Settings, Character/Staff, Studio).
4. **Staggered cascade**: per-item delay 25–40 ms, capped at 300 ms, translate Y +8→0,
   opacity with EmphasizedDecelerate. Episodes, search results, carousels.
5. **Elastic navbar pill**: pill width/center follow selection with leading-edge-faster
   asymmetry (critically damped main spring + faster leading edge); outlined→filled icon
   crossfade at the midpoint; no bounce past the destination tab bounds.
6. **Parallax spotlight carousel**: inner artwork shifts viewport-relative (≤12 px); center
   scale 1.0 → 0.94 at edges, interpolated by normalized distance from viewport center.
7. **Player micro-interactions**: double-tap ±10 s radial reveal from tap point (800 ms,
   reference `PlayerGestureManager.kt`), seek ripple, drawer slide-in (episodes/subtitles/
   quality), AniSkip pill enter/exit, pinch-zoom focal interpolation that keeps the focal
   point stationary, page-turn physics for paged readers.
8. **Skeletons**: diagonal gradient shimmer driven by a sawtooth phase; clip to rounded rect;
   pause when offscreen.
9. **Material You palette morph**: 350 ms OKLab lerp of surface/primary/secondary/tertiary
   roles after cover-art dominant-color extraction; no hue jumps through gray (interpolate
   in OKLab, then gamut-map).

## Tests (required for every curve/spring)

- Bezier endpoints and monotonicity; `t=0→0`, `t=1→1`.
- Spring settles within expected time; no NaN/Inf; overdamped never overshoots.
- Pause/resume and timeline seeking are deterministic: `sample(t)` independent of call order.
- Golden samples at 60 Hz and 120 Hz for container/shared-axis/stagger.
