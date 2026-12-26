import Foundation
import WebKit
import AVFoundation
import UIKit

struct ProjectConfig: Decodable {
    var id: String
    var width: Int
    var height: Int
    var fps: Int
    var durationInFrames: Int
    var durationSeconds: Double { Double(durationInFrames) / Double(max(fps, 1)) }

    /// Validasi config dari JS proyek: negatif/nol/raksasa/ganjil jadi
    /// error jelas di sini, bukan crash UInt32()/CMTimeScale atau
    /// writer yang gagal misterius di tengah render.
    func validate() throws {
        try c2vValidateDimensions(width: width, height: height, fps: fps)
        guard durationInFrames >= 1 else {
            throw RenderError.jsError(
                "config tidak valid: durationInFrames \(durationInFrames) harus minimal 1")
        }
        // Cap 1 jam: di atas itu hampir pasti config salah (mis.
        // milidetik dikira frame) dan render tidak akan selesai.
        guard durationInFrames <= fps * 3600, durationSeconds <= 3600 else {
            throw RenderError.jsError(
                "config tidak valid: durasi \(durationInFrames) frame @\(fps)fps (\(Int(durationSeconds)) detik) melebihi batas 1 jam")
        }
    }
}

/// Mesin render proyek Remotion ZIP: bundle JS dari Rust dijalankan di
/// WKWebView, frame diambil deterministik lewat __captureAsync(frame)
/// (menunggu delayRender; hasil Promise tidak diterima sebagai string),
/// audio public/*.mp3 di-mux sebagai AAC.
@MainActor
final class ProjectEngine: ObservableObject {
    @Published var isRendering = false
    @Published var isLoading = false
    @Published var progress: Double = 0
    @Published var statusText: String = ""
    @Published var config: ProjectConfig?
    @Published var audioWarning: String?

    private var cancelRequested = false
    private var webProcessTerminated = false
    private var webView: WKWebView?
    private var previewDelegate: LoadDelegate?
    private var renderDelegate: LoadDelegate?
    private var mixFetchInFlight = false
    private var previewInFlight = false
    private var pendingPreviewFrame: Int?
    private(set) var project: ImportedProject?

    func cancel() { cancelRequested = true }

    /// Error abort yang sedang berlaku (proses web mati / batal).
    private func abortError() -> Error? {
        if webProcessTerminated {
            return RenderError.jsError(
                "proses web WKWebView berhenti (memori penuh?); coba lagi atau turunkan resolusi proyek")
        }
        if cancelRequested { return RenderError.cancelled }
        return nil
    }

    private var abort: @MainActor () -> Error? {
        { [weak self] in self?.abortError() }
    }

    /// Vendor three.js 0.169.0 (Code2Video/Vendor/three-vendor.js),
    /// dimuat hanya untuk proyek berpenanda /*c2v-three*/ dari bundler.
    private static let threeVendorJS: String? = {
        guard let url = Bundle.main.url(forResource: "three-vendor", withExtension: "js"),
              let js = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        return js
    }()

    /// Escape agar string proyek berisi "</script>" tidak memutus shell.
    private static func escapeScript(_ js: String) -> String {
        js.replacingOccurrences(of: "</script", with: "<\\/script",
                                options: .caseInsensitive)
    }

    static func shellHTML(bundleJS: String, assets: [String: String] = [:]) -> String {
        let vendorJS = threeVendorJS ?? "window.__vendorMissing=true;"
        let vendor = bundleJS.hasPrefix("/*c2v-three*/")
            ? "<script>try{" + escapeScript(vendorJS)
                + "}catch(e){window.__bundleError='vendor three: '+(e&&e.stack||e);}</script>"
            : ""
        // JSON aset ditanam di <script>: "<" di-escape jadi < supaya
        // nama file / data URI berisi "</script>" atau "<!--" tidak
        // bisa memutus shell. Escape ini valid di string JSON.
        let assetsJSON = ((try? JSONSerialization.data(withJSONObject: assets))
            .flatMap { String(data: $0, encoding: .utf8) } ?? "{}")
            .replacingOccurrences(of: "<", with: "\\u003c")
            .replacingOccurrences(of: "\u{2028}", with: "\\u2028")
            .replacingOccurrences(of: "\u{2029}", with: "\\u2029")
        return """
        <!doctype html><html><head><meta charset="utf-8">
        <meta name="viewport" content="width=device-width,initial-scale=1">
        <style>html,body{margin:0;padding:0;background:#000;height:100%;overflow:hidden}
        #root{position:absolute;inset:0}canvas{width:100%;height:100%;display:block}</style>
        </head><body><div id="root"></div>
        <script>window.__assets=\(assetsJSON);</script>
        \(vendor)
        <script>try{\(escapeScript(bundleJS))}catch(e){window.__bundleError=String(e&&e.stack||e);}</script>
        </body></html>
        """
    }

