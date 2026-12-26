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
    /** Gambar `public/` sebagai data URI, kunci nama file + path relatif. */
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
    val compressedSize: Int,
    val size: Int,
    val dataOffset: Int,
)

private data class AudioCandidate(
    val name: String,
    val rel: String,
    val entry: ZipEntry,
)

object ProjectImporter {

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
    private val imageMimes = mapOf(
        ".png" to "image/png",
        ".jpg" to "image/jpeg",
        ".jpeg" to "image/jpeg",
        ".gif" to "image/gif",
        ".webp" to "image/webp",
        ".svg" to "image/svg+xml",
        ".avif" to "image/avif",
        // Font public/ juga aset: staticFile('font.ttf') harus jadi
        // data URI, URL relatif gagal di halaman app.
        ".ttf" to "font/ttf", ".otf" to "font/otf",
        ".woff" to "font/woff", ".woff2" to "font/woff2",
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
            ?: return importMesin(context, displayName, entries, data)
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
            val imageExt = imageMimes.keys.firstOrNull { lower.endsWith(it) }
            val isImage = rel.startsWith("public/") && imageExt != null
            if (!isSource && !isAudio && !isImage) continue
            if (isAudio) {
                audioCandidates += AudioCandidate(
                    name = rel.substringAfterLast('/'),
                    rel = rel,
                    entry = entry,
                )
                continue
            }
            val raw = extract(entry, data)
            if (isSource) {
                manifest.put(rel, String(raw, Charsets.UTF_8))
            }
            if (isImage && imageExt != null && raw.size <= 8 * 1024 * 1024) {
                val uri = "data:${imageMimes[imageExt]};base64," +
                    Base64.encodeToString(raw, Base64.NO_WRAP)
                assets[rel.substringAfterLast('/')] = uri
                assets[rel.substring("public/".length)] = uri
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
            val raw = extract(chosen.entry, data)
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
        val spec = String(extract(specEntry, data), Charsets.UTF_8)
        val cfgCheck = RustBridge.mesinConfig(spec, 0.0)
        if (cfgCheck.startsWith("ERR:")) {
            val msg = cfgCheck.substring(4)
            if (msg.contains("ukuran")) throw IllegalStateException(msg)
        }
        val mesinJS = String(extract(mesinEntry, data), Charsets.UTF_8)
        var threeJS = ""
        var vendorMarker = ""
        val threeEntry = entry("assets/three.min.js")
        if (threeEntry != null) {
            threeJS = String(extract(threeEntry, data), Charsets.UTF_8) + "\n"
        } else {
            vendorMarker = "/*c2v-three*/"
        }
        var fontB64 = "null"
        entry("assets/font.ttf")?.let {
            fontB64 = "\"" + Base64.encodeToString(extract(it, data), Base64.NO_WRAP) + "\""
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
            val raw = extract(voEntry, data)
            voB64 = "\"" + Base64.encodeToString(raw, Base64.NO_WRAP) + "\""
            val tmp = File(context.cacheDir, "c2v-vo-${System.currentTimeMillis()}.mp3")
            tmp.writeBytes(raw)
            audioFile = tmp
            audioName = voEntry.name.substringAfterLast('/')
        }
        val bundle = vendorMarker +
            "window.__mesinSpec=" + spec.trim() +
            ";window.__mesinVoB64=" + voB64 +
            ";window.__mesinFontB64=" + fontB64 + ";\n" +
            threeJS + mesinJS + "\n" + RustBridge.mesinShimJs()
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
        val config = ProjectConfig(
            id = obj.optString("id", "Episode"),
            width = obj.optInt("width", 0),
            height = obj.optInt("height", 0),
            fps = obj.optInt("fps", 0),
            durationInFrames = obj.optInt("durationInFrames", 0),
        )
        if (config.width <= 0 || config.height <= 0 ||
            config.fps <= 0 || config.durationInFrames <= 0
        ) {
            throw IllegalStateException(
                "config komposisi tidak valid " +
                    "(${config.width}x${config.height} @${config.fps}fps, " +
                    "${config.durationInFrames} frame)"
            )
        }
        return config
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
        val result = ArrayList<ZipEntry>(array.length())
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            result += ZipEntry(
                name = obj.optString("name", ""),
                method = obj.optInt("method", -1),
                compressedSize = obj.optInt("compressedSize", 0),
                size = obj.optInt("size", 0),
                dataOffset = obj.optInt("dataOffset", -1),
            )
        }
        return result
    }

    /** Ekstrak satu entry: stored disalin, deflate di-inflate (raw, tanpa header zlib). */
    private fun extract(entry: ZipEntry, data: ByteArray): ByteArray {
        val start = entry.dataOffset
        val end = start.toLong() + entry.compressedSize.toLong()
        if (start < 0 || entry.compressedSize < 0 || end > data.size.toLong()) {
            throw IllegalStateException("ZIP rusak: entry ${entry.name} di luar file")
        }
        if (entry.method == 0) {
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
        if (entry.size == 0) return ByteArray(0)
        if (entry.size < 0) {
            throw IllegalStateException("ZIP rusak: ukuran entry ${entry.name} negatif")
        }
        val out = ByteArray(entry.size)
        val inflater = Inflater(true)
        try {
            inflater.setInput(data, start, entry.compressedSize)
            var written = 0
            while (written < entry.size) {
                val n = inflater.inflate(out, written, entry.size - written)
                if (n <= 0) break
                written += n
            }
            if (written != entry.size) {
                throw IllegalStateException("Gagal inflate ${entry.name}")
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
