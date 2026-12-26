import Foundation
import WebKit
import AVFoundation
import UIKit
import CoreVideo
import Metal
import CoreImage
import ImageIO

enum RenderError: LocalizedError {
    case noCanvas
    case noRenderFrame
    case jsError(String)
    case badFrame
    case writerFailed(String)
    case cancelled

    var errorDescription: String? {
        switch self {
        case .noCanvas:
            return "Kode tidak punya <canvas id=\"c\">. Tambahkan canvas itu di HTML kamu."
        case .noRenderFrame:
            return "Fungsi renderFrame(t, frame, fps) tidak ditemukan. Kode harus mendefinisikan fungsi itu."
        case .jsError(let message):
            return "Error JavaScript: \(message)"
        case .badFrame:
            return "Frame gagal dibaca dari canvas."
        case .writerFailed(let message):
            return "Gagal menulis video: \(message)"
        case .cancelled:
            return "Render dibatalkan."
        }
    }
}

// MARK: - Helper bersama: timeout/batal, policy web, file tmp, watchdog

/// Resume continuation tepat sekali dari banyak penantang (hasil JS,
/// timeout, batal); penantang lain diabaikan. evaluateJavaScript /
/// loadHTMLString tidak bisa dibatalkan, jadi yang kalah ditinggal
/// (webview di-stopLoading + dibuang pemanggil), bukan ditunggu.
final class OnceResumer<T>: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<T, Error>?

    init(_ continuation: CheckedContinuation<T, Error>) {
        self.continuation = continuation
    }

    var isDone: Bool {
        lock.lock(); defer { lock.unlock() }
        return continuation == nil
    }

    func resume(returning value: T) { take()?.resume(returning: value) }
    func resume(throwing error: Error) { take()?.resume(throwing: error) }

    private func take() -> CheckedContinuation<T, Error>? {
        lock.lock(); defer { lock.unlock() }
        let c = continuation
        continuation = nil
        return c
    }
}

/// Polling abort/timeout untuk race di bawah; berhenti sendiri begitu
/// penantang lain menang (isDone), jadi tidak ada stopLoading nyasar
/// setelah operasi selesai.
@MainActor
private func c2vWatchdog<T>(_ once: OnceResumer<T>, timeout: TimeInterval,
                            timeoutError: @escaping @MainActor () -> Error,
                            abort: @escaping @MainActor () -> Error?,
                            onAbort: @escaping @MainActor () -> Void = {}) {
    Task { @MainActor in
        let deadline = Date().addingTimeInterval(timeout)
        while !once.isDone {
            if let error = abort() {
                onAbort()
                once.resume(throwing: error)
                return
            }
            if Date() >= deadline {
                onAbort()
                once.resume(throwing: timeoutError())
                return
            }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
    }
}

/// evaluateJavaScript dengan timeout + batal. `abort` mengembalikan
/// error yang harus dilempar (batal / proses web mati), nil = lanjut.
@MainActor
func c2vEvaluateJS(_ wv: WKWebView, _ js: String, timeout: TimeInterval,
                   label: String,
                   abort: @escaping @MainActor () -> Error? = { nil }) async throws -> Any? {
    if let error = abort() { throw error }
    return try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Any?, Error>) in
        let once = OnceResumer(cont)
        Task { @MainActor in
            do {
                once.resume(returning: try await wv.evaluateJavaScript(js))
            } catch {
                once.resume(throwing: error)
            }
        }
        c2vWatchdog(once, timeout: timeout,
                    timeoutError: {
                        RenderError.jsError(
                            "\(label) tidak selesai dalam \(Int(timeout)) detik (JS macet / loop tak berujung?)")
                    },
                    abort: abort,
                    onAbort: { wv.stopLoading() })
    }
}

