<div align="center">

<img src="docs/icon.png" width="128" alt="Ikon aplikasi Code2Video" style="border-radius: 28px;">

# Code2Video

**Render proyek Remotion dan kode jadi MP4, langsung di iPhone kamu.**

[![Versi 0.1.5 beta](https://img.shields.io/badge/version-0.1.5_beta-d9a441)](https://github.com/xexel-dev/code2video/releases)
[![iOS 17+](https://img.shields.io/badge/iOS-17%2B-000000?logo=apple&logoColor=white)](#install)
[![Android 8+](https://img.shields.io/badge/Android-8%2B-3DDC84?logo=android&logoColor=white)](#android)
[![Lisensi MIT](https://img.shields.io/badge/license-MIT-2ea44f)](LICENSE)
[![Saluran WhatsApp](https://img.shields.io/badge/WhatsApp_Channel-25D366?logo=whatsapp&logoColor=white)](https://whatsapp.com/channel/0029VbA4zrMDzgT30VB1mp1J)

[English](README.md) · [Bahasa Indonesia](README.id.md)

</div>

Render proyek [Remotion](https://www.remotion.dev/) (file ZIP) dan kode
HTML/JavaScript jadi video MP4, langsung di iPhone — tanpa server, tanpa
komputer. Pindahkan ZIP proyekmu atau tulis kode, preview per frame, lalu
render deterministik frame demi frame dan simpan ke Foto.

## Fitur

- **Mode Proyek ZIP** — render proyek Remotion dari file `.zip`:
  bundler sendiri (resolusi impor lokal rekursif, strip TypeScript ringan,
  transform JSX, shim `remotion`/`react`), preview bisa di-scrub per
  frame, audio proyek di-mux ke MP4 (AAC).
- **Mode Kode** — tulis/tempel HTML + JavaScript dengan kontrak sederhana
  (`<canvas id="c">` + `renderFrame(t, frame, fps)`), tiga contoh bawaan
  (Jedag Beat, Partikel Bintang, Lirikcode Typing), atur durasi/fps/
  resolusi, render jadi MP4.
- **three.js / WebGL** — three 0.169.0 ter-vendor di dalam app, shim
  `@react-three/fiber` minimal (`Canvas`, `useFrame`, `useThree`, elemen
  three seperti `<mesh>`), overlay DOM (judul/subtitle) di-composite ke
  frame.
- **Render deterministik** — tiap frame dihitung ulang dari nomor frame,
  bukan dari jam dinding; hasil sama setiap render.
- **Dua bahasa** — ganti seluruh antarmuka antara Bahasa Indonesia
  (default) dan English lewat pill ID/EN di header; pilihanmu diingat.
- **UI Liquid Glass** — panel kaca frosted, timeline ruler dengan
  playhead, readout timecode mono, progress render + tombol batal.
- **Inti Rust** — parser ZIP, bundler, dan rencana render ditulis dalam
  Rust (tanpa dependency eksternal), di-link sebagai static library dan
  dipanggil Swift lewat C FFI.

## Cara pakai

### Mode Proyek ZIP (Remotion)

1. Zip folder proyek Remotion kamu (entry `src/index.ts` atau
   `src/index.tsx`, audio di `public/`).
2. Pindahkan file `.zip` ke **Files → On My iPhone → Code2Video**.
   App mendeteksi zip di folder itu otomatis — tidak perlu tombol upload.
3. Buka Code2Video, ketuk nama zip untuk memuat proyek. Komposisi pertama
   dipakai; resolusi/fps/jumlah frame dibaca dari proyek.
4. Scrub preview untuk memeriksa frame, lalu ketuk **Render jadi video**.
   Hasil MP4 bisa disimpan ke Foto atau dibagikan.

### Mode Kode

1. Pilih contoh bawaan atau tulis kode sendiri: dokumen HTML lengkap
   dengan `<canvas id="c"></canvas>` dan fungsi global
   `renderFrame(t, frame, fps)` (`t` detik, `frame` 0-based).
2. Gambar hanya berdasarkan `t` — jangan pakai `Date.now()` /
   `Math.random()` tanpa seed, supaya render deterministik.
3. Atur durasi (1–60 dtk), fps (24/30/60), resolusi
   (1080×1920 / 720×1280 / 1080×1080 / 1920×1080), lalu render.

## Didukung / belum didukung

Didukung:

- Proyek Remotion canvas 2D dan three.js/WebGL (three 0.169.0
  ter-vendor; examples yang dibundle: RoomEnvironment,
  RoundedBoxGeometry, Reflector).
- Shim Remotion/React: `Composition`, `AbsoluteFill`, `Sequence`,
  `Series`, `Loop`, `Freeze`, `Audio`, `Img`, `staticFile`,
  `useCurrentFrame`, `useVideoConfig`, `interpolate` (termasuk
  extrapolate), `spring`, `Easing`, `random`, `delayRender`,
  `getInputProps`, hooks dasar, context Provider.
- TypeScript ringan: anotasi umum, `type`/`interface`, `enum`,
  `namespace`, `as`/`satisfies`, generik, class fields, JSX
  elemen/atribut/children/fragment/spread/entities.
- Impor CSS/gambar/font/JSON (di-stub/di-embed), aset biner
  (gambar/font/audio/video) yang diimpor dari `src/` di-embed
  berkunci path penuh, alias `@/` dan `~/`
  ke `src/`, re-export, dynamic import literal.
- ZIP stored + deflate, ZIP64, path backslash; audio
  mp3/wav/m4a/aac/flac/caf/aiff dari `public/`.
- Pesan error jelas berbahasa Indonesia yang menyebut penyebabnya
  (paket npm tak didukung, zip terenkripsi, dll).

Belum didukung / batasan jujur:

- `visualizeAudio` (`@remotion/media-utils`) adalah stub yang
  mengembalikan nol — animasi berbasis volume audio (mis. gerak mulut)
  akan diam; audionya tetap di-mux ke MP4.
- `Video`/`OffthreadVideo` masih placeholder, bukan frame video asli.
- CSS tidak diterapkan secara visual penuh; overlay DOM di-composite
  manual untuk subset style umum (background, teks absolut, font/color/
  textAlign/textShadow/opacity). Layout flex/grid kompleks bisa meleset.
- Paket npm di luar `remotion`/`react`/`react-dom`/`three`/
  `@react-three/fiber`/`@remotion/three`/`@remotion/media-utils` dan
  modul lokal ditolak dengan pesan jelas (termasuk
  `@react-three/drei`, `@remotion/skia/lottie/gif`, examples three lain).
- Hanya **komposisi pertama** yang dirender bila proyek punya banyak
  komposisi. `calculateMetadata` harus sinkron; `React.lazy` dan
  top-level await belum didukung.
- Gambar `staticFile` mungkin kosong di frame pertama (decode async).
- Render panjang itu lambat: ribuan frame 1080×1920 satu per satu di HP
  bisa puluhan menit dan membuat HP panas. Layar jangan dikunci selama
  render; ada progress + tombol batal.

## Install

Rilis berupa **IPA unsigned** untuk sideload:

1. Unduh `Code2Video-unsigned.ipa` dari build CI / halaman rilis.
2. Install dengan [AltStore](https://altstore.io/) atau
   [SideStore](https://sidestore.io/) (akun Apple ID gratis cukup;
   app berlaku 7 hari per install dan slot app gratis terbatas).
3. Butuh **iOS 17.0 atau lebih baru**.

## Build dari sumber

Proyek Xcode dibuat dengan [XcodeGen](https://github.com/yonaskolb/XcodeGen)
dari `project.yml` (`.xcodeproj` tidak disimpan di repo). Inti Rust
dikompilasi jadi static library `libcode2video_core.a` untuk
`aarch64-apple-ios`.

Lokal (Mac):

```bash
# 1. Core Rust untuk iOS
rustup target add aarch64-apple-ios
IPHONEOS_DEPLOYMENT_TARGET=17.0 cargo build --release \
  --target aarch64-apple-ios --manifest-path rust/Cargo.toml
# tes logika Rust di host:
cargo test --manifest-path rust/Cargo.toml

# 2. Proyek Xcode + app
brew install xcodegen
xcodegen generate
open Code2Video.xcodeproj
```

CI: `codemagic.yaml` workflow `code2video-unsigned-ipa` (Mac mini M2)
memasang rustup bila perlu, build core Rust, generate proyek XcodeGen,
build unsigned (`SYMROOT=$PWD/build`, signing dimatikan), lalu
memaketkan dan memverifikasi `Code2Video-unsigned.ipa`.

Tes bundler lokal:

```bash
cargo test --manifest-path rust/Cargo.toml
node tools/test-projects.mjs
```

## Arsitektur

```
project.yml                  definisi proyek XcodeGen (+ link Rust core)
codemagic.yaml               workflow build IPA unsigned
rust/
  Cargo.toml                 crate code2video-core (staticlib, no deps)
  src/lib.rs                 FFI c2v_* + rencana render
  src/zip.rs                 parser ZIP (central directory, ZIP64)
  src/bundle.rs              bundler Remotion: impor lokal, strip TS,
                             transform JSX, shim remotion/react/R3F
  include/code2video.h       antarmuka C untuk Swift
  examples/*.html            3 contoh bawaan mode Kode
Code2Video/
  Code2VideoApp.swift        entry point
  ContentView.swift          UI Liquid Glass, editor, preview, hasil
  Renderer.swift             render mode Kode (WebView + AVAssetWriter)
  ProjectImport.swift        deteksi + ekstrak ZIP dari folder app
  ProjectRenderer.swift      render proyek ZIP + mux audio
  Vendor/three-vendor.js     three 0.169.0 + 3 examples (resource app)
  Assets.xcassets/           ikon app "Track Code"
tools/                       harness tes bundler (Node/Chromium headless)
```

Kenapa ada Swift kalau intinya Rust? UI (SwiftUI), WKWebView, dan
AVAssetWriter adalah API Apple yang hanya bisa dipanggil dari
Swift/Objective-C. Swift-nya shell tipis — tampilan, menjalankan
WebView, menulis MP4 — sedangkan parser ZIP, bundler, dan keputusan
render ada di Rust.

## Lisensi

[MIT](LICENSE) © 2026 xel. three.js ter-vendor di bawah lisensi MIT-nya
sendiri (`Code2Video/Vendor/LICENSE-three.txt`).

---

Code2Video adalah renderer code-to-video open-source untuk iOS: taruh
ZIP proyek Remotion di folder app dan render jadi MP4 langsung di
iPhone — tanpa Mac, tanpa server. Dibangun dengan inti Rust (parser
ZIP dan bundler) dan shell SwiftUI, mendukung adegan three.js, mux
audio, dan antarmuka Liquid Glass bahasa Indonesia dan Inggris. IPA
unsigned-nya bisa di-sideload pakai AltStore atau SideStore di iOS 17+.


## Android

Code2Video juga jalan di Android (8.0+, arm64). Inti Rust yang sama lewat
JNI, shell Kotlin + Jetpack Compose dengan tampilan Liquid Glass yang sama,
pilihan bahasa Indonesia/Inggris, dan credit di dalam app.

- **Install:** unduh `Code2Video-0.1.5-beta.apk` dari
  [release terbaru](https://github.com/xexel-dev/code2video/releases) lalu
  sideload (izinkan install dari browser/app file). APK-nya debug-signed,
  jadi Android mungkin memperingatkan developer tidak dikenal.
- **Pakai:** tap **Pilih ZIP proyek Remotion**, pilih ZIP proyek lewat file
  picker sistem, scrub preview-nya, lalu **Render jadi video**. Mode Kode
  dengan contoh bawaan sama seperti di iOS. MP4 hasil bisa dibagikan/
  disimpan dari tombol hasil.
- **Build:** `android/` proyek Gradle standar; CI
  (`.github/workflows/android.yml`) membangun inti Rust pakai cargo-ndk
  (arm64-v8a + x86_64) dan menjalankan `assembleDebug` tiap push.
- **Catatan:** render panjang bisa ber-menit-menit dan HP panas; frame
  WebGL/three.js tergantung WebView perangkat. Batasan sama seperti iOS:
  `visualizeAudio` stub, komposisi pertama saja.
