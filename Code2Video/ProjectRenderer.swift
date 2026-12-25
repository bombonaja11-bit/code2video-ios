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

    static func shellHTML(bundleJS: String) -> String {
        let vendorJS = threeVendorJS ?? "window.__vendorMissing=true;"
        let vendor = bundleJS.hasPrefix("/*c2v-three*/")
            ? "<script>" + vendorJS + "</script>"
            : ""
        return """
        <!doctype html><html><head><meta charset="utf-8">
        <meta name="viewport" content="width=device-width,initial-scale=1">
        <style>html,body{margin:0;padding:0;background:#000;height:100%;overflow:hidden}
        #root{position:absolute;inset:0}canvas{width:100%;height:100%;display:block}</style>
        </head><body><div id="root"></div>
        \(vendor)
        <script>\(bundleJS)</script>
        </body></html>
        """
    }

    /// Muat bundle ke WebView dan baca config komposisi.
    func load(project: ImportedProject) async throws -> ProjectConfig {
        self.project = project
        config = nil
        let wv = makeWebView(width: 1080, height: 1920)
        webView = wv
        try await loadHTML(Self.shellHTML(bundleJS: project.bundleJS), in: wv)
        let js = String(cString: c2v_project_config_js())
        let result = try await wv.evaluateJavaScript(js)
        guard let text = result as? String else {
            throw RenderError.jsError("config komposisi tidak terbaca")
        }
        if text.hasPrefix("ERR:") {
            throw RenderError.jsError(String(text.dropFirst(4)))
        }
        let cfg = try JSONDecoder().decode(ProjectConfig.self, from: Data(text.utf8))
        config = cfg
        // Preview frame 30: frame 0 sering fade-in hitam penuh.
        _ = try? await preview(frame: min(30, max(cfg.durationInFrames - 1, 0)))
        return cfg
    }

    /// WebView preview untuk UI (scrub slider memanggil __setFrame).
    func previewWebView() -> WKWebView? { webView }

    func preview(frame: Int) async throws {
        guard !isRendering, let wv = webView else { return }
        let js = String(cString: c2v_project_preview_js(UInt32(max(frame, 0))))
        let result = try await wv.evaluateJavaScript(js)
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
        try await loadHTML(Self.shellHTML(bundleJS: project.bundleJS), in: wv)
        _ = try await wv.evaluateJavaScript(String(cString: c2v_project_config_js()))

        let outURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("code2video-\(project.name)-\(Int(Date().timeIntervalSince1970)).mp4")
        try? FileManager.default.removeItem(at: outURL)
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
            ])
        guard writer.canAdd(videoInput) else {
            throw RenderError.writerFailed("input video tidak bisa ditambahkan")
        }
        writer.add(videoInput)

        // Audio: decode mp3 -> PCM -> AAC. Gagal = render silent + peringatan.
        var audio: AudioMuxer?
        if let audioURL = project.audioURL {
            do {
                audio = try AudioMuxer(url: audioURL, writer: writer,
                                       duration: cfg.durationSeconds)
            } catch {
                audioWarning = "Audio gagal di-mux (\(error.localizedDescription)); video tanpa suara."
                audio = nil
            }
        }

        guard writer.startWriting() else {
            throw RenderError.writerFailed(writer.error?.localizedDescription ?? "startWriting gagal")
        }
        writer.startSession(atSourceTime: .zero)
        audio?.start()

        let total = cfg.durationInFrames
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
                throw RenderError.jsError(error.localizedDescription)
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
            while !videoInput.isReadyForMoreMediaData {
                // Writer bisa berhenti menerima video kalau audio
                // tertinggal (interleaving): pompa audio di dalam loop
                // tunggu, kalau tidak deadlock permanen (~frame 31).
                audio?.pump(until: Double(i + 1) / Double(cfg.fps))
                if cancelRequested {
                    writer.cancelWriting()
                    try? FileManager.default.removeItem(at: outURL)
                    throw RenderError.cancelled
                }
                try? await Task.sleep(nanoseconds: 5_000_000)
            }
            // Decode JPEG + gambar ke pixel buffer 1080x1920 itu berat:
            // kerjakan di background supaya main thread tetap responsif.
            // Append tetap serial (di-await per frame).
            let frameIndex = i
            let appendError: String? = await Task.detached(priority: .userInitiated) {
                autoreleasepool { () -> String? in
                    guard let comma = dataURL.firstIndex(of: ","),
                          let jpeg = Data(base64Encoded: String(dataURL[dataURL.index(after: comma)...])),
                          let image = UIImage(data: jpeg),
                          let cg = image.cgImage,
                          let buffer = RenderEngine.pixelBuffer(
                              from: cg, width: cfg.width, height: cfg.height,
                              pool: adaptor.pixelBufferPool)
                    else {
                        return "frame \(frameIndex) gagal dibaca (dataURL \(dataURL.count) char, awal: \(dataURL.prefix(60)))"
                    }
                    let time = CMTime(value: CMTimeValue(frameIndex),
                                      timescale: CMTimeScale(cfg.fps))
                    if !adaptor.append(buffer, withPresentationTime: time) {
                        return writer.error?.localizedDescription ?? "append frame gagal"
                    }
                    return nil
                }
            }.value
            if let appendError {
                writer.cancelWriting()
                throw RenderError.writerFailed(appendError)
            }
            // Suplai audio sampai waktu frame ini supaya writer tidak macet.
            audio?.pump(until: Double(i + 1) / Double(cfg.fps))
            // Update UI di-throttle 250ms: @Published tiap frame bikin
            // SwiftUI re-render terus dan sentuhan terasa macet.
            let now = Date()
            if i == total - 1 || now.timeIntervalSince(lastUIUpdate) >= 0.25 {
                lastUIUpdate = now
                progress = Double(i + 1) / Double(total)
                statusText = "Render frame \(i + 1)/\(total)…"
            }
            // Beri main runloop kesempatan memproses sentuhan (batal)
            // minimal tiap ~50ms.
            if now.timeIntervalSince(lastYield) >= 0.05 {
                lastYield = now
                try? await Task.sleep(nanoseconds: 1_000_000)
            }
        }

        statusText = "Menyelesaikan file…"
        audio?.finish()
        videoInput.markAsFinished()
        await writer.finishWriting()
        guard writer.status == .completed else {
            throw RenderError.writerFailed(writer.error?.localizedDescription ?? "finishWriting gagal")
        }
        progress = 1
        statusText = "Selesai"
        return outURL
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