    /// Pesan asli exception JS dari WKWebView (bukan generik
    /// "A JavaScript exception occurred").
    static func jsErrorMessage(_ error: Error) -> String {
        if let renderError = error as? RenderError,
           let description = renderError.errorDescription {
            return description
        }
        let ns = error as NSError
        if let msg = ns.userInfo["WKJavaScriptExceptionMessage"] as? String,
           !msg.isEmpty {
            return msg
        }
        return error.localizedDescription
    }

    /// evaluateJavaScript dengan timeout+batal, error JS dipetakan ke
    /// pesan asli exception-nya.
    private func evaluate(_ wv: WKWebView, _ js: String, timeout: TimeInterval,
                          label: String) async throws -> Any? {
        do {
            return try await c2vEvaluateJS(wv, js, timeout: timeout,
                                           label: label, abort: abort)
        } catch let error as RenderError {
            throw error
        } catch {
            throw RenderError.jsError(Self.jsErrorMessage(error))
        }
    }

    /// Muat bundle ke WebView dan baca config komposisi.
    func load(project: ImportedProject) async throws -> ProjectConfig {
        // Guard load/render ganda: tidak menimpa webview, delegate,
        // atau continuation pemuatan yang sedang jalan.
        guard !isLoading, !isRendering else {
            throw RenderError.writerFailed(
                isRendering ? "render masih berjalan" : "proyek lain masih dimuat")
        }
        isLoading = true
        cancelRequested = false
        webProcessTerminated = false
        defer { isLoading = false }
        c2vCleanupOldTmpFiles()
        self.project = project
        config = nil
        let wv = await makeWebView(width: 1080, height: 1920)
        webView = wv
        do {
            previewDelegate = try await c2vLoadHTML(
                Self.shellHTML(bundleJS: project.bundleJS, assets: project.assets),
                in: wv, abort: abort,
                onTerminate: { [weak self] in self?.webProcessTerminated = true })
            try await waitReady(wv)
            let js = String(cString: c2v_project_config_js())
            let result = try await evaluate(wv, js, timeout: 15, label: "baca config komposisi")
            guard let text = result as? String else {
                throw RenderError.jsError("config komposisi tidak terbaca")
            }
            if text.hasPrefix("ERR:") {
                throw RenderError.jsError(String(text.dropFirst(4)))
            }
            let cfg: ProjectConfig
            do {
                cfg = try JSONDecoder().decode(ProjectConfig.self, from: Data(text.utf8))
            } catch {
                throw RenderError.jsError(
                    "config komposisi tidak valid (\(error.localizedDescription)); config mentah: \(String(text.prefix(200)))")
            }
            try cfg.validate()
            config = cfg
            await fetchMixIfNeeded(wv)
            // Preview frame 30: frame 0 sering fade-in hitam penuh.
            _ = try? await preview(frame: min(30, max(cfg.durationInFrames - 1, 0)))
            return cfg
        } catch {
            // Load gagal: jangan tinggalkan webview/config separuh jadi
            // yang bisa di-render atau di-scrub UI.
            config = nil
            webView = nil
            previewDelegate = nil
            throw error
        }
    }

    /// WebView preview untuk UI (scrub slider memanggil __setFrame).
    func previewWebView() -> WKWebView? { webView }

