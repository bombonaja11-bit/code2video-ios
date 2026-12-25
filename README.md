# Code2Video

App iOS buat xel: tulis/tempel kode HTML + JavaScript, render frame-by-frame
jadi MP4 langsung di iPhone (default 1080×1920, 30 fps), simpan ke Foto
atau bagikan lewat share sheet.

- Bundle ID: `com.xel.code2video`
- Target: iOS 17.0 (iPhone 12 / iOS 17.5.1 aman)
- Bahasa: **Rust** untuk core logic, SwiftUI untuk shell UI
- Mode Kode: tanpa audio. Mode Proyek ZIP: audio `public/*.mp3` di-mux ke MP4.

## Arsitektur: Rust core + Swift shell

Logika inti app ini ditulis dalam **Rust** (`rust/`, crate
`code2video-core`, tanpa dependency eksternal), dikompilasi jadi static
library `libcode2video_core.a` untuk `aarch64-apple-ios`, lalu di-link
ke app dan dipanggil dari Swift lewat C FFI polos
(`rust/include/code2video.h` + bridging header, tanpa swift-bridge).

Yang tinggal di Rust dan benar-benar dipanggil Swift:

- 3 contoh bawaan (`rust/examples/*.html`) — `c2v_example_*`
- rencana render: validasi parameter, jumlah frame, waktu frame,
  bitrate H.264 — `c2v_validate`, `c2v_frame_count`, `c2v_frame_time`,
  `c2v_bitrate`
- builder script JS capture per frame (validasi canvas/renderFrame +
  `toDataURL`, error `ERR:...`) — `c2v_capture_js`
- parser ZIP (central directory) — `c2v_zip_entries`
- bundler proyek Remotion: resolusi impor lokal rekursif, inline JSON,
  strip TypeScript ringan, transform JSX -> `h()`, shim `remotion`/`react`
  deterministik per frame — `c2v_bundle_project`

Kenapa masih ada Swift? UI (SwiftUI), WKWebView, dan AVAssetWriter
adalah API Apple yang hanya bisa dipanggil dari Swift/Objective-C —
Rust tidak punya akses langsung ke sana. Jadi Swift-nya shell tipis:
tampilan, menjalankan WebView, dan menulis MP4; semua keputusan
logika (contoh, hitungan, script) datang dari Rust.

## Kontrak kode

Kode yang dimasukkan adalah dokumen HTML lengkap dengan dua syarat:

1. Ada `<canvas id="c"></canvas>`.
2. Ada fungsi global `renderFrame(t, frame, fps)`:
   - `t` = waktu dalam detik (0, 1/fps, 2/fps, …)
   - `frame` = nomor frame (0-based)
   - `fps` = frame rate pilihan

Aturan penting:

- Gambar **hanya** berdasarkan `t`. Jangan pakai `Date.now()`,
  `performance.now()`, atau `Math.random()` tanpa seed — render harus
  deterministik, tiap frame dihitung ulang dari `t`.
- Ukuran canvas diatur app sesuai resolusi pilihan sebelum `renderFrame`
  dipanggil. Baca `c.width` dan `c.height` di dalam fungsi, jangan
  hardcode 1080×1920.
- Semua aset harus inline (CSS/JS di dokumen yang sama). Tidak ada
  akses file lokal; font sistem saja yang aman.

Contoh minimal:

```html
<!DOCTYPE html>
<html><head><meta charset="utf-8">
<style>html,body{margin:0;background:#000}canvas{display:block;width:100vw;height:100vh}</style>
</head><body>
<canvas id="c"></canvas>
<script>
function renderFrame(t, frame, fps) {
  var c = document.getElementById('c');
  var x = c.getContext('2d');
  x.fillStyle = '#111'; x.fillRect(0, 0, c.width, c.height);
  x.fillStyle = '#fff';
  x.font = 'bold ' + (c.width * 0.1) + 'px Arial';
  x.textAlign = 'center';
  x.fillText('halo ' + t.toFixed(1) + 's', c.width / 2, c.height / 2);
}
</script>
</body></html>
```