/// Muat HTML dengan timeout + batal. Mengembalikan delegate yang WAJIB
/// disimpan pemanggil selama webview hidup: delegate itu yang memblokir
/// navigasi keluar dan menerima webContentProcessDidTerminate
/// (navigationDelegate WKWebView bersifat weak).
@MainActor
func c2vLoadHTML(_ html: String, in wv: WKWebView, timeout: TimeInterval = 60,
                 abort: @escaping @MainActor () -> Error? = { nil },
                 onTerminate: @escaping @MainActor () -> Void = {}) async throws -> LoadDelegate {
    if let error = abort() { throw error }
    let delegate = LoadDelegate()
    delegate.onTerminate = onTerminate
    wv.navigationDelegate = delegate
    try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
        let once = OnceResumer(cont)
        delegate.completion = { result in
            switch result {
            case .success: once.resume(returning: ())
            case .failure(let error): once.resume(throwing: error)
            }
        }
        c2vWatchdog(once, timeout: timeout,
                    timeoutError: {
                        RenderError.jsError(
                            "halaman tidak selesai dimuat dalam \(Int(timeout)) detik (bundle terlalu besar / JS macet?)")
                    },
                    abort: abort,
                    onAbort: { wv.stopLoading() })
        wv.loadHTMLString(html, baseURL: nil)
    }
    return delegate
}

/// Navigasi yang diizinkan: halaman internal loadHTMLString
/// (about:blank / about:srcdoc) dan subframe data:/blob: buatan halaman
/// sendiri. Semua skema lain (http/https/file/tel/skema app lain) dan
/// navigasi main-frame keluar diblokir.
func c2vNavigationAllowed(_ action: WKNavigationAction) -> Bool {
    let scheme = action.request.url?.scheme?.lowercased()
    if scheme == nil || scheme == "about" { return true }
    let isMainFrame = action.targetFrame?.isMainFrame ?? true
    if !isMainFrame && (scheme == "data" || scheme == "blob") { return true }
    return false
}

/// Konfigurasi webview aman: data store non-persistent (tidak ada
/// cookie/cache/localStorage yang tertinggal antar-proyek) + content
/// rule list yang memblokir semua request jaringan remote
/// (http/https/ws/wss/ftp, termasuk subresource img/script/fetch yang
/// tidak lewat decidePolicyFor). Aset proyek memang tertanam sebagai
/// data URI, jadi render tidak butuh jaringan.
@MainActor
final class C2VWebPolicy {
    static let shared = C2VWebPolicy()
    private var cachedRuleList: WKContentRuleList?
    private var compileTask: Task<WKContentRuleList?, Never>?

    private init() {}

    func secureConfiguration() async -> WKWebViewConfiguration {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        if let ruleList = await ruleList() {
            config.userContentController.add(ruleList)
        }
        return config
    }

    func ruleList() async -> WKContentRuleList? {
        if let cachedRuleList { return cachedRuleList }
        if let compileTask { return await compileTask.value }
        let task = Task { @MainActor () -> WKContentRuleList? in
            let rules = """
            [{"trigger":{"url-filter":"^(https?|wss?|ftp)://.*"},\
            "action":{"type":"block"}}]
            """
            // Gagal compile = tetap jalan dengan decidePolicyFor saja,
            // render tidak digagalkan karenanya.
            guard let store = WKContentRuleListStore.default() else { return nil }
            return await withCheckedContinuation { continuation in
                store.compileContentRuleList(
                    forIdentifier: "c2v-block-remote",
                    encodedContentRuleList: rules) { list, _ in
                    continuation.resume(returning: list)
                }
            }
        }
        compileTask = task
        let list = await task.value
        cachedRuleList = list
        compileTask = nil
        return list
    }
}

/// Nama file tmp yang aman + unik: stem disanitasi (tanpa "/" ":" ".."
/// yang bikin path nyasar / writer gagal), akhiran UUID pendek supaya
/// dua render di detik yang sama tidak saling menimpa.
func c2vTmpURL(stem: String, ext: String) -> URL {
    let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_"))
    var clean = String(stem.unicodeScalars.map { allowed.contains($0) ? Character($0) : "-" })
    while clean.contains("--") {
        clean = clean.replacingOccurrences(of: "--", with: "-")
    }
    clean = clean.trimmingCharacters(in: CharacterSet(charactersIn: "-_."))
    if clean.count > 40 {
        clean = String(clean.prefix(40))
            .trimmingCharacters(in: CharacterSet(charactersIn: "-_"))
    }
    if clean.isEmpty { clean = "proyek" }
    let cleanExt = String(ext.unicodeScalars.filter { CharacterSet.alphanumerics.contains($0) })
    let unique = UUID().uuidString.prefix(8).lowercased()
    return FileManager.default.temporaryDirectory
        .appendingPathComponent("code2video-\(clean)-\(unique).\(cleanExt.isEmpty ? "mp4" : cleanExt)")
}