    /// Scrub preview dengan conflation: panggilan saat preview lain
    /// masih jalan tidak menumpuk evaluateJavaScript — hanya frame
    /// terakhir yang diminta yang dijalankan setelahnya. Frame
    /// di-clamp ke rentang komposisi.
    func preview(frame: Int) async throws {
        // isLoading tidak memblokir: load() sendiri memanggil preview
        // frame awal. UI men-disable slider selama loading.
        guard !isRendering, let wv = webView else { return }
        let maxFrame = max((config?.durationInFrames ?? 1) - 1, 0)
        let clamped = min(max(frame, 0), maxFrame)
        if previewInFlight {
            pendingPreviewFrame = clamped
            return
        }
        previewInFlight = true
        defer {
            previewInFlight = false
            pendingPreviewFrame = nil
        }
        var target: Int? = clamped
        while let current = target {
            target = nil
            try await setPreviewFrame(wv, frame: current)
            // delayRender yang dibuat effect frame ini (font/gambar
            // async) ditunggu dulu, lalu frame yang sama digambar
            // ulang supaya preview tidak hitam/kosong. Scrub ke frame
            // lain membatalkan penantian ini (conflation di bawah).
            var rounds = 0
            while rounds < 3 {
                let outcome = try await waitPendingDelay(wv, frame: current)
                if outcome == .superseded || outcome == .settledClean { break }
                rounds += 1
                try await setPreviewFrame(wv, frame: current)
            }
            if let pending = pendingPreviewFrame, pending != current {
                target = pending
            }
            pendingPreviewFrame = nil
        }
    }

    private enum DelayWaitOutcome { case settledClean, settledAfterWait, superseded }

    /// Satu kali __setFrame preview; error JS diteruskan apa adanya.
    private func setPreviewFrame(_ wv: WKWebView, frame: Int) async throws {
        let js = String(cString: c2v_project_preview_js(UInt32(frame)))
        // Preview tidak ikut batal render (cancelRequested basi);
        // hanya proses web mati yang mengabort.
        let result: Any?
        do {
            result = try await c2vEvaluateJS(
                wv, js, timeout: 10, label: "preview frame \(frame)",
                abort: { [weak self] in
                    (self?.webProcessTerminated ?? false)
                        ? RenderError.jsError("proses web WKWebView berhenti (memori penuh?)")
                        : nil
                })
        } catch let error as RenderError {
            throw error
        } catch {
            throw RenderError.jsError(Self.jsErrorMessage(error))
        }
        if let text = result as? String, text.hasPrefix("ERR:") {
            throw RenderError.jsError(
                String(text.dropFirst(text.hasPrefix("ERR:js:") ? 7 : 4)))
        }
    }

    /// Poll __pendingDelayCount() sampai 0 (maks 30 detik). Format
    /// mesin tidak punya fungsi itu = 0 = langsung beres. Scrub ke
    /// frame lain (.superseded) menghentikan penantian lebih awal;
    /// timeout jadi error jelas, bukan preview menggantung.
    private func waitPendingDelay(_ wv: WKWebView, frame: Int) async throws -> DelayWaitOutcome {
        let deadline = Date().addingTimeInterval(30)
        var hadPending = false
        while true {
            if webProcessTerminated {
                throw RenderError.jsError(
                    "proses web WKWebView berhenti (memori penuh?)")
            }
            if let pending = pendingPreviewFrame, pending != frame {
                return .superseded
            }
            // Sama seperti setPreviewFrame: batal render basi tidak
            // ikut mengabort preview, hanya proses web mati.
            let result: Any?
            do {
                result = try await c2vEvaluateJS(
                    wv,
                    "(typeof window.__pendingDelayCount==='function')?window.__pendingDelayCount():0",
                    timeout: 5, label: "cek delayRender preview frame \(frame)",
                    abort: { [weak self] in
                        (self?.webProcessTerminated ?? false)
                            ? RenderError.jsError("proses web WKWebView berhenti (memori penuh?)")
                            : nil
                    })
            } catch let error as RenderError {
                throw error
            } catch {
                throw RenderError.jsError(Self.jsErrorMessage(error))
            }
            let count = (result as? NSNumber)?.intValue ?? 0
            if count <= 0 {
                return hadPending ? .settledAfterWait : .settledClean
            }
            hadPending = true
            if Date() > deadline {
                throw RenderError.jsError(
                    "delayRender preview frame \(frame) tidak selesai dalam 30 detik (\(count) handle masih pending); continueRender tidak dipanggil")
            }
            try? await Task.sleep(nanoseconds: 50_000_000)
        }
    }

