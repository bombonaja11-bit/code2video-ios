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
}

/// Mesin render proyek Remotion ZIP: bundle JS dari Rust dijalankan di
/// WKWebView, frame diambil deterministik lewat __capture(frame),
/// audio public/*.mp3 di-mux sebagai AAC.
@MainActor
final class ProjectEngine: ObservableObject {
    @Published var isRendering = false
    @Published var progress: Double = 0
    @Published var statusText: String = ""
    @Published var config: ProjectConfig?
    @Published var audioWarning: String?

    private var cancelRequested = false
    private var webView: WKWebView?
    private var loadContinuation: CheckedContinuation<Void, Error>?
    private var navDelegate: LoadDelegate?
    private(set) var project: ImportedProject?

    func cancel() { cancelRequested = true }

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
        let assetsJSON = (try? JSONSerialization.data(withJSONObject: assets))
            .flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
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
        let ns = error as NSError
        if let msg = ns.userInfo["WKJavaScriptExceptionMessage"] as? String,
           !msg.isEmpty {
            return msg
        }
        return error.localizedDescription
    }

    /// Muat bundle ke WebView dan baca config komposisi.
    func load(project: ImportedProject) async throws -> ProjectConfig {
        self.project = project
        config = nil
        let wv = makeWebView(width: 1080, height: 1920)
        webView = wv
        try await loadHTML(Self.shellHTML(bundleJS: project.bundleJS, assets: project.assets), in: wv)
        try await waitReady(wv)
        let js = String(cString: c2v_project_config_js())
        let result: Any?
        do {
            result = try await wv.evaluateJavaScript(js)
        } catch {
            throw RenderError.jsError(Self.jsErrorMessage(error))
        }
        guard let text = result as? String else {
            throw RenderError.jsError("config komposisi tidak terbaca")
        }
        if text.hasPrefix("ERR:") {
            throw RenderError.jsError(String(text.dropFirst(4)))
        }
        let cfg = try JSONDecoder().decode(ProjectConfig.self, from: Data(text.utf8))
        config = cfg
        await fetchMixIfNeeded(wv)
        // Preview frame 30: frame 0 sering fade-in hitam penuh.
        _ = try? await preview(frame: min(30, max(cfg.durationInFrames - 1, 0)))
        return cfg
    }

    /// WebView preview untuk UI (scrub slider memanggil __setFrame).
    func previewWebView() -> WKWebView? { webView }

    func preview(frame: Int) async throws {
        guard !isRendering, let wv = webView else { return }
        let js = String(cString: c2v_project_preview_js(UInt32(max(frame, 0))))
        let result: Any?
        do {
            result = try await wv.evaluateJavaScript(js)
        } catch {
            throw RenderError.jsError(Self.jsErrorMessage(error))
        }
        if let text = result as? String, text.hasPrefix("ERR:") {
            throw RenderError.jsError(String(text.dropFirst(7)))
        }
    }

    func render() async throws -> URL {
        guard let project, let cfg = config else {
            throw RenderError.writerFailed("proyek belum dimuat")
        }
        isRendering = true
        cancelRequested = false
        progress = 0
        audioWarning = nil
        defer { isRendering = false }

        // WebView render terpisah dari preview, canvas resolusi penuh.
        let wv = makeWebView(width: cfg.width, height: cfg.height)
        try await loadHTML(Self.shellHTML(bundleJS: project.bundleJS, assets: project.assets), in: wv)
        try await waitReady(wv)
        do {
            _ = try await wv.evaluateJavaScript(String(cString: c2v_project_config_js()))
        } catch {
            throw RenderError.jsError(Self.jsErrorMessage(error))
        }
        await fetchMixIfNeeded(wv)
        let renderProject = self.project ?? project

        // Dua tahap: render video TANPA audio dulu, mux audio belakangan.
        // Satu writer video+audio deadlock di ~frame 31-35: writer berhenti
        // menerima video menunggu audio (interleaving), audio tidak mengejar.
        let stamp = Int(Date().timeIntervalSince1970)
        let finalURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("code2video-\(renderProject.name)-\(stamp).mp4")
        let outURL = renderProject.audioURL == nil ? finalURL : FileManager.default.temporaryDirectory
            .appendingPathComponent("code2video-\(renderProject.name)-\(stamp)-silent.mp4")
        try? FileManager.default.removeItem(at: outURL)
        try? FileManager.default.removeItem(at: finalURL)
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
        var pending: (Int, Task<CVPixelBuffer?, Never>)?
        var lastUIUpdate = Date.distantPast
        var lastYield = Date()
        for i in 0..<total {
            if cancelRequested {
                writer.cancelWriting()
                try? FileManager.default.removeItem(at: outURL)
                throw RenderError.cancelled
            }
            let js = String(cString: c2v_project_capture_js(UInt32(i)))
            let result: Any?
            do {
                result = try await wv.evaluateJavaScript(js)
            } catch {
                writer.cancelWriting()
                throw RenderError.jsError(Self.jsErrorMessage(error))
            }
            guard let dataURL = result as? String else {
                writer.cancelWriting()
                throw RenderError.jsError(
                    "capture frame \(i) mengembalikan \(result == nil ? "nil" : String(describing: type(of: result!))) dari WKWebView")
            }
            if dataURL.hasPrefix("ERR:") {
                writer.cancelWriting()
                throw RenderError.jsError(String(dataURL.dropFirst(4)))
            }
            // Tunggu writer siap TANPA memblokir main thread (dulu
            // Thread.sleep di sini bikin UI freeze total & tombol
            // batal tidak bisa disentuh).
            let waitStart = Date()
            while !videoInput.isReadyForMoreMediaData {
                if cancelRequested {
                    writer.cancelWriting()
                    try? FileManager.default.removeItem(at: outURL)
                    throw RenderError.cancelled
                }
                if Date().timeIntervalSince(waitStart) > 10 {
                    writer.cancelWriting()
                    try? FileManager.default.removeItem(at: outURL)
                    throw RenderError.writerFailed(
                        "writer macet >10 detik di frame \(i) (status \(writer.status.rawValue): \(writer.error?.localizedDescription ?? "-"))")
                }
                try? await Task.sleep(nanoseconds: 5_000_000)
            }
            // Pipeline konversi: frame ini dikonversi di background
            // (Hybrid: genap Metal, ganjil CPU, paralel antar-frame),
            // frame sebelumnya di-append sekarang — urutan dijaga.
            let frameIndex = i
            let pool = adaptor.pixelBufferPool
            let conversion = Task.detached(priority: .userInitiated) { () -> CVPixelBuffer? in
                autoreleasepool {
                    guard let comma = dataURL.firstIndex(of: ","),
                          let jpeg = Data(base64Encoded: String(dataURL[dataURL.index(after: comma)...]))
                    else { return nil }
                    return MetalFrameConverter.shared.pixelBuffer(
                        fromImageData: jpeg, width: cfg.width, height: cfg.height,
                        pool: pool, frameIndex: frameIndex)
                }
            }
            if let pending {
                while !videoInput.isReadyForMoreMediaData {
                    if cancelRequested {
                        writer.cancelWriting()
                        throw RenderError.cancelled
                    }
                    try? await Task.sleep(nanoseconds: 5_000_000)
                }
                guard let buffer = await pending.1.value else {
                    writer.cancelWriting()
                    throw RenderError.writerFailed("frame \(pending.0) gagal dibaca")
                }
                let time = CMTime(value: CMTimeValue(pending.0),
                                  timescale: CMTimeScale(cfg.fps))
                if !adaptor.append(buffer, withPresentationTime: time) {
                    writer.cancelWriting()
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

        if let pending {
            while !videoInput.isReadyForMoreMediaData {
                try? await Task.sleep(nanoseconds: 5_000_000)
            }
            guard let buffer = await pending.1.value else {
                writer.cancelWriting()
                throw RenderError.writerFailed("frame \(pending.0) gagal dibaca")
            }
            let time = CMTime(value: CMTimeValue(pending.0),
                              timescale: CMTimeScale(cfg.fps))
            if !adaptor.append(buffer, withPresentationTime: time) {
                writer.cancelWriting()
                throw RenderError.writerFailed(writer.error?.localizedDescription ?? "append frame gagal")
            }
        }
        statusText = "Menyelesaikan file…"
        videoInput.markAsFinished()
        await writer.finishWriting()
        guard writer.status == AVAssetWriter.Status.completed else {
            throw RenderError.writerFailed(writer.error?.localizedDescription ?? "finishWriting gagal")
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
    /// = error, bukan stuck selamanya.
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

        var videoDone = false
        var audioDone = false
        var lastProgress = Date()
        while !videoDone || !audioDone {
            if cancelRequested {
                writer.cancelWriting()
                videoReader.cancelReading()
                audioReader.cancelReading()
                throw RenderError.cancelled
            }
            var progressed = false
            if !videoDone && videoInput.isReadyForMoreMediaData {
                if let sample = videoOutput.copyNextSampleBuffer() {
                    if !videoInput.append(sample) {
                        writer.cancelWriting()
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
                        writer.cancelWriting()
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
                    writer.cancelWriting()
                    videoReader.cancelReading()
                    audioReader.cancelReading()
                    throw RenderError.writerFailed("mux audio macet >10 detik")
                }
                try? await Task.sleep(nanoseconds: 5_000_000)
            }
        }
        await writer.finishWriting()
        guard writer.status == AVAssetWriter.Status.completed else {
            throw RenderError.writerFailed(
                writer.error?.localizedDescription ?? "mux finishWriting gagal")
        }
    }

    /// Format mesin init async (font + decode VO + siapkan + sintesis
    /// mix): tunggu `__c2vReady`. Bundle Remotion tidak punya flag itu
    /// (undefined) = langsung siap. Error bundle diteruskan apa adanya.
    private func waitReady(_ wv: WKWebView) async throws {
        let deadline = Date().addingTimeInterval(60)
        while true {
            let result = try? await wv.evaluateJavaScript(
                "(window.__bundleError?('ERR:'+window.__bundleError):(window.__c2vReady===false?'WAIT':'OK'))")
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
    /// = tetap pakai VO polos, render tidak digagalkan.
    private func fetchMixIfNeeded(_ wv: WKWebView) async {
        guard var proj = project, proj.isMesin, !proj.mixFetched else { return }
        proj.mixFetched = true
        project = proj
        guard let lenResult = try? await wv.evaluateJavaScript(
                "window.__mixWavB64?window.__mixWavB64.length:0"),
              let total = (lenResult as? NSNumber)?.intValue, total > 0 else { return }
        var b64 = ""
        b64.reserveCapacity(total)
        var offset = 0
        while offset < total {
            guard let chunk = try? await wv.evaluateJavaScript(
                    "window.__mixWavB64.substr(\(offset),262144)"),
                  let text = chunk as? String, !text.isEmpty else { return }
            b64 += text
            offset += text.count
        }
        guard let wav = Data(base64Encoded: b64), wav.count > 44 else { return }
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("c2v-mix-\(Int(Date().timeIntervalSince1970)).wav")
        guard (try? wav.write(to: tmp)) != nil else { return }
        proj.audioURL = tmp
        proj.audioName = "mix (VO+musik+SFX)"
        project = proj
    }

    private func makeWebView(width: Int, height: Int) -> WKWebView {
        let scale = 360.0 / Double(max(width, 1))
        let frame = CGRect(x: 0, y: 0, width: 360,
                           height: max(120, Double(height) * scale))
        let wv = WKWebView(frame: frame, configuration: WKWebViewConfiguration())
        wv.isOpaque = true
        wv.backgroundColor = .black
        wv.scrollView.isScrollEnabled = false
        return wv
    }

    private func loadHTML(_ html: String, in wv: WKWebView) async throws {
        let delegate = LoadDelegate { [weak self] result in
            guard let self, let cont = self.loadContinuation else { return }
            self.loadContinuation = nil
            switch result {
            case .success: cont.resume()
            case .failure(let error): cont.resume(throwing: error)
            }
        }
        navDelegate = delegate
        wv.navigationDelegate = delegate
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            loadContinuation = cont
            wv.loadHTMLString(html, baseURL: nil)
        }
    }
}