/// Bersihkan file tmp hasil render/audio/mix lama (>24 jam) di
/// background; hasil render yang masih mungkin dibagikan tidak disentuh.
func c2vCleanupOldTmpFiles(maxAge: TimeInterval = 24 * 3600) {
    Task.detached(priority: .background) {
        let fm = FileManager.default
        guard let items = try? fm.contentsOfDirectory(
            at: fm.temporaryDirectory,
            includingPropertiesForKeys: [.contentModificationDateKey]) else { return }
        let cutoff = Date().addingTimeInterval(-maxAge)
        for url in items {
            let name = url.lastPathComponent
            guard name.hasPrefix("code2video-") || name.hasPrefix("c2v-") else { continue }
            let modified = (try? url.resourceValues(
                forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            if modified < cutoff {
                try? fm.removeItem(at: url)
            }
        }
    }
}

/// Tunggu writer siap append dengan watchdog 10 detik + batal.
/// Dipakai semua titik append (termasuk frame terakhir) supaya tidak
/// ada loop tunggu tanpa batas.
@MainActor
func c2vWaitWriterReady(input: AVAssetWriterInput, writer: AVAssetWriter, frame: Int,
                        abort: @escaping @MainActor () -> Error?) async throws {
    let start = Date()
    while !input.isReadyForMoreMediaData {
        if let error = abort() { throw error }
        if writer.status == .failed || writer.status == .cancelled {
            throw RenderError.writerFailed(
                writer.error?.localizedDescription ?? "writer berhenti di frame \(frame)")
        }
        if Date().timeIntervalSince(start) > 10 {
            throw RenderError.writerFailed(
                "writer macet >10 detik di frame \(frame) (status \(writer.status.rawValue): \(writer.error?.localizedDescription ?? "-"))")
        }
        try? await Task.sleep(nanoseconds: 5_000_000)
    }
}

/// Tunggu konversi frame background dengan timeout + batal; konversi
/// yang macet (mis. Metal waitUntilCompleted) ditinggal, bukan
/// menggantung render selamanya.
@MainActor
func c2vAwaitFrame(_ task: Task<Result<CVPixelBuffer, FrameConvertError>, Never>,
                   frame: Int,
                   abort: @escaping @MainActor () -> Error?) async throws -> CVPixelBuffer {
    try await withCheckedThrowingContinuation { (cont: CheckedContinuation<CVPixelBuffer, Error>) in
        let once = OnceResumer(cont)
        Task {
            switch await task.value {
            case .success(let buffer): once.resume(returning: buffer)
            case .failure(let error):
                once.resume(throwing: RenderError.writerFailed(
                    "frame \(frame) gagal dibaca: \(error.message)"))
            }
        }
        c2vWatchdog(once, timeout: 30,
                    timeoutError: {
                        RenderError.writerFailed("konversi frame \(frame) macet >30 detik")
                    },
                    abort: abort)
    }
}

/// finishWriting dengan timeout + batal; writer yang macet di tahap
/// akhir dibatalkan dan dilaporkan, bukan spinner selamanya.
@MainActor
func c2vFinishWriting(_ writer: AVAssetWriter, timeout: TimeInterval = 60,
                      abort: @escaping @MainActor () -> Error?) async throws {
    try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
        let once = OnceResumer(cont)
        Task { @MainActor in
            await writer.finishWriting()
            once.resume(returning: ())
        }
        c2vWatchdog(once, timeout: timeout,
                    timeoutError: {
                        RenderError.writerFailed(
                            "finishWriting macet >\(Int(timeout)) detik")
                    },
                    abort: abort,
                    onAbort: { writer.cancelWriting() })
    }
    guard writer.status == .completed else {
        throw RenderError.writerFailed(
            writer.error?.localizedDescription ?? "finishWriting gagal")
    }
}

/// Validasi dimensi/fps bersama (mode kode + config proyek): nilai
/// negatif/nol/raksasa/ganjil jadi error jelas, bukan crash UInt32()
/// atau writer H.264 yang gagal misterius. Batas mengikuti core Rust
/// (sisi 16..4096, fps 1..120) + sisi genap syarat H.264 + cap total
/// piksel supaya satu frame tidak menghabiskan memori.
func c2vValidateDimensions(width: Int, height: Int, fps: Int) throws {
    guard (16...4096).contains(width) else {
        throw RenderError.writerFailed(
            "config tidak valid: width \(width) harus antara 16 dan 4096")
    }
    guard (16...4096).contains(height) else {
        throw RenderError.writerFailed(
            "config tidak valid: height \(height) harus antara 16 dan 4096")
    }
    guard width % 2 == 0, height % 2 == 0 else {
        throw RenderError.writerFailed(
            "config tidak valid: width/height harus genap untuk H.264 (dapat \(width)×\(height)); ubah ukuran komposisi jadi genap")
    }
    guard width * height <= 3840 * 2160 else {
        throw RenderError.writerFailed(
            "config tidak valid: resolusi \(width)×\(height) terlalu besar (maks setara 3840×2160)")
    }
    guard (1...120).contains(fps) else {
        throw RenderError.writerFailed(
            "config tidak valid: fps \(fps) harus antara 1 dan 120")
    }
}

@MainActor
final class RenderEngine: ObservableObject {
    @Published var isRendering = false
    @Published var progress: Double = 0
    @Published var statusText: String = ""

    private var cancelRequested = false
    private var webProcessTerminated = false
    private var webView: WKWebView?
    private var navDelegate: LoadDelegate?

    func cancel() {
        cancelRequested = true
    }

    /// Error abort yang sedang berlaku (proses web mati / batal), nil
    /// bila render boleh lanjut. Dipolling watchdog eval/load/writer.
    private func abortError() -> Error? {
        if webProcessTerminated {
            return RenderError.jsError(
                "proses web WKWebView berhenti (memori penuh?); coba lagi atau turunkan resolusi")
        }
        if cancelRequested { return RenderError.cancelled }
        return nil
    }

    /// Render HTML deterministik jadi MP4 H.264. Mengembalikan URL file hasil.
    func render(html: String, width: Int, height: Int, fps: Int, duration: Double) async throws -> URL {
        // Guard render ganda: panggilan kedua ditolak jelas, tidak
        // menimpa state/continuation render yang sedang jalan.
        guard !isRendering else {
            throw RenderError.writerFailed("render lain masih berjalan")
        }
        // Validasi SEBELUM konversi UInt32 (nilai negatif = crash trap).
        try c2vValidateDimensions(width: width, height: height, fps: fps)
        guard duration.isFinite, duration > 0, duration <= 600 else {
            throw RenderError.writerFailed(
                "config tidak valid: durasi \(duration) detik harus antara 0 dan 600")
        }
        isRendering = true
        cancelRequested = false
        webProcessTerminated = false
        progress = 0
        statusText = "Menyiapkan canvas…"
        // Layar jangan tidur di tengah render panjang.
        UIApplication.shared.isIdleTimerDisabled = true
        c2vCleanupOldTmpFiles()
        defer {
            isRendering = false
            UIApplication.shared.isIdleTimerDisabled = false
            webView = nil
            navDelegate = nil
        }
        let abort: @MainActor () -> Error? = { [weak self] in self?.abortError() }

        // Rencana render dihitung core Rust (validasi + jumlah frame).
        let valid = c2v_validate(UInt32(width), UInt32(height), UInt32(fps), duration)
        guard valid == C2V_OK else {
            throw RenderError.writerFailed("parameter render tidak valid (kode \(valid))")
        }
        let totalFrames = Int(c2v_frame_count(duration, UInt32(fps)))
        guard totalFrames >= 1 else {
            throw RenderError.writerFailed("config tidak valid: jumlah frame 0")
        }

        // WebView offscreen; ukuran CSS kecil saja, canvas internal tetap resolusi penuh.
        let scale = 360.0 / Double(width)
        let frame = CGRect(x: 0, y: 0,
                           width: 360,
                           height: max(120, Double(height) * scale))
        let config = await C2VWebPolicy.shared.secureConfiguration()
        let wv = WKWebView(frame: frame, configuration: config)
        wv.isOpaque = true
        wv.backgroundColor = .black
        wv.scrollView.isScrollEnabled = false
        webView = wv

        navDelegate = try await c2vLoadHTML(html, in: wv, abort: abort,
                                            onTerminate: { [weak self] in
                                                self?.webProcessTerminated = true
                                            })

        // File output sementara: nama unik, tidak menimpa render lain.
        let outURL = c2vTmpURL(stem: "kode", ext: "mp4")

        let writer: AVAssetWriter
        do {
            writer = try AVAssetWriter(outputURL: outURL, fileType: .mp4)
        } catch {
            throw RenderError.writerFailed(error.localizedDescription)
        }

        // Bitrate dari core Rust: ~12 Mbps di 1080x1920@30, diskalakan
        // menurut piksel + fps, clamp 2..20 Mbps.
        let bitrate = Int(c2v_bitrate(UInt32(width), UInt32(height), UInt32(fps)))
        let videoSettings: [String: Any] = [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: width,
            AVVideoHeightKey: height,
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: bitrate,
                AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel
            ]
        ]
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: videoSettings)
        input.expectsMediaDataInRealTime = false
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(
            assetWriterInput: input,
            sourcePixelBufferAttributes: [
                kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
                kCVPixelBufferWidthKey as String: width,
                kCVPixelBufferHeightKey as String: height,
                // Buffer pool harus Metal-compatible supaya CIContext
                // (Metal) bisa render langsung ke buffer writer.
                kCVPixelBufferMetalCompatibilityKey as String: true,
                kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
            ]
        )
        guard writer.canAdd(input) else {
            throw RenderError.writerFailed("input video tidak bisa ditambahkan")
        }
        writer.add(input)
        guard writer.startWriting() else {
            throw RenderError.writerFailed(writer.error?.localizedDescription ?? "startWriting gagal")
        }
        writer.startSession(atSourceTime: .zero)

        statusText = "Render frame 0/\(totalFrames)…"
        var pending: (Int, Task<Result<CVPixelBuffer, FrameConvertError>, Never>)?

        // Semua kegagalan di loop (batal/timeout/writer) membersihkan
        // writer + file separuh jadi di satu tempat.
        do {
            for i in 0..<totalFrames {
                if let error = abortError() { throw error }
                // Script capture dibangun core Rust; pointer-nya hanya valid
                // sampai panggilan berikutnya, jadi langsung disalin ke String.
                let t = c2v_frame_time(UInt32(i), UInt32(fps))
                let js = String(cString: c2v_capture_js(
                    UInt32(width), UInt32(height), t, UInt32(i), UInt32(fps)
                ))
                let result: Any?
                do {
                    result = try await c2vEvaluateJS(
                        wv, js, timeout: 30, label: "capture frame \(i)", abort: abort)
                } catch let error as RenderError {
                    throw error
                } catch {
                    throw RenderError.jsError(error.localizedDescription)
                }
                guard let dataURL = result as? String else {
                    throw RenderError.badFrame
                }
                if dataURL == "ERR:no-canvas" {
                    throw RenderError.noCanvas
                }
                if dataURL == "ERR:no-renderFrame" {
                    throw RenderError.noRenderFrame
                }
                if dataURL.hasPrefix("ERR:js:") {
                    throw RenderError.jsError(String(dataURL.dropFirst(7)))
                }
                guard let comma = dataURL.firstIndex(of: ","),
                      let pngData = Data(base64Encoded: String(dataURL[dataURL.index(after: comma)...]))
                else {
                    throw RenderError.badFrame
                }
                // Pipeline: konversi frame ini jalan di background
                // (Hybrid: genap Metal, ganjil CPU, paralel antar-frame),
                // frame sebelumnya di-append sekarang — urutan dijaga.
                let frameIndex = i
                let pool = adaptor.pixelBufferPool
                let conversion = Task.detached(priority: .userInitiated) {
                    MetalFrameConverter.shared.pixelBuffer(
                        fromImageData: pngData, width: width, height: height,
                        pool: pool, frameIndex: frameIndex)
                }
                if let pending {
                    try await c2vWaitWriterReady(input: input, writer: writer,
                                                 frame: pending.0, abort: abort)
                    let buffer = try await c2vAwaitFrame(pending.1, frame: pending.0,
                                                         abort: abort)
                    let time = CMTime(value: CMTimeValue(pending.0), timescale: CMTimeScale(fps))
                    if !adaptor.append(buffer, withPresentationTime: time) {
                        throw RenderError.writerFailed(writer.error?.localizedDescription ?? "append frame gagal")
                    }
                }
                pending = (frameIndex, conversion)

                progress = Double(i + 1) / Double(totalFrames)
                if i % 5 == 0 || i == totalFrames - 1 {
                    statusText = "Render frame \(i + 1)/\(totalFrames)…"
                }
            }

            // Frame terakhir: watchdog + batal yang sama, bukan loop
            // tunggu tanpa batas.
            if let pending {
                try await c2vWaitWriterReady(input: input, writer: writer,
                                             frame: pending.0, abort: abort)
                let buffer = try await c2vAwaitFrame(pending.1, frame: pending.0,
                                                     abort: abort)
                let time = CMTime(value: CMTimeValue(pending.0), timescale: CMTimeScale(fps))
                if !adaptor.append(buffer, withPresentationTime: time) {
                    throw RenderError.writerFailed(writer.error?.localizedDescription ?? "append frame gagal")
                }
            }
            statusText = "Menyelesaikan file…"
            input.markAsFinished()
            try await c2vFinishWriting(writer, abort: abort)
        } catch {
            writer.cancelWriting()
            try? FileManager.default.removeItem(at: outURL)
            throw error
        }
        progress = 1
        statusText = "Selesai"
        return outURL
    }

    /// Jalur CPU lama, dipertahankan sebagai fallback bila Metal
    /// tidak tersedia / render Metal gagal.
    nonisolated internal static func cpuPixelBuffer(from cgImage: CGImage, width: Int, height: Int, pool: CVPixelBufferPool?) -> CVPixelBuffer? {
        var buffer: CVPixelBuffer?
        if let pool = pool {
            let status = CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer)
            if status != kCVReturnSuccess { buffer = nil }
        }
        if buffer == nil {
            let attrs: [String: Any] = [
                kCVPixelBufferCGImageCompatibilityKey as String: true,
                kCVPixelBufferCGBitmapContextCompatibilityKey as String: true
            ]
            let status = CVPixelBufferCreate(
                kCFAllocatorDefault, width, height,
                kCVPixelFormatType_32BGRA, attrs as CFDictionary, &buffer
            )
            if status != kCVReturnSuccess { return nil }
        }
        guard let pixelBuffer = buffer else { return nil }
        // Buffer pool bisa berisi sisa frame sebelumnya; dimensi harus
        // persis target, kalau tidak konteks menggambar di luar buffer.
        guard CVPixelBufferGetWidth(pixelBuffer) == width,
              CVPixelBufferGetHeight(pixelBuffer) == height else { return nil }

        CVPixelBufferLockBaseAddress(pixelBuffer, [])
        defer { CVPixelBufferUnlockBaseAddress(pixelBuffer, []) }
        guard let base = CVPixelBufferGetBaseAddress(pixelBuffer) else { return nil }
        let bytesPerRow = CVPixelBufferGetBytesPerRow(pixelBuffer)
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let context = CGContext(
            data: base,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: bytesPerRow,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue
        ) else { return nil }

        // Bersihkan buffer dulu: piksel transparan frame ini tidak
        // boleh menampilkan sisa frame sebelumnya dari pool (ghost
        // alpha). Latar hitam = latar webview.
        let rect = CGRect(x: 0, y: 0, width: width, height: height)
        context.clear(rect)
        context.setFillColor(CGColor(red: 0, green: 0, blue: 0, alpha: 1))
        context.fill(rect)

        // Tanpa flip: CGImage digambar tegak di koordinat konteks
        // (origin bawah-kiri), dan baris memori 0 buffer = atas konteks,
        // jadi baris 0 = atas gambar — persis yang H.264 harapkan.
        // Flip translate/scale -1 di sini bikin video terbalik vertikal.
        context.draw(cgImage, in: rect)
        return pixelBuffer
    }
}