    /// Capture satu frame render menunggu delayRender: mulai
    /// __captureAsync (format mesin tanpa fungsi itu jatuh ke
    /// __capture sinkron), hasilnya disimpan JS ke
    /// window.__c2vCaptureResult lalu di-poll native. Promise TIDAK
    /// pernah diterima sebagai string: hanya string dataURL/ERR:
    /// yang lolos, tipe lain jadi error jelas. Timeout total 60
    /// detik (bundle sendiri menyerah di 25 detik dengan ERR:).
    private func captureFrame(_ wv: WKWebView, frame: Int) async throws -> String {
        let startJS = """
        (function(){try{
        if(window.__bundleError)return 'ERR:js:'+window.__bundleError;
        window.__c2vCaptureResult=null;
        var p=(typeof window.__captureAsync==='function')
          ?window.__captureAsync(\(frame)):window.__capture(\(frame));
        Promise.resolve(p).then(function(v){
          window.__c2vCaptureResult=(typeof v==='string')?v
            :'ERR:capture frame \(frame) mengembalikan '+(v===null?'null':typeof v)+' bukan string dataURL';
        },function(e){
          window.__c2vCaptureResult='ERR:js:'+(window.__errText?window.__errText(e):String(e&&e.stack||e));
        });
        return 'WAIT';
        }catch(e){return 'ERR:js:'+(window.__errText?window.__errText(e):String(e&&e.stack||e));}})()
        """
        let started = try await evaluate(
            wv, startJS, timeout: 30, label: "capture frame \(frame)")
        guard let startText = started as? String else {
            throw RenderError.jsError(
                "capture frame \(frame) mengembalikan \(started == nil ? "nil" : String(describing: type(of: started!))) dari WKWebView, bukan string")
        }
        if startText.hasPrefix("ERR:") { return startText }
        guard startText == "WAIT" else {
            throw RenderError.jsError(
                "capture frame \(frame) mengembalikan '\(String(startText.prefix(60)))', bukan WAIT/ERR:")
        }
        let pollJS = """
        (function(){var r=window.__c2vCaptureResult;
        if(typeof r==='string')return r;
        var n=(typeof window.__pendingDelayCount==='function')
          ?window.__pendingDelayCount():0;
        return 'WAIT:'+n;})()
        """
        let deadline = Date().addingTimeInterval(60)
        var lastPending = 0
        while true {
            if let error = abortError() { throw error }
            let result = try await evaluate(
                wv, pollJS, timeout: 5, label: "tunggu capture frame \(frame)")
            guard let text = result as? String else {
                throw RenderError.jsError(
                    "capture frame \(frame) mengembalikan \(result == nil ? "nil" : String(describing: type(of: result!))) dari WKWebView, bukan string dataURL")
            }
            if text.hasPrefix("WAIT:") {
                lastPending = Int(text.dropFirst(5)) ?? 0
            } else if text == "WAIT" {
                // Poll lama tanpa hitungan; tetap tunggu.
            } else {
                return text
            }
            if Date() > deadline {
                throw RenderError.jsError(
                    lastPending > 0
                        ? "delayRender capture frame \(frame) tidak selesai dalam 60 detik (\(lastPending) handle masih pending); continueRender tidak dipanggil"
                        : "capture frame \(frame) tidak selesai dalam 60 detik (JS macet?)")
            }
            try? await Task.sleep(nanoseconds: 50_000_000)
        }
    }

