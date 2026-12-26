import Foundation
import Compression

/// Proyek Remotion dari ZIP yang sudah dibundle Rust jadi satu JS.
struct ImportedProject {
    var name: String
    var bundleJS: String
    var audioURL: URL?
    var audioName: String?
    /// Gambar public/ sebagai data URI, kunci nama file + path relatif.
    var assets: [String: String] = [:]
    /// Format mesin (video.json + scripts/mesin.js), bukan Remotion.
    var isMesin: Bool = false
    /// Mix musik+SFX hasil sintesis halaman sudah diambil jadi audioURL.
    var mixFetched: Bool = false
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

        // Akar proyek = folder yang mengandung src/index.*
        let indexNames = ["src/index.ts", "src/index.tsx", "src/index.js",
                          "src/index.jsx", "src/index.mjs"]
        let candidates = entries.filter { e in
            !e.name.contains("__MACOSX")
                && indexNames.contains(where: { e.name.hasSuffix($0) })
        }.sorted { $0.name.count < $1.name.count }
        guard let indexEntry = candidates.first,
              let matched = indexNames.first(where: { indexEntry.name.hasSuffix($0) })
        else {
            // Bukan Remotion: coba format mesin (video.json +
            // scripts/mesin.js) sebelum menyerah.
            if let mesin = try importMesin(url: url, entries: entries, data: data) {
                return mesin
            }
            throw ProjectImportError.message(
                "src/index.ts(x) tidak ditemukan di ZIP, dan bukan format mesin (video.json + scripts/mesin.js). Ini bukan proyek Remotion?")
        }
        let prefix = String(indexEntry.name.dropLast(matched.count))
        let projectName = prefix.split(separator: "/").last.map(String.init)
            ?? url.deletingPathExtension().lastPathComponent

        var manifest: [String: String] = [:]
        var assets: [String: String] = [:]
        var audioCandidates: [(name: String, rel: String, entry: ZipEntry)] = []
        let sourceExts = [".ts", ".tsx", ".js", ".jsx", ".mjs", ".json",
                          ".css", ".scss", ".sass", ".less", ".svg"]
        let audioExts = [".mp3", ".m4a", ".wav", ".aac", ".flac", ".caf", ".aiff"]
        let imageMimes: [String: String] = [
            ".png": "image/png", ".jpg": "image/jpeg", ".jpeg": "image/jpeg",
            ".gif": "image/gif", ".webp": "image/webp", ".svg": "image/svg+xml",
            ".avif": "image/avif",
            // Font public/ juga aset: staticFile('font.ttf') harus
            // jadi data URI, URL relatif gagal di halaman app.
            ".ttf": "font/ttf", ".otf": "font/otf",
            ".woff": "font/woff", ".woff2": "font/woff2",
        ]

        for entry in entries where entry.name.hasPrefix(prefix) && !entry.name.hasSuffix("/") {
            let rel = String(entry.name.dropFirst(prefix.count))
            if rel.contains("__MACOSX") || rel.hasPrefix("node_modules/")
                || rel.contains("/node_modules/") { continue }
            let lower = rel.lowercased()
            let isSource = sourceExts.contains(where: { lower.hasSuffix($0) })
                && !lower.hasSuffix("package.json")
                && !lower.hasSuffix("package-lock.json")
                && !lower.hasSuffix("tsconfig.json")
            let isAudio = rel.hasPrefix("public/")
                && audioExts.contains(where: { lower.hasSuffix($0) })
            let imageExt = imageMimes.keys.first(where: { lower.hasSuffix($0) })
            let isImage = rel.hasPrefix("public/") && imageExt != nil
            guard isSource || isAudio || isImage else { continue }
            if isAudio {
                audioCandidates.append(((rel as NSString).lastPathComponent, rel, entry))
                continue
            }
            let raw = try extract(entry: entry, from: data)
            if isSource {
                manifest[rel] = String(decoding: raw, as: UTF8.self)
            }
            if isImage, let ext = imageExt, raw.count <= 8 * 1024 * 1024 {
                let uri = "data:\(imageMimes[ext]!);base64,\(raw.base64EncodedString())"
                assets[(rel as NSString).lastPathComponent] = uri
                assets[String(rel.dropFirst("public/".count))] = uri
            }
        }
        // Audio: utamakan audio.mp3, selain itu urutan nama pertama.
        audioCandidates.sort {
            ($0.name == "audio.mp3" ? 0 : 1, $0.name) < ($1.name == "audio.mp3" ? 0 : 1, $1.name)
        }
        var audioURL: URL?
        var audioName: String?
        if let chosen = audioCandidates.first {
            let raw = try extract(entry: chosen.entry, from: data)
            let tmp = FileManager.default.temporaryDirectory
                .appendingPathComponent("c2v-audio-\(Int(Date().timeIntervalSince1970))")
                .appendingPathExtension((chosen.rel as NSString).pathExtension)
            try raw.write(to: tmp)
            audioURL = tmp
            audioName = chosen.name
        }