/// Kegagalan konversi frame capture, dengan pesan yang bisa ditindak.
enum FrameConvertError: Error {
    case decodeFailed
    case dimensionMismatch(gotWidth: Int, gotHeight: Int, wantWidth: Int, wantHeight: Int)
    case bufferFailed

    var message: String {
        switch self {
        case .decodeFailed:
            return "data gambar capture tidak bisa di-decode"
        case .dimensionMismatch(let gotW, let gotH, let wantW, let wantH):
            return "dimensi frame capture \(gotW)×\(gotH) tidak sama dengan config \(wantW)×\(wantH); canvas komposisi harus persis ukuran config"
        case .bufferFailed:
            return "pixel buffer tidak bisa dibuat"
        }
    }
}

/// Konversi frame capture (JPEG/PNG dataURL dari WKWebView) ke
/// CVPixelBuffer BGRA untuk AVAssetWriter, di GPU lewat Metal.
///
/// Jalur utama: CIImage(data:) -> CIContext(mtlDevice:) render
/// langsung ke pixel buffer pool writer yang Metal-compatible
/// (IOSurface). Decode + konversi warna dikerjakan GPU, bukan
/// CGContext CPU seperti sebelumnya. Dimensi capture wajib persis
/// config — mismatch dilaporkan, tidak diam-diam di-stretch.
///
/// Fallback: bila MTLDevice tidak ada atau render Metal gagal,
/// pakai jalur CPU lama (UIImage + CGContext) supaya render tetap
/// jalan di perangkat/simulator tanpa Metal.
///
/// Orientasi: CIImage dari data gambar tegak di koordinat CI
/// (origin bawah-kiri) dan CIContext.render ke CVPixelBuffer
/// memetakan extent ke buffer dengan baris 0 = atas gambar —
/// sama seperti jalur CPU lama, tanpa flip (flip = video terbalik,
/// pelajaran 0.0.8).
final class MetalFrameConverter {
    static let shared = MetalFrameConverter()

