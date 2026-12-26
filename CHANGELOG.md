# Changelog

All notable changes to Code2Video are recorded here.
Format loosely follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [0.1.5 beta] — 2026-12-26

- Fix: render + preview now wait for `delayRender`/`continueRender`
  (native polls `__pendingDelayCount()` / awaits `__captureAsync`
  with a clear timeout) instead of capturing a blank first frame or
  accepting a Promise as a frame string. iOS and Android.
- Fix: mesin-format projects get `window.THREE` from the vendored
  three.js before `scripts/mesin.js` runs (not only in the shim
  after it), so top-level `THREE` use works without a local
  `assets/three.min.js`.
- Fix: binary assets imported from `src/` (image/font/audio/video)
  are embedded into `__assets` under their full path
  (e.g. `src/a/logo.png`), so `import logo from './a/logo.png'`
  resolves; `public/` assets keep their existing keys plus the
  full path.
- Restored the three built-in Code-mode examples
  (`rust/examples/jedag.html`, `partikel.html`, `lirikcode.html`)
  so the Rust core builds and tests from a fresh checkout.

## [0.1.4 beta] — 2026-12-26

- Settings menu (gear): language + render engine moved off the main
  screen. iOS: Metal / Standard / Hybrid (unstable). Android: GPU /
  Standard / Hybrid (unstable), with GPU family detection
  (Adreno/PowerVR/Mali/Xclipse/…). Hybrid converts frames in parallel
  (GPU + CPU lanes) with ordered append; labelled unstable.
- Fix: object-type array annotation ({...}[]) no longer breaks the
  bundle; Rust core statically linked on iOS again.

## [0.1.3 beta] — 2026-12-25

- In-app language switcher: Bahasa Indonesia (default) and English,
  ID/EN pill in the header, choice persisted. All UI strings, status
  messages, and common error messages follow the selected language.

## [0.1.2 beta] — 2026-12-25

- New "Track Code" app icon: three amber timeline bars indented like
  code lines, cut by a cream playhead.
- Preview stage fills the stage width; corner marks sit exactly on the
  preview corners.
- Scroll content is no longer covered by the bottom action bar.
- Code mode preview is no longer cropped on the right; the frame
  counter and timeline playhead follow the preview loop.

## [0.1.1 beta] — 2026-12-25

- Total UI redesign in Liquid Glass style (simulated on iOS 17):
  frosted glass panels over ambient glow, floating header and action
  bar, glass capsule mode switch, composition stats strip, preview
  stage with timeline ruler + timecode overlay, ZIP cards, editor with
  line-number gutter.

## [0.0.10 beta] — 2026-12-25

- Accessibility/UX pass: text contrast ≥ 4.5:1, Dynamic Type, ≥ 44pt
  touch targets, selected ZIP state with checkmark, "loading project"
  indicator, empty ZIP-folder state with numbered steps.

## [0.0.9 beta] — 2026-12-25

- Fixed rendered video coming out upside down (removed a wrong-way
  vertical flip when writing frames to the pixel buffer).

## [0.0.8 beta] — 2026-12-25

- Large bundler robustness audit: regex-aware scanner (a quote inside a
  regex no longer swallows following code), enum/namespace/`satisfies`/
  generics/class fields/decorators, CSS/image/font/JSON imports,
  `@/`+`~/` aliases, ZIP64 and backslash paths, wav/m4a/aac/flac/caf/
  aiff audio.
- Deferred vnode runtime: `Sequence`/`Loop`/`Freeze`/`Series` and
  context Providers now resolve correct local frames; `Img`/`staticFile`,
  `interpolate` extrapolation, `Easing` variants, `random`,
  `delayRender`.
- JavaScript errors surface clearly with a stack instead of a generic
  "A JavaScript exception occurred"; unsupported features (other npm
  packages, `React.lazy`, top-level await, encrypted ZIP) are rejected
  with messages naming the cause.

## [0.0.7 beta] — 2026-12-25

- UI revision: graphite ramp, one muted amber accent, off-white primary
  button, mono frame figures, timeline ticks. Function unchanged.

## [0.0.6 beta] — 2026-12-25

- Two-pass rendering: video first, then audio mux (compressed video
  copy, no re-encode), 10-second stall watchdog, silent fallback with a
  warning if audio fails. Fixes renders stalling mid-way.

## [0.0.5 beta] — 2026-12-25

- Fixed renders freezing at the same frame every time (AVAssetWriter
  backpressure deadlock): async waiting while pumping audio, decoding
  off the main thread, throttled progress.
- Preview scaled to fit (overlay text no longer ~3× too large), shadow
  map 2048→1024 and JPEG 0.85 for faster renders.
- Vendored three.js 0.169.0 with a minimal `@react-three/fiber` shim
  and DOM overlay compositing (landed just before 0.0.5).
