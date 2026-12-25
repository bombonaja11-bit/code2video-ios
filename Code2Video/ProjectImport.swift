import Foundation
import Compression

/// Proyek Remotion dari ZIP yang sudah dibundle Rust jadi satu JS.
struct ImportedProject {
    var name: String
    var bundleJS: String
    var audioURL: URL?
    var audioName: String?
}

enum ProjectImportError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self {
        case .message(let m): return m
        }
    }
}

private struct ZipEntry: Decodable {
    var name: String
    var method: Int
    var compressedSize: Int
    var size: Int
    var dataOffset: Int
}

enum ProjectImporter {
    /// Baca ZIP: daftar entry dari core Rust (c2v_zip_entries), ekstrak
    /// teks sumber + audio, lalu bundle lewat c2v_bundle_project.
    static func importZip(url: URL) throws -> ImportedProject {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let data = try Data(contentsOf: url)

        let json: String = data.withUnsafeBytes { raw in
            let ptr = raw.bindMemory(to: UInt8.self).baseAddress
            return String(cString: c2v_zip_entries(ptr, data.count))
        }
        if json.hasPrefix("ERR:") {
            throw ProjectImportError.message(String(json.dropFirst(4)))
        }
        let entries = try JSONDecoder().decode([ZipEntry].self, from: Data(json.utf8))

        // Akar proyek = folder yang mengandung src/index.ts(x)
        guard let indexEntry = entries.first(where: {
            $0.name.hasSuffix("src/index.ts") || $0.name.hasSuffix("src/index.tsx")
        }) else {
            throw ProjectImportError.message(
                "src/index.ts tidak ditemukan di ZIP. Ini bukan proyek Remotion?")
        }
        let rootPrefix = String(indexEntry.name.dropLast("src/index.ts".count))
            .replacingOccurrences(of: "src/index.tsx", with: "")
        let prefix = indexEntry.name.hasSuffix(".tsx")
            ? String(indexEntry.name.dropLast("src/index.tsx".count))
            : rootPrefix
        let projectName = prefix.split(separator: "/").last.map(String.init)
            ?? url.deletingPathExtension().lastPathComponent

        var manifest: [String: String] = [:]
        var audioURL: URL?
        var audioName: String?

        for entry in entries where entry.name.hasPrefix(prefix) && !entry.name.hasSuffix("/") {
            let rel = String(entry.name.dropFirst(prefix.count))
            let isSource = (rel.hasPrefix("src/")
                && (rel.hasSuffix(".ts") || rel.hasSuffix(".tsx")
                    || rel.hasSuffix(".js") || rel.hasSuffix(".jsx")
                    || rel.hasSuffix(".json")))
            let isAudio = rel.hasPrefix("public/")
                && (rel.hasSuffix(".mp3") || rel.hasSuffix(".m4a")
                    || rel.hasSuffix(".wav") || rel.hasSuffix(".aac"))
            guard isSource || isAudio else { continue }
            let raw = try extract(entry: entry, from: data)
            if isSource {
                manifest[rel] = String(decoding: raw, as: UTF8.self)
            } else if audioURL == nil {
                let tmp = FileManager.default.temporaryDirectory
                    .appendingPathComponent("c2v-audio-\(Int(Date().timeIntervalSince1970))")
                    .appendingPathExtension((rel as NSString).pathExtension)
                try raw.write(to: tmp)
                audioURL = tmp
                audioName = (rel as NSString).lastPathComponent
            }
        }

        let manifestData = try JSONSerialization.data(withJSONObject: manifest)
        let manifestJSON = String(decoding: manifestData, as: UTF8.self)
        let bundle = manifestJSON.withCString { String(cString: c2v_bundle_project($0)) }
        if bundle.hasPrefix("ERR:") {
            throw ProjectImportError.message(String(bundle.dropFirst(4)))
        }
        return ImportedProject(name: projectName, bundleJS: bundle,
                               audioURL: audioURL, audioName: audioName)
    }

    /// Ekstrak satu entry: stored disalin, deflate di-inflate.
    /// Catatan Compression framework: COMPRESSION_ZLIB di
    /// compression_decode_buffer mengharapkan stream DEFLATE mentah
    /// (tanpa header zlib 2 byte) — persis format method 8 di ZIP.
    private static func extract(entry: ZipEntry, from data: Data) throws -> Data {
        let start = entry.dataOffset
        let end = start + entry.compressedSize
        guard start >= 0, end <= data.count else {
            throw ProjectImportError.message("ZIP rusak: entry \(entry.name) di luar file")
        }
        let compressed = data.subdata(in: start..<end)
        if entry.method == 0 {
            return compressed
        }
        guard entry.method == 8 else {
            throw ProjectImportError.message(
                "Metode kompresi ZIP \(entry.method) tidak didukung (\(entry.name))")
        }
        var dst = Data(count: entry.size)
        let written: Int = dst.withUnsafeMutableBytes { dstRaw in
            compressed.withUnsafeBytes { srcRaw in
                compression_decode_buffer(
                    dstRaw.bindMemory(to: UInt8.self).baseAddress!, entry.size,
                    srcRaw.bindMemory(to: UInt8.self).baseAddress!, compressed.count,
                    nil, COMPRESSION_ZLIB)
            }
        }
        guard written == entry.size else {
            throw ProjectImportError.message("Gagal inflate \(entry.name)")
        }
        return dst
    }
}
