package com.xel.code2video

import android.content.Context
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.zip.Inflater

/**
 * Proyek Remotion dari ZIP yang sudah dibundle Rust jadi satu JS.
 * Cerminan `ImportedProject` di iOS (ProjectImport.swift).
 */
data class ImportedProject(
    val name: String,
    val bundleJS: String,
    /** File audio hasil ekstrak di cache, atau null. Var: format mesin
     * menggantinya dengan WAV mix hasil sintesis halaman. */
    var audioFile: File?,
    var audioName: String?,
    /**
     * Aset biner (gambar/font/audio/video) sebagai data URI untuk
     * `window.__assets`: `public/` berkunci nama file + path relatif +
     * path penuh, `src/` berkunci path penuh (mis. `src/a/logo.png`)
     * persis yang dicari `__assetValue` bundler.
     */
    val assets: Map<String, String>,
    /** Format mesin (video.json + scripts/mesin.js), bukan Remotion. */
    val isMesin: Boolean = false,
    /** Mix musik+SFX hasil sintesis halaman sudah diambil. */
    var mixFetched: Boolean = false,
)

/** Config komposisi dari `window.__getConfig()` (JSON). */
data class ProjectConfig(
    val id: String,
    val width: Int,
    val height: Int,
    val fps: Int,
    val durationInFrames: Int,
) {
    val durationSeconds: Double
        get() = durationInFrames.toDouble() / maxOf(fps, 1).toDouble()
}

private data class ZipEntry(
    val name: String,
    val method: Int,
    // Long, bukan Int: ukuran header ZIP64/zip-bomb >2 GB tidak boleh
    // terpotong jadi kecil saat parse lalu lolos cap ekstrak.
    val compressedSize: Long,
    val size: Long,
    val dataOffset: Long,
)

private data class AudioCandidate(
    val name: String,
    val rel: String,
    val entry: ZipEntry,
)

object ProjectImporter {

    // Batas anti zip-bomb/OOM. ZIP proyek sah (sumber + audio + gambar
    // public/) jauh di bawah ini; yang melewati batas ditolak dengan
    // pesan jelas, bukan crash OutOfMemoryError.
    /** Ukuran file ZIP maksimum yang diterima (byte). */
    const val MAX_ZIP_BYTES = 200 * 1024 * 1024
    private const val MAX_ENTRIES = 10_000
    private const val MAX_ENTRY_NAME_CHARS = 1_024
    /** Satu entry terekstrak maksimum (audio). */
    private const val MAX_ENTRY_BYTES = 64 * 1024 * 1024
    private const val MAX_SOURCE_BYTES = 32 * 1024 * 1024
    /** Satu aset biner (gambar/font/audio/video) maksimum di-embed. */
    private const val MAX_ASSET_BYTES = 32 * 1024 * 1024
    /** Total semua entry terekstrak dalam satu impor. */
    private const val MAX_TOTAL_EXTRACTED_BYTES = 192L * 1024 * 1024

    // Batas config komposisi, selaras Rust validate (sisi 16..4096,
    // fps 1..120, durasi maks 600 detik) + cap piksel ~4K supaya
    // bitmap frame + antrean encode tidak OOM di HP.
    const val MAX_DIMENSION = 4096
    const val MAX_PIXELS = 8_388_608L
    const val MAX_FPS = 120
    const val MAX_DURATION_SECONDS = 600L

    /** Anggaran total ekstrak satu impor; dipegang lokal per panggilan. */
    private class ExtractBudget {
        var usedBytes = 0L
        fun charge(bytes: Int, entryName: String) {
            usedBytes += bytes.toLong()
            if (usedBytes > MAX_TOTAL_EXTRACTED_BYTES) {
                throw IllegalStateException(
                    "Isi ZIP terlalu besar untuk diimpor " +
                        "(total ekstrak > ${MAX_TOTAL_EXTRACTED_BYTES / (1024 * 1024)} MB, " +
                        "terakhir $entryName). Kecilkan proyek/audio/gambar public/."
                )
            }
        }
    }