Tiga contoh bawaan di app: **Jedag Beat** (teks memantul + zoom beat),
**Partikel Bintang**, dan **Lirikcode Typing**.

## Cara kerja render

1. Preview: WKWebView menjalankan kode dengan `requestAnimationFrame`,
   `renderFrame` dipanggil dengan `t` berjalan dan looping sesuai durasi.
2. Render: WKWebView offscreen; untuk tiap frame app mengevaluasi
   script capture yang dibangun Rust (`c2v_capture_js`), yang memanggil
   `renderFrame(t, frame, fps)` lalu mengambil
   `canvas.toDataURL('image/png')` pada resolusi penuh.
3. PNG didecode dan ditulis ke MP4 H.264 lewat `AVAssetWriter`
   (bitrate dari Rust `c2v_bitrate`: ±12 Mbps di 1080×1920@30,
   diskalakan menurut piksel + fps, clamp 2–20 Mbps).
4. Hasil bisa diputar di app, disimpan ke Foto, atau dibagikan.

Pengaturan: durasi 1–60 detik, fps 24/30/60, resolusi 1080×1920 /
720×1280 / 1080×1080 / 1920×1080. Ada progress bar + tombol batal.

Catatan kecepatan: tiap frame melewati PNG base64, jadi render 1080×1920
30 fps memang tidak instan — itu harga deterministik. Turunkan ke
720×1280 kalau mau cepat buat draft.

## Build

Proyek Xcode dibuat dengan XcodeGen dari `project.yml`
(file `.xcodeproj` tidak disimpan di repo).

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

CI: `codemagic.yaml` workflow `code2video-unsigned-ipa`
(Mac mini M2, Xcode latest) memasang rustup bila perlu, build core Rust
untuk `aarch64-apple-ios`, lalu menghasilkan `Code2Video-unsigned.ipa`
unsigned untuk AltStore/SideStore. Build memakai `SYMROOT=$PWD/build`
(bukan `-derivedDataPath`, yang di Xcode 27 error tanpa `-scheme`).

## Struktur

```
project.yml                  definisi proyek XcodeGen (+ link Rust core)
codemagic.yaml               workflow build IPA unsigned
rust/
  Cargo.toml                 crate code2video-core (staticlib, no deps)
  src/lib.rs                 core Rust + FFI + unit test
  include/code2video.h       antarmuka C untuk Swift
  examples/*.html            3 contoh bawaan (jedag/partikel/lirikcode)
Code2Video/
  Code2VideoApp.swift        entry point
  ContentView.swift          editor, preview, pengaturan, hasil
  Renderer.swift             shell render: WebView + AVAssetWriter,
                             rencana/script dari Rust
  Examples.swift             wrapper Swift ke contoh dari Rust
  Vendor/three-vendor.js     three 0.169.0 + 3 examples (resource app)
  Code2Video-Bridging-Header.h  jembatan Swift <-> code2video.h
```


## Mode Proyek ZIP (Remotion)

Pindahkan file `.zip` proyek Remotion ke folder Code2Video (Files >
On My iPhone > Code2Video); app mendeteksinya otomatis. Proyek canvas
2D (seperti `sumur-belakang-part1-fix.zip`) dan three.js/WebGL
(seperti `toko-penukar-ingatan-v2.zip`: `@react-three/fiber`,
`@remotion/three`, `@remotion/media-utils`) sama-sama didukung. App membaca config komposisi (id, resolusi, fps,
jumlah frame), preview bisa di-scrub per frame, lalu render
deterministik frame demi frame jadi MP4 H.264 + audio AAC dari
`public/*.mp3` (dipotong sepanjang durasi video; audio lebih pendek
berakhir lebih dulu tanpa padding). Hasil bisa disimpan ke Foto /
dibagikan.