/// Baca audio (mp3/m4a/wav) sebagai PCM, tulis AAC ke writer,
/// dipotong sepanjang durasi video.
final class AudioMuxer {
    private let reader: AVAssetReader
    private let output: AVAssetReaderTrackOutput
    private let input: AVAssetWriterInput
    private let duration: Double
    private var pending: CMSampleBuffer?
    private var exhausted = false

    init(url: URL, writer: AVAssetWriter, duration: Double) throws {
        self.duration = duration
        let asset = AVURLAsset(url: url)
        guard let track = asset.tracks(withMediaType: .audio).first else {
            throw RenderError.writerFailed("track audio tidak ditemukan")
        }
        reader = try AVAssetReader(asset: asset)
        output = AVAssetReaderTrackOutput(track: track, outputSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 44100,
            AVNumberOfChannelsKey: 2,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
        ])
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else {
            throw RenderError.writerFailed("reader audio tidak bisa ditambahkan")
        }
        reader.add(output)
        input = AVAssetWriterInput(mediaType: .audio, outputSettings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC,
            AVSampleRateKey: 44100,
            AVNumberOfChannelsKey: 2,
            AVEncoderBitRateKey: 160_000,
        ])
        input.expectsMediaDataInRealTime = false
        guard writer.canAdd(input) else {
            throw RenderError.writerFailed("input audio tidak bisa ditambahkan")
        }
        writer.add(input)
    }

    func start() { reader.startReading() }

    /// Tulis sample audio yang waktunya <= `until` detik.
    func pump(until: Double) {
        while input.isReadyForMoreMediaData {
            if pending == nil && !exhausted {
                pending = output.copyNextSampleBuffer()
                if pending == nil { exhausted = true }
            }
            guard let sample = pending else { return }
            let pts = CMSampleBufferGetPresentationTimeStamp(sample).seconds
            if pts > until || pts >= duration {
                if pts >= duration { exhausted = true; pending = nil }
                return
            }
            if !input.append(sample) {
                exhausted = true
                pending = nil
                return
            }
            pending = nil
        }
    }

    func finish() {
        pump(until: duration)
        // Kuras sisa yang masih muat (audio lebih pendek dari video
        // dibiarkan berakhir lebih dulu, tanpa padding silence).
        while !exhausted && input.isReadyForMoreMediaData {
            pump(until: duration)
            if pending != nil { break }
        }
        input.markAsFinished()
        reader.cancelReading()
    }
}
