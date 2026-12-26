import Foundation

/// Bahasa antarmuka: Indonesia (default) dan Inggris.
/// Pilihan disimpan di UserDefaults lewat @AppStorage("appLanguage")
/// di ContentView; helper di sini membaca kunci yang sama supaya
/// pesan status/error dari engine juga bisa diterjemahkan saat tampil.
enum Lang: String, CaseIterable {
    case id
    case en

    var label: String {
        switch self {
        case .id: return "ID"
        case .en: return "EN"
        }
    }

    var fullName: String {
        switch self {
        case .id: return "Bahasa Indonesia"
        case .en: return "English"
        }
    }
}

enum L10n {
    static let storageKey = "appLanguage"

    static var current: Lang {
        Lang(rawValue: UserDefaults.standard.string(forKey: storageKey) ?? "id") ?? .id
    }

    /// Pilih string sesuai bahasa aktif.
    static func t(_ id: String, _ en: String, lang: Lang? = nil) -> String {
        (lang ?? current) == .en ? en : id
    }

    /// Terjemahkan pesan status/error umum dari engine (Renderer,
    /// ProjectRenderer, ProjectImport) yang ditulis berbahasa Indonesia.
    /// Pola yang dikenal diganti; sisanya (nama file, pesan JS, angka)
    /// dibiarkan apa adanya.
    static func mapStatus(_ text: String, lang: Lang? = nil) -> String {
        guard (lang ?? current) == .en else { return text }
        var s = text
        let pairs: [(String, String)] = [
            ("Menyiapkan canvas…", "Preparing canvas…"),
            ("Menyelesaikan file…", "Finishing file…"),
            ("Menggabungkan audio…", "Merging audio…"),
            ("Selesai (tanpa audio)", "Done (no audio)"),
            ("Selesai", "Done"),
            ("Render frame", "Rendering frame"),
            ("Render dibatalkan.", "Render cancelled."),
            ("Kode tidak punya <canvas id=\"c\">. Tambahkan canvas itu di HTML kamu.",
             "Your code has no <canvas id=\"c\">. Add that canvas to your HTML."),
            ("Fungsi renderFrame(t, frame, fps) tidak ditemukan. Kode harus mendefinisikan fungsi itu.",
             "renderFrame(t, frame, fps) function not found. Your code must define it."),
            ("Error JavaScript:", "JavaScript error:"),
            ("Frame gagal dibaca dari canvas.", "Could not read a frame from the canvas."),
            ("Gagal menulis video:", "Failed to write video:"),
            ("parameter render tidak valid", "invalid render parameters"),
            ("input video tidak bisa ditambahkan", "could not add video input"),
            ("input audio tidak bisa ditambahkan", "could not add audio input"),
            ("input mux tidak bisa ditambahkan", "could not add mux input"),
            ("reader video tidak bisa ditambahkan", "could not add video reader"),
            ("reader audio tidak bisa ditambahkan", "could not add audio reader"),
            ("startWriting gagal", "startWriting failed"),
            ("finishWriting gagal", "finishWriting failed"),
            ("append frame gagal", "appending frame failed"),
            ("append video mux gagal", "appending mux video failed"),
            ("append audio mux gagal", "appending mux audio failed"),
            ("writer macet >10 detik di frame", "writer stalled >10 seconds at frame"),
            ("mux audio macet >10 detik", "audio mux stalled >10 seconds"),
            ("mux startWriting gagal", "mux startWriting failed"),
            ("reader mux gagal mulai", "mux reader failed to start"),
            ("config komposisi tidak terbaca", "composition config could not be read"),
            ("proyek belum dimuat", "project not loaded yet"),
            ("track video hasil render tidak ditemukan", "rendered video track not found"),
            ("track audio tidak ditemukan", "audio track not found"),
            ("Audio gagal di-mux", "Audio mux failed"),
            ("video tanpa suara", "video has no sound"),
            ("src/index.ts(x) tidak ditemukan di ZIP. Ini bukan proyek Remotion?",
             "src/index.ts(x) not found in the ZIP. Is this a Remotion project?"),
            ("ZIP rusak: entry", "Corrupt ZIP: entry"),
            ("di luar file", "is outside the file"),
            ("ZIP memakai kompresi", "ZIP uses"),
            ("yang belum didukung", "compression, which is not supported yet"),
            ("buat ulang ZIP dengan deflate biasa", "re-create the ZIP with plain deflate"),
            ("Gagal inflate", "Failed to inflate"),
            ("metode", "method"),
            ("mengembalikan", "returned"),
            ("dari WKWebView", "from WKWebView"),
            ("gagal dibaca (dataURL", "could not be read (dataURL"),
            ("char, awal:", "chars, starts with:"),
            ("config tidak valid", "invalid config"),
            ("harus antara", "must be between"),
            ("harus genap untuk H.264", "must be even for H.264"),
            ("ubah ukuran komposisi jadi genap", "make the composition size even"),
            ("terlalu besar (maks setara", "too large (max equivalent to"),
            ("harus minimal 1", "must be at least 1"),
            ("melebihi batas 1 jam", "exceeds the 1-hour limit"),
            ("tidak selesai dalam", "did not finish within"),
            ("halaman tidak selesai dimuat dalam", "page did not finish loading within"),
            ("proses web WKWebView berhenti", "WKWebView web process terminated"),
            ("memori penuh?", "out of memory?"),
            ("coba lagi atau turunkan resolusi", "try again or lower the resolution"),
            ("render lain masih berjalan", "another render is already running"),
            ("render masih berjalan", "a render is still running"),
            ("proyek lain masih dimuat", "another project is still loading"),
            ("proyek masih dimuat", "project is still loading"),
            ("finishWriting macet", "finishWriting stalled"),
            ("konversi frame", "frame conversion"),
            ("gagal dibaca:", "could not be read:"),
            ("dimensi frame capture", "capture frame dimensions"),
            ("tidak sama dengan config", "do not match the config"),
            ("canvas komposisi harus persis ukuran config",
             "the composition canvas must be exactly the config size"),
            ("mux audio tidak selesai dalam 10 menit", "audio mux did not finish within 10 minutes"),
            ("ZIP terlalu besar", "ZIP too large"),
            ("kode sumber proyek terlalu besar", "project source code too large"),
            ("aset public/ terlalu besar", "public/ assets too large"),
            ("detik", "seconds"),
            ("tidak diketahui", "unknown"),
        ]
        for (from, to) in pairs {
            s = s.replacingOccurrences(of: from, with: to)
        }
        return s
    }
}