        let manifestData = try JSONSerialization.data(withJSONObject: manifest)
        let manifestJSON = String(decoding: manifestData, as: UTF8.self)
        let bundle = manifestJSON.withCString { String(cString: c2v_bundle_project($0)) }
        if bundle.hasPrefix("ERR:") {
            throw ProjectImportError.message(String(bundle.dropFirst(4)))
        }
        return ImportedProject(name: projectName, bundleJS: bundle,
                               audioURL: audioURL, audioName: audioName,
                               assets: assets)
    }

    /// Format mesin: video.json + scripts/mesin.js (+ assets/three.min.js,
    /// assets/font.ttf, vo.mp3). Bundle = global spec/VO/font + three +
    /// mesin.js + shim Rust (__getConfig/__capture/__setFrame, sintesis
    /// musik+SFX jadi WAV yang diambil ProjectEngine).
    /// Mengembalikan nil bila format ini tidak ada di ZIP.
    private static func importMesin(url: URL, entries: [ZipEntry],
                                    data: Data) throws -> ImportedProject? {
        let names = entries.map(\.name).filter { !$0.contains("__MACOSX") }
        let prefixes = names.compactMap { name -> String? in
            guard name.hasSuffix("video.json") else { return nil }
            let prefix = String(name.dropLast("video.json".count))
            guard prefix.isEmpty || prefix.hasSuffix("/") else { return nil }
            return names.contains(prefix + "scripts/mesin.js") ? prefix : nil
        }.sorted { $0.count < $1.count }
        guard let prefix = prefixes.first else { return nil }
        func entry(_ rel: String) -> ZipEntry? {
            entries.first { $0.name == prefix + rel }
        }
        guard let specEntry = entry("video.json"),
              let mesinEntry = entry("scripts/mesin.js") else { return nil }
        let spec = String(decoding: try extract(entry: specEntry, from: data),
                          as: UTF8.self)
        // Validasi ukuran/durasi sejak impor (pesan jelas, bukan gagal render).
        let cfgCheck = spec.withCString {
            String(cString: c2v_mesin_config($0, 0))
        }
        if cfgCheck.hasPrefix("ERR:") {
            // Durasi mungkin hanya dari vo.mp3; ukuran tetap wajib valid.
            let msg = String(cfgCheck.dropFirst(4))
            if msg.contains("ukuran") {
                throw ProjectImportError.message(msg)
            }
        }
        let mesinJS = String(decoding: try extract(entry: mesinEntry, from: data),
                             as: UTF8.self)
        var threeJS = ""
        var vendorMarker = ""
        if let threeEntry = entry("assets/three.min.js") {
            threeJS = String(decoding: try extract(entry: threeEntry, from: data),
                             as: UTF8.self) + "\n"
        } else {
            // Pakai vendor three bawaan app lewat penanda shell.
            vendorMarker = "/*c2v-three*/"
        }
        var fontB64 = "null"
        if let fontEntry = entry("assets/font.ttf") {
            fontB64 = "\"" + (try extract(entry: fontEntry, from: data))
                .base64EncodedString() + "\""
        }
        // VO: vo.mp3 di akar proyek, cadangan audio.mp3 / mp3 pertama.
        let voEntry = entry("vo.mp3") ?? entry("audio.mp3") ?? entries.first {
            $0.name.hasPrefix(prefix) && !$0.name.dropFirst(prefix.count).contains("/")
                && $0.name.lowercased().hasSuffix(".mp3")
        }
        var audioURL: URL?
        var audioName: String?
        var voB64 = "null"
        if let voEntry {
            let raw = try extract(entry: voEntry, from: data)
            voB64 = "\"" + raw.base64EncodedString() + "\""
            let tmp = FileManager.default.temporaryDirectory
                .appendingPathComponent("c2v-vo-\(Int(Date().timeIntervalSince1970)).mp3")
            try raw.write(to: tmp)
            audioURL = tmp
            audioName = (voEntry.name as NSString).lastPathComponent
        }
        let specJSON = spec.trimmingCharacters(in: .whitespacesAndNewlines)
        let shim = String(cString: c2v_mesin_shim_js())
        let bundle = vendorMarker
            + "window.__mesinSpec=\(specJSON);window.__mesinVoB64=\(voB64);"
            + "window.__mesinFontB64=\(fontB64);\n"
            + threeJS + mesinJS + "\n" + shim
        let projectName = prefix.split(separator: "/").last.map(String.init)
            ?? url.deletingPathExtension().lastPathComponent
        return ImportedProject(name: projectName, bundleJS: bundle,
                               audioURL: audioURL, audioName: audioName,
                               assets: [:], isMesin: true)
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
            let methodName: String
            switch entry.method {
            case 12: methodName = "bzip2"
            case 14: methodName = "LZMA"
            case 93: methodName = "zstd"
            case 9: methodName = "deflate64"
            default: methodName = "metode \(entry.method)"
            }
            throw ProjectImportError.message(
                "ZIP memakai kompresi \(methodName) yang belum didukung (\(entry.name)); buat ulang ZIP dengan deflate biasa")
        }
        if entry.size == 0 { return Data() }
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