    private val indexNames = listOf(
        "src/index.ts", "src/index.tsx", "src/index.js",
        "src/index.jsx", "src/index.mjs",
    )
    private val sourceExts = listOf(
        ".ts", ".tsx", ".js", ".jsx", ".mjs", ".json",
        ".css", ".scss", ".sass", ".less", ".svg",
    )
    // caf/aiff (iOS) sengaja tidak ikut: MediaExtractor Android tidak
    // bisa men-decode-nya, jadi lebih baik tidak dipilih sama sekali.
    private val audioExts = listOf(".mp3", ".m4a", ".wav", ".aac", ".flac")
    // Aset biner yang di-embed ke __assets sebagai data URI:
    // gambar/font public/ (staticFile) DAN gambar/font/audio/video
    // src/ (import './logo.png' dll. — bundler me-resolve ke
    // __assetValue('src/...'), jadi file-nya wajib ada di __assets;
    // URL relatif gagal di halaman app).
    private val assetMimes = mapOf(
        ".png" to "image/png",
        ".jpg" to "image/jpeg",
        ".jpeg" to "image/jpeg",
        ".gif" to "image/gif",
        ".webp" to "image/webp",
        ".svg" to "image/svg+xml",
        ".avif" to "image/avif",
        ".ico" to "image/x-icon",
        ".ttf" to "font/ttf", ".otf" to "font/otf",
        ".woff" to "font/woff", ".woff2" to "font/woff2",
        ".eot" to "application/vnd.ms-fontobject",
        ".mp3" to "audio/mpeg", ".wav" to "audio/wav",
        ".m4a" to "audio/mp4", ".aac" to "audio/aac",
        ".ogg" to "audio/ogg", ".flac" to "audio/flac",
        ".mp4" to "video/mp4", ".webm" to "video/webm",
        ".mov" to "video/quicktime",
    )
    // Audio/video public/ ditangani native (mux/placeholder), bukan
    // __assets: jangan embed data URI raksasa yang tak dipakai.
    private val avExts = setOf(
        ".mp3", ".wav", ".m4a", ".aac", ".ogg", ".flac",
        ".mp4", ".webm", ".mov",
    )

    /**
     * Baca ZIP proyek Remotion: daftar entry dari core Rust
     * ([RustBridge.zipEntries]), ekstrak teks sumber + audio + gambar
     * `public/`, lalu bundle lewat [RustBridge.bundleProject].
     *
     * Berat (inflate + bundle): panggil dari background dispatcher,
     * bukan main thread. Kegagalan melempar [IllegalStateException]
     * dengan pesan siap tampil (Bahasa Indonesia).
     */
    fun importZip(context: Context, displayName: String, data: ByteArray): ImportedProject {
        if (data.size > MAX_ZIP_BYTES) {
            throw IllegalStateException(
                "ZIP terlalu besar (${data.size / (1024 * 1024)} MB, " +
                    "maks ${MAX_ZIP_BYTES / (1024 * 1024)} MB)"
            )
        }
        return try {
            importZipInternal(context, displayName, data)
        } catch (e: OutOfMemoryError) {
            // Bundle/base64 proyek besar bisa tetap OOM di HP RAM kecil
            // meski di bawah cap: jadikan error tampil, bukan crash.
            throw IllegalStateException(
                "Memori habis saat mengimpor ZIP; proyek terlalu besar " +
                    "untuk HP ini. Kecilkan audio/gambar public/ lalu coba lagi."
            )
        }
    }