    func render() async throws -> URL {
        guard !isRendering, !isLoading else {
            throw RenderError.writerFailed(
                isRendering ? "render lain masih berjalan" : "proyek masih dimuat")
        }
        guard let project, let cfg = config else {
            throw RenderError.writerFailed("proyek belum dimuat")
        }
        try cfg.validate()
        isRendering = true
        cancelRequested = false
        webProcessTerminated = false
        progress = 0
        audioWarning = nil
        // Layar jangan tidur di tengah render panjang.
        UIApplication.shared.isIdleTimerDisabled = true
        c2vCleanupOldTmpFiles()
        defer {
            isRendering = false
            UIApplication.shared.isIdleTimerDisabled = false
            renderDelegate = nil
        }

        // WebView render terpisah dari preview, canvas resolusi penuh.
        let wv = await makeWebView(width: cfg.width, height: cfg.height)
        renderDelegate = try await c2vLoadHTML(
            Self.shellHTML(bundleJS: project.bundleJS, assets: project.assets),
            in: wv, abort: abort,
            onTerminate: { [weak self] in self?.webProcessTerminated = true })
        try await waitReady(wv)
        _ = try await evaluate(wv, String(cString: c2v_project_config_js()),
                               timeout: 15, label: "baca config komposisi")
        await fetchMixIfNeeded(wv)
        let renderProject = self.project ?? project

        // Dua tahap: render video TANPA audio dulu, mux audio belakangan.
        // Satu writer video+audio deadlock di ~frame 31-35: writer berhenti
        // menerima video menunggu audio (interleaving), audio tidak mengejar.
        // Nama file disanitasi + unik (nama proyek dari ZIP bisa berisi
        // karakter path; dua render tidak saling menimpa).
        let finalURL = c2vTmpURL(stem: renderProject.name, ext: "mp4")
        let outURL = renderProject.audioURL == nil ? finalURL
            : c2vTmpURL(stem: renderProject.name + "-silent", ext: "mp4")
        let writer = try AVAssetWriter(outputURL: outURL, fileType: .mp4)
        let bitrate = Int(c2v_bitrate(UInt32(cfg.width), UInt32(cfg.height), UInt32(cfg.fps)))
        let videoInput = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: cfg.width,
            AVVideoHeightKey: cfg.height,
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: bitrate,
                AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
            ],
        ])
        videoInput.expectsMediaDataInRealTime = false
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(
            assetWriterInput: videoInput,
            sourcePixelBufferAttributes: [
                kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
                kCVPixelBufferWidthKey as String: cfg.width,
                kCVPixelBufferHeightKey as String: cfg.height,
                // Metal-compatible supaya CIContext (Metal) render
                // langsung ke buffer pool writer.
                kCVPixelBufferMetalCompatibilityKey as String: true,
                kCVPixelBufferIOSurfacePropertiesKey as String: [String: Any](),
            ])
        guard writer.canAdd(videoInput) else {
            throw RenderError.writerFailed("input video tidak bisa ditambahkan")
        }
        writer.add(videoInput)

        guard writer.startWriting() else {
            throw RenderError.writerFailed(writer.error?.localizedDescription ?? "startWriting gagal")
        }
        writer.startSession(atSourceTime: .zero)

        let total = cfg.durationInFrames
        var pending: (Int, Task<Result<CVPixelBuffer, FrameConvertError>, Never>)?
        var lastUIUpdate = Date.distantPast
        var lastYield = Date()
        // Semua kegagalan loop (batal/timeout/writer) membersihkan
        // writer + file separuh jadi di satu tempat.
        do {
            for i in 0..<total {
                if let error = abortError() { throw error }
                // Menunggu delayRender lewat __captureAsync; hasil
                // dijamin string (Promise tidak lolos sebagai string).
                let dataURL = try await captureFrame(wv, frame: i)
                if dataURL.hasPrefix("ERR:") {
                    throw RenderError.jsError(
                        String(dataURL.dropFirst(
                            dataURL.hasPrefix("ERR:js:") ? 7 : 4)))
                }
                // Tunggu writer siap TANPA memblokir main thread (dulu
                // Thread.sleep di sini bikin UI freeze total & tombol
                // batal tidak bisa disentuh), dengan watchdog 10 detik.
                try await c2vWaitWriterReady(input: videoInput, writer: writer,
                                             frame: i, abort: abort)
                // Pipeline konversi: frame ini dikonversi di background
                // (Hybrid: genap Metal, ganjil CPU, paralel antar-frame),
                // frame sebelumnya di-append sekarang — urutan dijaga.
                let frameIndex = i
                let pool = adaptor.pixelBufferPool
                let conversion = Task.detached(priority: .userInitiated) { () -> Result<CVPixelBuffer, FrameConvertError> in
                    autoreleasepool {
                        guard let comma = dataURL.firstIndex(of: ","),
                              let jpeg = Data(base64Encoded: String(dataURL[dataURL.index(after: comma)...]))
                        else { return .failure(.decodeFailed) }
                        return MetalFrameConverter.shared.pixelBuffer(
                            fromImageData: jpeg, width: cfg.width, height: cfg.height,
                            pool: pool, frameIndex: frameIndex)
                    }
                }
                if let pending {
                    try await c2vWaitWriterReady(input: videoInput, writer: writer,
                                                 frame: pending.0, abort: abort)
                    let buffer = try await c2vAwaitFrame(pending.1, frame: pending.0,
                                                         abort: abort)
                    let time = CMTime(value: CMTimeValue(pending.0),
                                      timescale: CMTimeScale(cfg.fps))
                    if !adaptor.append(buffer, withPresentationTime: time) {
                        throw RenderError.writerFailed(writer.error?.localizedDescription ?? "append frame gagal")
                    }
                }
                pending = (frameIndex, conversion)
                // Update UI di-throttle 250ms: @Published tiap frame bikin
                // SwiftUI re-render terus dan sentuhan terasa macet.
                let now = Date()
                if i == total - 1 || now.timeIntervalSince(lastUIUpdate) >= 0.25 {
                    lastUIUpdate = now
                    progress = Double(i + 1) / Double(total) * (renderProject.audioURL == nil ? 1 : 0.95)
                    statusText = "Render frame \(i + 1)/\(total)…"
                }
                // Beri main runloop kesempatan memproses sentuhan (batal)
                // minimal tiap ~50ms.
                if now.timeIntervalSince(lastYield) >= 0.05 {
                    lastYield = now
                    try? await Task.sleep(nanoseconds: 1_000_000)
                }
            }

            // Frame terakhir: watchdog + batal yang sama seperti frame
            // lain (dulu loop tunggu tanpa batas di sini bisa menggantung
            // render di 100% selamanya).
            if let pending {
                try await c2vWaitWriterReady(input: videoInput, writer: writer,
                                             frame: pending.0, abort: abort)
                let buffer = try await c2vAwaitFrame(pending.1, frame: pending.0,
                                                     abort: abort)
                let time = CMTime(value: CMTimeValue(pending.0),
                                  timescale: CMTimeScale(cfg.fps))
                if !adaptor.append(buffer, withPresentationTime: time) {
                    throw RenderError.writerFailed(writer.error?.localizedDescription ?? "append frame gagal")
                }
            }
            statusText = "Menyelesaikan file…"
            videoInput.markAsFinished()
            try await c2vFinishWriting(writer, abort: abort)
        } catch {
            writer.cancelWriting()
            try? FileManager.default.removeItem(at: outURL)
            throw error
        }
        guard let audioURL = renderProject.audioURL else {
            progress = 1
            statusText = "Selesai"
            return outURL
        }
        // Tahap 2: mux audio (salin video terkompresi apa adanya,
        // audio decode -> AAC, dipotong sepanjang video).
        statusText = "Menggabungkan audio…"
        do {
            try await muxAudio(videoURL: outURL, audioURL: audioURL,
                               outURL: finalURL, duration: cfg.durationSeconds)
            try? FileManager.default.removeItem(at: outURL)
            progress = 1
            statusText = "Selesai"
            return finalURL
        } catch RenderError.cancelled {
            try? FileManager.default.removeItem(at: outURL)
            try? FileManager.default.removeItem(at: finalURL)
            throw RenderError.cancelled
        } catch {
            // Batal karena proses web mati juga bukan kegagalan mux
            // biasa: jangan kembalikan video separuh sebagai sukses.
            if webProcessTerminated {
                try? FileManager.default.removeItem(at: outURL)
                try? FileManager.default.removeItem(at: finalURL)
                throw error
            }
            audioWarning = "Audio gagal di-mux (\(error.localizedDescription)); video tanpa suara."
            progress = 1
            statusText = "Selesai (tanpa audio)"
            return outURL
        }
    }

    /// Mux audio ke video hasil render: track video disalin terkompresi
    /// (tanpa re-encode), audio di-decode PCM lalu encode AAC 160 kbps,
    /// dipotong sepanjang `duration`. Kedua reader dipompa bergantian
    /// mengikuti kesiapan input writer; watchdog 10 detik tanpa progres
    /// + batas total 10 menit + batal = error, bukan stuck selamanya.
    private func muxAudio(videoURL: URL, audioURL: URL, outURL: URL,
                          duration: Double) async throws {
        let videoAsset = AVURLAsset(url: videoURL)
        let audioAsset = AVURLAsset(url: audioURL)
        guard let videoTrack = videoAsset.tracks(withMediaType: .video).first else {
            throw RenderError.writerFailed("track video hasil render tidak ditemukan")
        }
        guard let audioTrack = audioAsset.tracks(withMediaType: .audio).first else {
            throw RenderError.writerFailed("track audio tidak ditemukan")
        }
        let videoReader = try AVAssetReader(asset: videoAsset)
        let videoOutput = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: nil)
        videoOutput.alwaysCopiesSampleData = false
        guard videoReader.canAdd(videoOutput) else {
            throw RenderError.writerFailed("reader video tidak bisa ditambahkan")
        }
        videoReader.add(videoOutput)
        let audioReader = try AVAssetReader(asset: audioAsset)
        let audioOutput = AVAssetReaderTrackOutput(track: audioTrack, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 44100,
            AVNumberOfChannelsKey: 2,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
        ])
        audioOutput.alwaysCopiesSampleData = false
        guard audioReader.canAdd(audioOutput) else {
            throw RenderError.writerFailed("reader audio tidak bisa ditambahkan")
        }
        audioReader.add(audioOutput)

        try? FileManager.default.removeItem(at: outURL)
        let writer = try AVAssetWriter(outputURL: outURL, fileType: .mp4)
        let hint = videoTrack.formatDescriptions.first.map { $0 as! CMFormatDescription }
        let videoInput = AVAssetWriterInput(mediaType: .video, outputSettings: nil,
                                            sourceFormatHint: hint)
        videoInput.expectsMediaDataInRealTime = false
        // Pertahankan orientasi/transform track asal.
        videoInput.transform = videoTrack.preferredTransform
        let audioInput = AVAssetWriterInput(mediaType: .audio, outputSettings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: 44100,
            AVNumberOfChannelsKey: 2,
            AVEncoderBitRateKey: 160_000,
        ])
        audioInput.expectsMediaDataInRealTime = false
        guard writer.canAdd(videoInput), writer.canAdd(audioInput) else {
            throw RenderError.writerFailed("input mux tidak bisa ditambahkan")
        }
        writer.add(videoInput)
        writer.add(audioInput)
        guard writer.startWriting() else {
            throw RenderError.writerFailed(writer.error?.localizedDescription ?? "mux startWriting gagal")
        }
        writer.startSession(atSourceTime: .zero)
        guard videoReader.startReading(), audioReader.startReading() else {
            writer.cancelWriting()
            throw RenderError.writerFailed("reader mux gagal mulai")
        }

        do {
            var videoDone = false
            var audioDone = false
            var lastProgress = Date()
            let muxDeadline = Date().addingTimeInterval(600)
            while !videoDone || !audioDone {
                if let error = abortError() { throw error }
                if Date() > muxDeadline {
                    throw RenderError.writerFailed("mux audio tidak selesai dalam 10 menit")
                }
                if writer.status == .failed || writer.status == .cancelled {
                    throw RenderError.writerFailed(
                        writer.error?.localizedDescription ?? "writer mux berhenti")
                }
                var progressed = false
                if !videoDone && videoInput.isReadyForMoreMediaData {
                    if let sample = videoOutput.copyNextSampleBuffer() {
                        if !videoInput.append(sample) {
                            throw RenderError.writerFailed(
                                writer.error?.localizedDescription ?? "append video mux gagal")
                        }
                    } else {
                        videoDone = true
                        videoInput.markAsFinished()
                    }
                    progressed = true
                }
                if !audioDone && audioInput.isReadyForMoreMediaData {
                    if let sample = audioOutput.copyNextSampleBuffer() {
                        let pts = CMSampleBufferGetPresentationTimeStamp(sample).seconds
                        if pts >= duration {
                            audioDone = true
                            audioInput.markAsFinished()
                        } else if !audioInput.append(sample) {
                            throw RenderError.writerFailed(
                                writer.error?.localizedDescription ?? "append audio mux gagal")
                        }
                    } else {
                        audioDone = true
                        audioInput.markAsFinished()
                    }
                    progressed = true
                }
                if progressed {
                    lastProgress = Date()
                } else {
                    if Date().timeIntervalSince(lastProgress) > 10 {
                        throw RenderError.writerFailed("mux audio macet >10 detik")
                    }
                    try? await Task.sleep(nanoseconds: 5_000_000)
                }
            }
            try await c2vFinishWriting(writer, abort: abort)
        } catch {
            writer.cancelWriting()
            videoReader.cancelReading()
            audioReader.cancelReading()
            throw error
        }
    }

    /// Format mesin init async (font + decode VO + siapkan + sintesis
    /// mix): tunggu `__c2vReady`. Bundle Remotion tidak punya flag itu
    /// (undefined) = langsung siap. Error bundle diteruskan apa adanya.
    /// Batal/timeout eval diteruskan, tidak dianggap "siap".
    private func waitReady(_ wv: WKWebView) async throws {
        let deadline = Date().addingTimeInterval(60)
        while true {
            if let error = abortError() { throw error }
            let result = try await evaluate(
                wv,
                "(window.__bundleError?('ERR:'+window.__bundleError):(window.__c2vReady===false?'WAIT':'OK'))",
                timeout: 5, label: "cek kesiapan mesin")
            if let text = result as? String {
                if text == "OK" { return }
                if text.hasPrefix("ERR:") {
                    throw RenderError.jsError(String(text.dropFirst(4)))
                }
            } else {
                return
            }
            if Date() > deadline {
                throw RenderError.jsError("mesin tidak siap dalam 60 detik (siapkan/decode VO macet?)")
            }
            try? await Task.sleep(nanoseconds: 100_000_000)
        }
    }

    /// Ambil WAV mix (VO + musik + SFX hasil sintesis shim) per potong
    /// base64, jadikan audio proyek menggantikan VO polos. Gagal ambil
    /// = tetap pakai VO polos, render tidak digagalkan, dan
    /// `mixFetched` TIDAK ditandai — render berikutnya mencoba lagi.
    /// Hanya sukses penuh (atau memang tidak ada mix) yang menandai.
    private func fetchMixIfNeeded(_ wv: WKWebView) async {
        guard var proj = project, proj.isMesin, !proj.mixFetched,
              !mixFetchInFlight else { return }
        mixFetchInFlight = true
        defer { mixFetchInFlight = false }
        guard let lenResult = try? await evaluate(
                wv, "window.__mixWavB64?window.__mixWavB64.length:0",
                timeout: 15, label: "ambil mix audio"),
              let total = (lenResult as? NSNumber)?.intValue else { return }
        if total == 0 {
            // Memang tidak ada mix: tandai supaya tidak dicek terus.
            proj.mixFetched = true
            project = proj
            return
        }
        // Cap ukuran: WAV 1 jam stereo 44.1kHz/16-bit ≈ 635 MB mentah;
        // di atas cap ini hampir pasti salah dan akan OOM saat decode.
        guard total > 0, total <= 200_000_000 else { return }
        var b64 = ""
        b64.reserveCapacity(total)
        var offset = 0
        while offset < total {
            if abortError() != nil { return }
            guard let chunk = try? await evaluate(
                    wv, "window.__mixWavB64.substr(\(offset),262144)",
                    timeout: 15, label: "ambil mix audio"),
                  let text = chunk as? String, !text.isEmpty else { return }
            b64 += text
            offset += text.count
        }
        guard let wav = Data(base64Encoded: b64), wav.count > 44 else { return }
        let tmp = c2vTmpURL(stem: "mix", ext: "wav")
        guard (try? wav.write(to: tmp)) != nil else { return }
        // Sukses penuh: baru sekarang tandai + ganti audio proyek.
        proj.audioURL = tmp
        proj.audioName = "mix (VO+musik+SFX)"
        proj.mixFetched = true
        project = proj
    }

    private func makeWebView(width: Int, height: Int) async -> WKWebView {
        let scale = 360.0 / Double(max(width, 1))
        let frame = CGRect(x: 0, y: 0, width: 360,
                           height: max(120, Double(height) * scale))
        let config = await C2VWebPolicy.shared.secureConfiguration()
        let wv = WKWebView(frame: frame, configuration: config)
        wv.isOpaque = true
        wv.backgroundColor = .black
        wv.scrollView.isScrollEnabled = false
        return wv
    }
}
