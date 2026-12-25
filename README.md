# Code2Video

App iOS buat xel: tulis/tempel kode HTML + JavaScript, render frame-by-frame
jadi MP4 langsung di iPhone (default 1080×1920, 30 fps), simpan ke Foto
atau bagikan lewat share sheet.

- Bundle ID: `com.xel.code2video`
- Target: iOS 17.0 (iPhone 12 / iOS 17.5.1 aman)
- Bahasa: **Rust** untuk core logic, SwiftUI untuk shell UI
- v1: **tanpa audio** — tambahkan musik/suara di editor lain setelah render.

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
  Code2Video-Bridging-Header.h  jembatan Swift <-> code2video.h
```