    private fun importZipInternal(
        context: Context,
        displayName: String,
        data: ByteArray,
    ): ImportedProject {
        val budget = ExtractBudget()
        val json = RustBridge.zipEntries(data)
        if (json.startsWith("ERR:")) {
            throw IllegalStateException(json.substring(4))
        }
        val entries = parseEntries(json)

        // Akar proyek = folder terpendek yang mengandung src/index.*
        val candidates = entries
            .filter { entry ->
                !entry.name.contains("__MACOSX") &&
                    indexNames.any { entry.name.endsWith(it) }
            }
            .sortedBy { it.name.length }
        val indexEntry = candidates.firstOrNull()
            ?: return importMesin(context, displayName, entries, data, budget)
                ?: throw IllegalStateException(
                    "src/index.ts(x) tidak ditemukan di ZIP, dan bukan format " +
                        "mesin (video.json + scripts/mesin.js). Ini bukan proyek Remotion?"
                )
        val matched = indexNames.first { indexEntry.name.endsWith(it) }
        val prefix = indexEntry.name.dropLast(matched.length)
        val projectName = prefix.trimEnd('/').substringAfterLast('/')
            .ifEmpty { displayName.substringBeforeLast('.').ifEmpty { displayName } }

        val manifest = JSONObject()
        val assets = mutableMapOf<String, String>()
        val audioCandidates = mutableListOf<AudioCandidate>()

        for (entry in entries) {
            if (!entry.name.startsWith(prefix) || entry.name.endsWith("/")) continue
            val rel = entry.name.substring(prefix.length)
            if (rel.contains("__MACOSX") ||
                rel.startsWith("node_modules/") ||
                rel.contains("/node_modules/")
            ) {
                continue
            }
            val lower = rel.lowercase()
            val isSource = sourceExts.any { lower.endsWith(it) } &&
                !lower.endsWith("package.json") &&
                !lower.endsWith("package-lock.json") &&
                !lower.endsWith("tsconfig.json")
            val isAudio = rel.startsWith("public/") &&
                audioExts.any { lower.endsWith(it) }
            val assetExt = assetMimes.keys.firstOrNull { lower.endsWith(it) }
            val isAsset = assetExt != null &&
                (rel.startsWith("src/") ||
                    (rel.startsWith("public/") && assetExt !in avExts))
            if (!isSource && !isAudio && !isAsset) continue
            if (isAudio) {
                audioCandidates += AudioCandidate(
                    name = rel.substringAfterLast('/'),
                    rel = rel,
                    entry = entry,
                )
                continue
            }
            // Aset biner di atas cap dilewati tanpa diekstrak, bukan
            // menggagalkan impor; __assetValue nanti error jelas
            // menyebut path-nya bila memang diimpor proyek.
            if (isAsset && !isSource && entry.size > MAX_ASSET_BYTES) continue
            val raw = extract(
                entry, data, budget,
                if (isSource) MAX_SOURCE_BYTES else MAX_ASSET_BYTES,
            )
            if (isSource) {
                manifest.put(rel, String(raw, Charsets.UTF_8))
            }
            if (isAsset && assetExt != null && raw.size <= MAX_ASSET_BYTES) {
                val uri = "data:${assetMimes[assetExt]};base64," +
                    Base64.encodeToString(raw, Base64.NO_WRAP)
                // Kunci path penuh selalu: "src/a/logo.png" /
                // "public/a/logo.png" — dua file bernama sama di
                // folder berbeda tidak bertabrakan.
                assets[rel] = uri
                if (rel.startsWith("public/")) {
                    // Kunci lama staticFile: nama file + path relatif
                    // tanpa public/.
                    assets[rel.substringAfterLast('/')] = uri
                    assets[rel.substring("public/".length)] = uri
                }
            }
        }

        // Audio: utamakan audio.mp3, selain itu urutan nama pertama.
        audioCandidates.sortWith(
            compareBy<AudioCandidate>({ if (it.name == "audio.mp3") 0 else 1 }, { it.name })
        )
        var audioFile: File? = null
        var audioName: String? = null
        val chosen = audioCandidates.firstOrNull()
        if (chosen != null) {
            val raw = extract(chosen.entry, data, budget, MAX_ENTRY_BYTES)
            val ext = chosen.rel.substringAfterLast('.', "mp3")
                .lowercase().filter { it.isLetterOrDigit() }.ifEmpty { "mp3" }
            val tmp = File(
                context.cacheDir,
                "c2v-audio-${System.currentTimeMillis()}.$ext",
            )
            tmp.writeBytes(raw)
            audioFile = tmp
            audioName = chosen.name
        }

        val bundle = RustBridge.bundleProject(manifest.toString())
        if (bundle.startsWith("ERR:")) {
            audioFile?.delete()
            throw IllegalStateException(bundle.substring(4))
        }
        return ImportedProject(
            name = projectName,
            bundleJS = bundle,
            audioFile = audioFile,
            audioName = audioName,
            assets = assets,
        )
    }

