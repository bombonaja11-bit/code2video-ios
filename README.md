<div align="center">

<img src="docs/icon.png" width="128" alt="Code2Video app icon" style="border-radius: 28px;">

# Code2Video

**Render Remotion projects and code to MP4, entirely on your iPhone.**

[![Version 0.1.5 beta](https://img.shields.io/badge/version-0.1.5_beta-d9a441)](https://github.com/xexel-dev/code2video/releases)
[![iOS 17+](https://img.shields.io/badge/iOS-17%2B-000000?logo=apple&logoColor=white)](#install)
[![Android 8+](https://img.shields.io/badge/Android-8%2B-3DDC84?logo=android&logoColor=white)](#android)
[![MIT License](https://img.shields.io/badge/license-MIT-2ea44f)](LICENSE)
[![WhatsApp Channel](https://img.shields.io/badge/WhatsApp_Channel-25D366?logo=whatsapp&logoColor=white)](https://whatsapp.com/channel/0029VbA4zrMDzgT30VB1mp1J)

[English](README.md) · [Bahasa Indonesia](README.id.md)

</div>

Render [Remotion](https://www.remotion.dev/) projects (as a ZIP file) and
plain HTML/JavaScript code to MP4 video, entirely on your iPhone — no
server, no computer. Drop in a project ZIP or write code, scrub the
preview frame by frame, render deterministically, and save to Photos.

## Features

- **ZIP Project mode** — render a Remotion project from a `.zip` file:
  a from-scratch bundler (recursive local import resolution, light
  TypeScript stripping, JSX transform, `remotion`/`react` shims),
  scrubbable per-frame preview, project audio muxed into the MP4 (AAC).
- **Code mode** — write or paste HTML + JavaScript with a simple contract
  (`<canvas id="c">` + `renderFrame(t, frame, fps)`), three built-in
  examples (Jedag Beat, Star Particles, Lirikcode Typing), adjustable
  duration/fps/resolution, render to MP4.
- **three.js / WebGL** — three 0.169.0 vendored inside the app, a minimal
  `@react-three/fiber` shim (`Canvas`, `useFrame`, `useThree`, three
  elements like `<mesh>`), and DOM overlays (titles/subtitles)
  composited into each frame.
- **Deterministic rendering** — every frame is recomputed from its frame
  number, never from the wall clock; the same input renders the same
  video every time.
- **Two languages** — switch the whole interface between Bahasa
  Indonesia (default) and English with the ID/EN pill in the header;
  your choice is remembered.
- **Liquid Glass UI** — frosted glass panels, timeline ruler with
  playhead, mono timecode readout, render progress with cancel.
- **Rust core** — the ZIP parser, bundler, and render planning are
  written in Rust (no external dependencies), linked as a static library
  and called from Swift over a plain C FFI.

## How to use

### ZIP Project mode (Remotion)

1. Zip your Remotion project folder (entry `src/index.ts` or
   `src/index.tsx`, audio in `public/`).
2. Move the `.zip` file to **Files → On My iPhone → Code2Video**.
   The app detects ZIPs in that folder automatically — no upload button.
3. Open Code2Video and tap the ZIP name to load the project. The first
   composition is used; resolution/fps/frame count are read from the
   project.
4. Scrub the preview to check frames, then tap **Render jadi video**
   ("Render to video"). Save the MP4 to Photos or share it.

### Code mode

1. Pick a built-in example or write your own: a complete HTML document
   with `<canvas id="c"></canvas>` and a global
   `renderFrame(t, frame, fps)` function (`t` in seconds, `frame`
   0-based).
2. Draw only from `t` — avoid `Date.now()` and unseeded `Math.random()`
   so rendering stays deterministic.
3. Set duration (1–60 s), fps (24/30/60), and resolution
   (1080×1920 / 720×1280 / 1080×1080 / 1920×1080), then render.

## Supported / not supported

Supported:

- Remotion canvas 2D projects and three.js/WebGL projects (three
  0.169.0 vendored; bundled examples: RoomEnvironment,
  RoundedBoxGeometry, Reflector).
- Remotion/React shims: `Composition`, `AbsoluteFill`, `Sequence`,
  `Series`, `Loop`, `Freeze`, `Audio`, `Img`, `staticFile`,
  `useCurrentFrame`, `useVideoConfig`, `interpolate` (including
  extrapolation), `spring`, `Easing`, `random`, `delayRender`,
  `getInputProps`, basic hooks, context Providers.
- Light TypeScript: common annotations, `type`/`interface`, `enum`,
  `namespace`, `as`/`satisfies`, generics, class fields, JSX
  elements/attributes/children/fragments/spread/entities.
- CSS/image/font/JSON imports (stubbed/embedded), binary assets
  (image/font/audio/video) imported from `src/` embedded by full path,
  `@/` and `~/` aliases
  to `src/`, re-exports, literal dynamic imports.
- Stored + deflate ZIPs, ZIP64, backslash paths; mp3/wav/m4a/aac/flac/
  caf/aiff audio from `public/`.
- Clear error messages (in Indonesian) that name the cause — unsupported
  npm package, encrypted ZIP, and so on.

Not supported / honest limitations:

- `visualizeAudio` (`@remotion/media-utils`) is a stub returning zeros —
  audio-volume-driven animation (e.g. lip sync) will stay still; the
  audio itself is still muxed into the MP4.
- `Video`/`OffthreadVideo` are placeholders, not real video frames.
- CSS is not applied with full visual fidelity; DOM overlays are
  composited manually for a common style subset (background, absolute
  text, font/color/textAlign/textShadow/opacity). Complex flex/grid
  layouts may differ from a browser.
- npm packages beyond `remotion`/`react`/`react-dom`/`three`/
  `@react-three/fiber`/`@remotion/three`/`@remotion/media-utils` and
  local modules are rejected with a clear message (including
  `@react-three/drei`, `@remotion/skia/lottie/gif`, and other three
  examples).
- Only the **first composition** is rendered when a project has several.
  `calculateMetadata` must be synchronous; `React.lazy` and top-level
  await are not supported.
- `staticFile` images may be blank on the very first frame (async decode).
- Long renders are slow: thousands of 1080×1920 frames one by one on a
  phone can take tens of minutes and heat the device up. Keep the screen
  unlocked while rendering; progress and cancel are provided.

## Install

Releases ship as an **unsigned IPA** for sideloading:

1. Download `Code2Video-unsigned.ipa` from CI builds / the releases page.
2. Install with [AltStore](https://altstore.io/) or
   [SideStore](https://sidestore.io/) (a free Apple ID is enough; apps
   last 7 days per install and free slots are limited).
3. Requires **iOS 17.0 or later**.

## Build from source

The Xcode project is generated with
[XcodeGen](https://github.com/yonaskolb/XcodeGen) from `project.yml`
(the `.xcodeproj` is not committed). The Rust core is compiled to a
static library `libcode2video_core.a` for `aarch64-apple-ios`.

Locally (Mac):

```bash
# 1. Rust core for iOS
rustup target add aarch64-apple-ios
IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo build --release \
  --target aarch64-apple-ios --manifest-path rust/Cargo.toml
# host-side Rust tests:
cargo test --manifest-path rust/Cargo.toml

# 2. Xcode project + app
brew install xcodegen
xcodegen generate
open Code2Video.xcodeproj
```

CI: the `codemagic.yaml` workflow `code2video-unsigned-ipa` (Mac mini M2)
installs rustup if needed, builds the Rust core, generates the XcodeGen
project, builds unsigned (`SYMROOT=$PWD/build`, signing disabled), then
packages and verifies `Code2Video-unsigned.ipa`.

Local bundler tests:

```bash
cargo test --manifest-path rust/Cargo.toml
node tools/test-projects.mjs
```

## Architecture

```
project.yml                  XcodeGen project definition (+ Rust core link)
codemagic.yaml               unsigned IPA build workflow
rust/
  Cargo.toml                 code2video-core crate (staticlib, no deps)
  src/lib.rs                 c2v_* FFI + render planning
  src/zip.rs                 ZIP parser (central directory, ZIP64)
  src/bundle.rs              Remotion bundler: local imports, TS strip,
                             JSX transform, remotion/react/R3F shims
  include/code2video.h       C interface for Swift
  examples/*.html            3 built-in Code mode examples
Code2Video/
  Code2VideoApp.swift        entry point
  ContentView.swift          Liquid Glass UI, editor, preview, results
  Renderer.swift             Code mode rendering (WebView + AVAssetWriter)
  ProjectImport.swift        ZIP detection + extraction from app folder
  ProjectRenderer.swift      ZIP project rendering + audio mux
  Vendor/three-vendor.js     three 0.169.0 + 3 examples (app resource)
  Assets.xcassets/           "Track Code" app icon
tools/                       bundler test harness (Node/headless Chromium)
```

Why Swift at all if the core is Rust? SwiftUI, WKWebView, and
AVAssetWriter are Apple APIs only callable from Swift/Objective-C. The
Swift side is a thin shell — UI, running the WebView, writing the MP4 —
while the ZIP parser, bundler, and render decisions live in Rust.

## License

[MIT](LICENSE) © 2026 xel. Vendored three.js is under its own MIT
license (`Code2Video/Vendor/LICENSE-three.txt`).

---

Code2Video is an open-source code-to-video renderer for iOS: drop a
Remotion project ZIP into the app folder and render it to MP4 entirely
on your iPhone — no Mac, no server. Built with a Rust core (ZIP parser
and bundler) and a SwiftUI shell, it supports three.js scenes, audio
muxing, and a Liquid Glass interface in Indonesian and English. The
unsigned IPA can be sideloaded with AltStore or SideStore on iOS 17+.


## Android

Code2Video also runs on Android (8.0+, arm64). Same Rust core via JNI,
Kotlin + Jetpack Compose shell with the same Liquid Glass look, Indonesian/
English toggle, and in-app credit.

- **Install:** download `Code2Video-0.1.5-beta.apk` from the
  [latest release](https://github.com/xexel-dev/code2video/releases) and
  sideload it (allow installs from your browser/files app). The APK is
  debug-signed, so Android may warn about an unknown developer.
- **Use:** tap **Pick Remotion project ZIP**, choose the project ZIP with the
  system file picker, scrub the preview, then **Render to video**. Code mode
  with the built-in examples works the same as on iOS. Finished MP4s can be
  shared/saved from the result button.
- **Build:** `android/` is a standard Gradle project; CI
  (`.github/workflows/android.yml`) builds the Rust core with cargo-ndk
  (arm64-v8a + x86_64) and runs `assembleDebug` on every push.
- **Notes:** long renders take minutes and heat the phone; WebGL/three.js
  frames depend on the device WebView. Same limitations as iOS:
  `visualizeAudio` stub, first composition only.