Cara kerja: Swift mengekstrak ZIP (entry stored disalin, deflate
di-inflate pakai Compression framework — `COMPRESSION_ZLIB` di
`compression_decode_buffer` menerima stream DEFLATE mentah format ZIP),
mengirim manifest teks sumber ke Rust, Rust membundle jadi satu JS
dengan shim Remotion/React minimal (`useCurrentFrame`, `useVideoConfig`,
`AbsoluteFill`, `Audio`, `Sequence`, `interpolate`, `spring`, `Easing`,
hooks dasar; live binding `export let` dipertahankan) plus shim R3F
minimal (`ThreeCanvas`/`Canvas`, `useThree`, `useFrame`, elemen three
seperti `<mesh>`/`<directionalLight>`/geometri/material), WKWebView
menjalankannya, tiap frame di-composite (canvas WebGL/2D + overlay DOM
judul/subtitle/vignette) lalu diambil via `__capture(frame)` ->
JPEG kualitas 0.92 (PNG 1080x1920 ber-noise terlalu besar untuk
transfer WKWebView). Proyek three ditandai `/*c2v-three*/` di awal
bundle; Swift memuat `Code2Video/Vendor/three-vendor.js` (three
0.169.0 + RoomEnvironment/RoundedBoxGeometry/Reflector, regenerasi:
`node tools/vendor-three.mjs`) sebelum bundle.

### Batasan jujur

- **three.js didukung** lewat vendor 0.169.0 di app. Modul
  `three/examples/...` yang dibundle hanya RoomEnvironment,
  RoundedBoxGeometry, Reflector; examples lain error jelas.
  `@react-three/drei`, `@remotion/skia/lottie/gif` belum didukung.
- `@remotion/media-utils` di-stub: `visualizeAudio` mengembalikan nol
  (audio tidak dianalisis di HP), jadi animasi berbasis volume audio
  (mis. gerak mulut Toko) diam; audio tetap di-mux ke MP4.
- Overlay DOM di-composite manual untuk subset style umum
  (background solid/gradient, teks absolut, font/color/textAlign/
  textShadow/opacity). Layout DOM rumit (flex/grid kompleks) bisa
  meleset dari browser.
- Paket npm lain di luar `remotion`/`react`/`react-dom`/`three`/
  `@react-three/fiber`/`@remotion/three`/`@remotion/media-utils` dan
  modul lokal ditolak dengan pesan jelas.
- Aset eksternal (gambar/font dari internet atau `staticFile` selain
  audio) tidak dimuat; font sistem saja (Georgia, sans-serif, dst).
  Gambar cross-origin akan membuat canvas tainted.
- Render panjang itu lambat: proyek 108,5 detik = 3255 frame
  1080x1920 satu per satu di HP, perkiraan kasar puluhan menit.
  Proyek three (1968 frame, shadow 2048 + Reflector) juga berat.
  Ada progress + tombol batal; memori dijaga per frame
  (autoreleasepool), tapi layar jangan dikunci selama render.
- TS yang didukung yang ringan (anotasi umum, `type`/`interface`,
  `as`, generik panggilan, JSX elemen/atribut/children/fragment/spread).
  Sintaks TS eksotis bisa gagal bundle — pesan errornya ditampilkan.

### Tes lokal bundler

```bash
cargo test --manifest-path rust/Cargo.toml
node tools/test-bundle.mjs /path/ke/folder-proyek-hasil-unzip
NODE_PATH=/path/ke/node_modules node tools/test-three.mjs \
  /path/ke/folder-proyek 0,900,1900 /tmp/c2v-frames
```

Harness Node membundle proyek asli pakai Rust CLI yang sama
(`rust/examples/bundle_cli.rs`), mengevaluasi hasilnya dengan stub
DOM/canvas pencatat, dan merender frame 0/900/3000/terakhir untuk
memastikan config + draw call benar. `test-three.mjs` menjalankan
bundle di Chromium headless asli (WebGL SwiftShader) dengan shell yang
sama seperti di HP, menyimpan JPEG frame, dan memeriksa statistik
pikselnya (butuh paket npm `playwright-core` + binary Chromium).