    /**
     * Format mesin: video.json + scripts/mesin.js (+ assets/three.min.js,
     * assets/font.ttf, vo.mp3). Bundle = global spec/VO/font + three +
     * mesin.js + shim Rust. Null bila format ini tidak ada di ZIP.
     */
    private fun importMesin(
        context: Context,
        displayName: String,
        entries: List<ZipEntry>,
        data: ByteArray,
        budget: ExtractBudget,
    ): ImportedProject? {
        val names = entries.map { it.name }.filter { !it.contains("__MACOSX") }
        val prefix = names.mapNotNull { name ->
            if (!name.endsWith("video.json")) return@mapNotNull null
            val p = name.dropLast("video.json".length)
            if ((p.isEmpty() || p.endsWith("/")) &&
                names.contains(p + "scripts/mesin.js")
            ) p else null
        }.minByOrNull { it.length } ?: return null
        fun entry(rel: String): ZipEntry? =
            entries.firstOrNull { it.name == prefix + rel }
        val specEntry = entry("video.json") ?: return null
        val mesinEntry = entry("scripts/mesin.js") ?: return null
        val spec = String(extract(specEntry, data, budget, 4 * 1024 * 1024), Charsets.UTF_8)
        val cfgCheck = RustBridge.mesinConfig(spec, 0.0)
        if (cfgCheck.startsWith("ERR:")) {
            val msg = cfgCheck.substring(4)
            if (msg.contains("ukuran")) throw IllegalStateException(msg)
        }
        val mesinJS = String(extract(mesinEntry, data, budget, MAX_SOURCE_BYTES), Charsets.UTF_8)
        var threeJS = ""
        var vendorMarker = ""
        val threeEntry = entry("assets/three.min.js")
        if (threeEntry != null) {
            threeJS = String(extract(threeEntry, data, budget, 16 * 1024 * 1024), Charsets.UTF_8) + "\n"
        } else {
            vendorMarker = "/*c2v-three*/"
        }
        var fontB64 = "null"
        entry("assets/font.ttf")?.let {
            fontB64 = "\"" + Base64.encodeToString(extract(it, data, budget, MAX_ASSET_BYTES), Base64.NO_WRAP) + "\""
        }
        val voEntry = entry("vo.mp3") ?: entry("audio.mp3") ?: entries.firstOrNull {
            it.name.startsWith(prefix) &&
                !it.name.substring(prefix.length).contains("/") &&
                it.name.lowercase().endsWith(".mp3")
        }
        var audioFile: File? = null
        var audioName: String? = null
        var voB64 = "null"
        if (voEntry != null) {
            val raw = extract(voEntry, data, budget, MAX_SOURCE_BYTES)
            voB64 = "\"" + Base64.encodeToString(raw, Base64.NO_WRAP) + "\""
            val tmp = File(context.cacheDir, "c2v-vo-${System.currentTimeMillis()}.mp3")
            tmp.writeBytes(raw)
            audioFile = tmp
            audioName = voEntry.name.substringAfterLast('/')
        }
        // window.THREE dipasang DARI vendor (window.__THREE, dimuat
        // shell sebelum bundle ini) atau three.min.js lokal SEBELUM
        // mesin.js jalan: mesin.js memakai global THREE di top-level,
        // alias di shim (setelah mesin.js) datang terlambat.
        val threeAlias =
            "if(window.__THREE&&!window.THREE)window.THREE=window.__THREE;" +
                "if(window.THREE&&!window.__THREE)window.__THREE=window.THREE;\n"
        val bundle = vendorMarker +
            "window.__mesinSpec=" + spec.trim() +
            ";window.__mesinVoB64=" + voB64 +
            ";window.__mesinFontB64=" + fontB64 + ";\n" +
            threeJS + threeAlias + mesinJS + "\n" + RustBridge.mesinShimJs()
        val projectName = prefix.trimEnd('/').substringAfterLast('/')
            .ifEmpty { displayName.substringBeforeLast('.').ifEmpty { displayName } }
        return ImportedProject(
            name = projectName,
            bundleJS = bundle,
            audioFile = audioFile,
            audioName = audioName,
            assets = emptyMap(),
            isMesin = true,
        )
    }