    /// Pilihan mesin dari Setting: metal / cpu / hybrid.
    /// Hybrid: frame genap Metal, ganjil CPU, konversi dua frame
    /// berurutan jalan paralel (pipeline), append tetap urut.
    /// UNSTABLE: beban ganda bisa bikin panas/stutter di render panjang.
    var mode: String = "metal"

    private let device: MTLDevice?
    private let commandQueue: MTLCommandQueue?
    private let ciContext: CIContext?
    private var textureCache: CVMetalTextureCache?
    private let colorSpace = CGColorSpaceCreateDeviceRGB()

    /// true bila pipeline Metal siap dipakai.
    var isMetalAvailable: Bool { ciContext != nil && textureCache != nil }

    private init() {
        let dev = MTLCreateSystemDefaultDevice()
        device = dev
        commandQueue = dev?.makeCommandQueue()
        if let dev {
            ciContext = CIContext(mtlDevice: dev, options: [
                .cacheIntermediates: false,
                .workingColorSpace: CGColorSpaceCreateDeviceRGB(),
            ])
            var cache: CVMetalTextureCache?
            if CVMetalTextureCacheCreate(kCFAllocatorDefault, nil, dev, nil, &cache) == kCVReturnSuccess {
                textureCache = cache
            }
        } else {
            ciContext = nil
        }
    }

