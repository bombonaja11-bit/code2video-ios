import Foundation
import WebKit
import AVFoundation
import UIKit
import CoreVideo
import Metal
import CoreImage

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

@MainActor
final class RenderEngine: ObservableObject {
    @Published var isRendering = false
    @Published var progress: Double = 0
    @Published var statusText: String = ""

    private var cancelRequested = false
    private var webView: WKWebView?
    private var loadContinuation: CheckedContinuation<Void, Error>?
    private var navDelegate: LoadDelegate?

    func cancel() {
        cancelRequested = true
    }

    /// Render HTML deterministik jadi MP4 H.264. Mengembalikan URL file hasil.
    func render(html: String, width: Int, height: Int, fps: Int, duration: Double) async throws -> URL {
        isRendering = true
        cancelRequested = false
        progress = 0
        statusText = "Menyiapkan canvas…"
        defer {
            isRendering = false
            webView = nil
            navDelegate = nil
        }

        // Rencana render dihitung core Rust (validasi + jumlah frame).
        let valid = c2v_validate(UInt32(width), UInt32(height), UInt32(fps), duration)
        guard valid == C2V_OK else {
            throw RenderError.writerFailed("parameter render tidak valid (kode \(valid))")
        }
        let totalFrames = Int(c2v_frame_count(duration, UInt32(fps)))

        // WebView offscreen; ukuran CSS kecil saja, canvas internal tetap resolusi penuh.
        let scale = 360.0 / Double(width)
        let frame = CGRect(x: 0, y: 0,
                           width: 360,
                           height: max(120, Double(height) * scale))
        let config = WKWebViewConfiguration()
        let wv = WKWebView(frame: frame, configuration: config)
        wv.isOpaque = true
        wv.backgroundColor = .black
        webView = wv

        let delegate = LoadDelegate { [weak self] result in
            guard let self = self, let cont = self.loadContinuation else { return }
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

        // File output sementara
        let outURL = FileManager.default.temporaryDirectory
            .appendingPathComponent("code2video-\(Int(Date().timeIntervalSince1970)).mp4")
        try? FileManager.default.removeItem(at: outURL)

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
        var pending: (Int, Task<CVPixelBuffer?, Never>)?

        for i in 0..<totalFrames {
            if cancelRequested {
                writer.cancelWriting()
                try? FileManager.default.removeItem(at: outURL)
                throw RenderError.cancelled
            }
            // Script capture dibangun core Rust; pointer-nya hanya valid
            // sampai panggilan berikutnya, jadi langsung disalin ke String.
            let t = c2v_frame_time(UInt32(i), UInt32(fps))
            let js = String(cString: c2v_capture_js(
                UInt32(width), UInt32(height), t, UInt32(i), UInt32(fps)
            ))
            let result: Any?
            do {
                result = try await wv.evaluateJavaScript(js)
            } catch {
                writer.cancelWriting()
                throw RenderError.jsError(error.localizedDescription)
            }
            guard let dataURL = result as? String else {
                writer.cancelWriting()
                throw RenderError.badFrame
            }
            if dataURL == "ERR:no-canvas" {
                writer.cancelWriting()
                throw RenderError.noCanvas
            }
            if dataURL == "ERR:no-renderFrame" {
                writer.cancelWriting()
                throw RenderError.noRenderFrame
            }
            if dataURL.hasPrefix("ERR:js:") {
                writer.cancelWriting()
                throw RenderError.jsError(String(dataURL.dropFirst(7)))
            }
            guard let comma = dataURL.firstIndex(of: ","),
                  let pngData = Data(base64Encoded: String(dataURL[dataURL.index(after: comma)...]))
            else {
                writer.cancelWriting()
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
                let waitStart = Date()
                while !input.isReadyForMoreMediaData {
                    if cancelRequested {
                        writer.cancelWriting()
                        try? FileManager.default.removeItem(at: outURL)
                        throw RenderError.cancelled
                    }
                    if Date().timeIntervalSince(waitStart) > 10 {
                        writer.cancelWriting()
                        try? FileManager.default.removeItem(at: outURL)
                        throw RenderError.writerFailed(
                            "writer macet >10 detik di frame \(pending.0) (status \(writer.status.rawValue): \(writer.error?.localizedDescription ?? "-"))")
                    }
                    try await Task.sleep(nanoseconds: 5_000_000)
                }
                guard let buffer = await pending.1.value else {
                    writer.cancelWriting()
                    throw RenderError.badFrame
                }
                let time = CMTime(value: CMTimeValue(pending.0), timescale: CMTimeScale(fps))
                if !adaptor.append(buffer, withPresentationTime: time) {
                    writer.cancelWriting()
                    throw RenderError.writerFailed(writer.error?.localizedDescription ?? "append frame gagal")
                }
            }
            pending = (frameIndex, conversion)

            progress = Double(i + 1) / Double(totalFrames)
            if i % 5 == 0 || i == totalFrames - 1 {
                statusText = "Render frame \(i + 1)/\(totalFrames)…"
            }
        }

        if let pending {
            while !input.isReadyForMoreMediaData {
                try await Task.sleep(nanoseconds: 5_000_000)
            }
            guard let buffer = await pending.1.value else {
                writer.cancelWriting()
                throw RenderError.badFrame
            }
            let time = CMTime(value: CMTimeValue(pending.0), timescale: CMTimeScale(fps))
            if !adaptor.append(buffer, withPresentationTime: time) {
                writer.cancelWriting()
                throw RenderError.writerFailed(writer.error?.localizedDescription ?? "append frame gagal")
            }
        }
        statusText = "Menyelesaikan file…"
        input.markAsFinished()
        await writer.finishWriting()
        if writer.status != .completed {
            throw RenderError.writerFailed(writer.error?.localizedDescription ?? "finishWriting gagal")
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

        // Tanpa flip: CGImage digambar tegak di koordinat konteks
        // (origin bawah-kiri), dan baris memori 0 buffer = atas konteks,
        // jadi baris 0 = atas gambar — persis yang H.264 harapkan.
        // Flip translate/scale -1 di sini bikin video terbalik vertikal.
        context.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
        return pixelBuffer
    }
}

/// Konversi frame capture (JPEG/PNG dataURL dari WKWebView) ke
/// CVPixelBuffer BGRA untuk AVAssetWriter, di GPU lewat Metal.
///
/// Jalur utama: CIImage(data:) -> skala (bila perlu) ->
/// CIContext(mtlDevice:) render langsung ke pixel buffer pool writer
/// yang Metal-compatible (IOSurface). Decode + skala + konversi warna
/// dikerjakan GPU, bukan CGContext CPU seperti sebelumnya.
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
           let buffer {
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

    /// Frame capture -> pixel buffer siap append. nil = frame rusak.
    func pixelBuffer(fromImageData data: Data, width: Int, height: Int,
                     pool: CVPixelBufferPool?, frameIndex: Int = 0) -> CVPixelBuffer? {
        let useMetal = mode == "metal" || (mode == "hybrid" && frameIndex % 2 == 0)
        if useMetal, let ciContext, let commandQueue,
           let image = CIImage(data: data),
           image.extent.width > 0, image.extent.height > 0,
           let buffer = makeBuffer(width: width, height: height, pool: pool) {
            // Skala ke ukuran output bila capture beda ukuran
            // (biasanya persis sama; transform identitas dilewati).
            var scaled = image
            let sx = CGFloat(width) / image.extent.width
            let sy = CGFloat(height) / image.extent.height
            if abs(sx - 1) > 0.001 || abs(sy - 1) > 0.001 {
                scaled = image.transformed(by: CGAffineTransform(scaleX: sx, y: sy))
            }
            // Render GPU ke buffer writer. Command buffer eksplisit
            // supaya selesai (waitUntilCompleted) sebelum append —
            // adaptor tidak boleh menerima buffer yang masih ditulis GPU.
            if let commandBuffer = commandQueue.makeCommandBuffer() {
                ciContext.render(scaled, to: buffer,
                                 bounds: CGRect(x: 0, y: 0, width: width, height: height),
                                 colorSpace: colorSpace)
                commandBuffer.commit()
                commandBuffer.waitUntilCompleted()
                if commandBuffer.error == nil {
                    return buffer
                }
            }
            // Metal gagal di tengah: jatuh ke CPU di bawah.
        }
        // Fallback CPU (perilaku lama persis).
        guard let uiImage = UIImage(data: data), let cg = uiImage.cgImage else {
            return nil
        }
        return RenderEngine.cpuPixelBuffer(from: cg, width: width, height: height, pool: pool)
    }
}

internal final class LoadDelegate: NSObject, WKNavigationDelegate {
    private let completion: (Result<Void, Error>) -> Void
    private var finished = false

    init(completion: @escaping (Result<Void, Error>) -> Void) {
        self.completion = completion
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        if finished { return }
        finished = true
        completion(.success(()))
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        if finished { return }
        finished = true
        completion(.failure(error))
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        if finished { return }
        finished = true
        completion(.failure(error))
    }
}