    /**
     * Parse JSON config komposisi hasil eval [RustBridge.projectConfigJs].
     * String `"ERR:..."` diteruskan jadi [IllegalStateException] tanpa
     * awalan `ERR:`/`ERR:js:`.
     */
    fun parseConfig(json: String): ProjectConfig {
        if (json.startsWith("ERR:")) {
            throw IllegalStateException(stripErrPrefix(json))
        }
        val obj = try {
            JSONObject(json)
        } catch (e: Exception) {
            throw IllegalStateException("config komposisi tidak terbaca: ${e.message}")
        }
        // optLong + cek rentang sebelum toInt: optInt memotong nilai
        // >2^31 (mis. width 4294967296 jadi 0/kecil) dan bisa lolos.
        val width = obj.optLong("width", 0L)
        val height = obj.optLong("height", 0L)
        val fps = obj.optLong("fps", 0L)
        val frames = obj.optLong("durationInFrames", 0L)
        if (width !in 16..MAX_DIMENSION.toLong() ||
            height !in 16..MAX_DIMENSION.toLong() ||
            fps !in 1..MAX_FPS.toLong() ||
            frames !in 1..(MAX_FPS * MAX_DURATION_SECONDS)
        ) {
            throw IllegalStateException(
                "config komposisi di luar batas " +
                    "(${width}x$height @${fps}fps, $frames frame; " +
                    "sisi 16..$MAX_DIMENSION, fps maks $MAX_FPS, " +
                    "durasi maks $MAX_DURATION_SECONDS detik)"
            )
        }
        val config = ProjectConfig(
            id = obj.optString("id", "Episode"),
            width = width.toInt(),
            height = height.toInt(),
            fps = fps.toInt(),
            durationInFrames = frames.toInt(),
        )
        validateConfig(config)
        return config
    }

    /**
     * Cap resolusi/fps/durasi config (dipakai parseConfig dan ulang
     * di RenderEngine sebelum render, config bisa saja dibuat jalur
     * lain). Semua perkalian Long: width*height dan fps*durasi tidak
     * overflow Int.
     */
    fun validateConfig(config: ProjectConfig) {
        val pixels = config.width.toLong() * config.height.toLong()
        val maxFrames = config.fps.toLong() * MAX_DURATION_SECONDS
        if (config.width !in 16..MAX_DIMENSION ||
            config.height !in 16..MAX_DIMENSION ||
            pixels > MAX_PIXELS ||
            config.fps !in 1..MAX_FPS ||
            config.durationInFrames < 1 ||
            config.durationInFrames.toLong() > maxFrames
        ) {
            throw IllegalStateException(
                "config komposisi di luar batas " +
                    "(${config.width}x${config.height} @${config.fps}fps, " +
                    "${config.durationInFrames} frame; sisi maks " +
                    "$MAX_DIMENSION, piksel maks $MAX_PIXELS, fps maks " +
                    "$MAX_FPS, durasi maks $MAX_DURATION_SECONDS detik)"
            )
        }
    }

    /** `"ERR:js:<pesan>"` -> `"Error JavaScript: <pesan>"`, `"ERR:<pesan>"` -> pesan. */
    internal fun stripErrPrefix(text: String): String = when {
        text.startsWith("ERR:js:") -> "Error JavaScript: " + text.substring(7)
        text.startsWith("ERR:") -> text.substring(4)
        else -> text
    }