    /// Buffer kosong dari pool writer, atau buat baru Metal-compatible
    /// bila pool tidak ada/gagal.
    private func makeBuffer(width: Int, height: Int, pool: CVPixelBufferPool?) -> CVPixelBuffer? {
        var buffer: CVPixelBuffer?
        if let pool,
           CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer) == kCVReturnSuccess,
           let buffer,
           CVPixelBufferGetWidth(buffer) == width,
           CVPixelBufferGetHeight(buffer) == height {
            return buffer
        }
        let attrs: [String: Any] = [
            kCVPixelBufferMetalCompatibilityKey as String: true,
            kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
            kCVPixelBufferCGImageCompatibilityKey as String: true,
            kCVPixelBufferCGBitmapContextCompatibilityKey as String: true,
        ]
        let status = CVPixelBufferCreate(
            kCFAllocatorDefault, width, height,
            kCVPixelFormatType_32BGRA, attrs as CFDictionary, &buffer)
        return status == kCVReturnSuccess ? buffer : nil
    }

    /// Frame capture -> pixel buffer siap append.
    func pixelBuffer(fromImageData data: Data, width: Int, height: Int,
                     pool: CVPixelBufferPool?, frameIndex: Int = 0)
        -> Result<CVPixelBuffer, FrameConvertError> {
        // Validasi dimensi dari header gambar sebelum jalur mana pun:
        // capture yang ukurannya beda dari config adalah bug proyek
        // (canvas salah ukuran), bukan untuk di-stretch diam-diam.
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let gotWidth = (props[kCGImagePropertyPixelWidth] as? NSNumber)?.intValue,
              let gotHeight = (props[kCGImagePropertyPixelHeight] as? NSNumber)?.intValue
        else { return .failure(.decodeFailed) }
        guard gotWidth == width, gotHeight == height else {
            return .failure(.dimensionMismatch(gotWidth: gotWidth, gotHeight: gotHeight,
                                               wantWidth: width, wantHeight: height))
        }

        let useMetal = mode == "metal" || (mode == "hybrid" && frameIndex % 2 == 0)
        if useMetal, let ciContext, let commandQueue,
           let image = CIImage(data: data),
           image.extent.width > 0, image.extent.height > 0,
           let buffer = makeBuffer(width: width, height: height, pool: pool) {
            // Komposit di atas hitam pekat: piksel transparan jadi
            // hitam (latar webview), bukan sisa isi buffer pool.
            let bounds = CGRect(x: 0, y: 0, width: width, height: height)
            let composited = image.composited(
                over: CIImage(color: CIColor(red: 0, green: 0, blue: 0, alpha: 1))
                    .cropped(to: bounds))
            // Render GPU ke buffer writer. Command buffer eksplisit
            // supaya selesai (waitUntilCompleted) sebelum append —
            // adaptor tidak boleh menerima buffer yang masih ditulis GPU.
            if let commandBuffer = commandQueue.makeCommandBuffer() {
                ciContext.render(composited, to: buffer,
                                 bounds: bounds,
                                 colorSpace: colorSpace)
                commandBuffer.commit()
                commandBuffer.waitUntilCompleted()
                if commandBuffer.error == nil {
                    return .success(buffer)
                }
            }
            // Metal gagal di tengah: jatuh ke CPU di bawah.
        }
        // Fallback CPU (perilaku lama persis + clear buffer).
        guard let uiImage = UIImage(data: data), let cg = uiImage.cgImage else {
            return .failure(.decodeFailed)
        }
        guard let buffer = RenderEngine.cpuPixelBuffer(
            from: cg, width: width, height: height, pool: pool) else {
            return .failure(.bufferFailed)
        }
        return .success(buffer)
    }
}

/// Delegate navigasi webview render/preview: selesaikan load sekali,
/// blokir navigasi keluar, dan laporkan proses web yang mati supaya
/// render gagal jelas alih-alih menggantung di evaluateJavaScript.
internal final class LoadDelegate: NSObject, WKNavigationDelegate {
    var completion: ((Result<Void, Error>) -> Void)?
    var onTerminate: (@MainActor () -> Void)?
    private var finished = false

    private func finish(_ result: Result<Void, Error>) {
        if finished { return }
        finished = true
        completion?(result)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        finish(.success(()))
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        finish(.failure(error))
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        // Navigasi yang kita blokir sendiri (decidePolicyFor cancel)
        // muncul di sini sebagai NSURLErrorCancelled; itu bukan
        // kegagalan load halaman internal.
        let ns = error as NSError
        if ns.domain == NSURLErrorDomain && ns.code == NSURLErrorCancelled { return }
        finish(.failure(error))
    }

    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(c2vNavigationAllowed(navigationAction) ? .allow : .cancel)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        // Bila masih loading, gagalkan load; bila sudah jalan (render/
        // preview), beri tahu engine supaya watchdog membatalkan.
        finish(.failure(RenderError.jsError(
            "proses web WKWebView berhenti saat memuat (memori penuh?)")))
        if let onTerminate {
            Task { @MainActor in onTerminate() }
        }
    }
}