    private fun parseEntries(json: String): List<ZipEntry> {
        val array = try {
            JSONArray(json)
        } catch (e: Exception) {
            throw IllegalStateException("daftar isi ZIP tidak terbaca: ${e.message}")
        }
        if (array.length() > MAX_ENTRIES) {
            throw IllegalStateException(
                "ZIP berisi terlalu banyak file (${array.length()}, maks $MAX_ENTRIES)"
            )
        }
        val result = ArrayList<ZipEntry>(array.length())
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            val name = obj.optString("name", "")
            if (name.length > MAX_ENTRY_NAME_CHARS) {
                throw IllegalStateException("ZIP rusak: nama entry terlalu panjang")
            }
            result += ZipEntry(
                name = name,
                method = obj.optInt("method", -1),
                compressedSize = obj.optLong("compressedSize", 0L),
                size = obj.optLong("size", 0L),
                dataOffset = obj.optLong("dataOffset", -1L),
            )
        }
        return result
    }

    /**
     * Ekstrak satu entry: stored disalin, deflate di-inflate (raw,
     * tanpa header zlib). Ukuran deklarasi header dicek terhadap
     * [maxBytes] dan anggaran total SEBELUM alokasi, dan hasil
     * inflate tidak boleh melebihi ukuran deklarasi (header bohong
     * khas zip-bomb ditolak, bukan dipotong diam-diam).
     */
    private fun extract(
        entry: ZipEntry,
        data: ByteArray,
        budget: ExtractBudget,
        maxBytes: Int,
    ): ByteArray {
        if (entry.size < 0L || entry.compressedSize < 0L || entry.dataOffset < 0L) {
            throw IllegalStateException("ZIP rusak: ukuran/offset entry ${entry.name} negatif")
        }
        if (entry.size > maxBytes.toLong()) {
            throw IllegalStateException(
                "File ${entry.name} di ZIP terlalu besar " +
                    "(${entry.size / (1024 * 1024)} MB, maks ${maxBytes / (1024 * 1024)} MB)"
            )
        }
        val end = entry.dataOffset + entry.compressedSize
        if (end < entry.dataOffset || end > data.size.toLong()) {
            throw IllegalStateException("ZIP rusak: entry ${entry.name} di luar file")
        }
        budget.charge(entry.size.toInt(), entry.name)
        val start = entry.dataOffset.toInt()
        if (entry.method == 0) {
            if (entry.compressedSize != entry.size) {
                throw IllegalStateException(
                    "ZIP rusak: entry stored ${entry.name} ukuran tidak konsisten"
                )
            }
            return data.copyOfRange(start, end.toInt())
        }
        if (entry.method != 8) {
            val methodName = when (entry.method) {
                12 -> "bzip2"
                14 -> "LZMA"
                93 -> "zstd"
                9 -> "deflate64"
                else -> "metode ${entry.method}"
            }
            throw IllegalStateException(
                "ZIP memakai kompresi $methodName yang belum didukung " +
                    "(${entry.name}); buat ulang ZIP dengan deflate biasa"
            )
        }
        val size = entry.size.toInt()
        if (size == 0) return ByteArray(0)
        val out = ByteArray(size)
        val inflater = Inflater(true)
        try {
            inflater.setInput(data, start, entry.compressedSize.toInt())
            var written = 0
            while (written < size) {
                val n = inflater.inflate(out, written, size - written)
                if (n <= 0) break
                written += n
            }
            if (written != size) {
                throw IllegalStateException("Gagal inflate ${entry.name}")
            }
            // Stream masih punya output setelah ukuran deklarasi =
            // header bohong; tolak alih-alih menerima potongan.
            if (!inflater.finished() && inflater.inflate(ByteArray(1)) > 0) {
                throw IllegalStateException(
                    "ZIP rusak: isi ${entry.name} lebih besar dari ukuran deklarasinya"
                )
            }
            return out
        } catch (e: IllegalStateException) {
            throw e
        } catch (e: Exception) {
            throw IllegalStateException("Gagal inflate ${entry.name}: ${e.message}")
        } finally {
            inflater.end()
        }
    }
}
