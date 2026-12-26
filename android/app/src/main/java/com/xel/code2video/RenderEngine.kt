package com.xel.code2video

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import java.io.File

/** Hasil render: file MP4 final + peringatan audio (bila mux gagal). */
data class RenderResult(
    val file: File,
    /** Non-null bila audio gagal di-mux dan [file] tanpa suara. */
    val audioWarning: String?,
)

/** Render dibatalkan lewat callback `isCancelled`. */
class RenderCancelledException : Exception("Render dibatalkan")

/**
 * Mesin render Code2Video Android.
 *
 * Dua jalur, cerminan iOS:
 * - [renderProject]: proyek Remotion ZIP (ProjectRenderer.swift),
 *   frame deterministik lewat `__capture(frame)`, dua tahap
 *   video-silent lalu mux audio (satu tahap deadlock di iOS;
 *   di Android pola yang sama dipertahankan).
 * - [renderCode]: HTML/JS canvas `renderFrame(t, frame, fps)`
 *   (Renderer.swift), capture PNG per frame.
 *
 * Threading: WebView hanya disentuh di main thread (eval per frame),
 * decode bitmap + encode H.264 di [Dispatchers.Default] secara serial,
 * jadi UI tetap responsif dan tombol batal bisa disentuh.
 * [onProgress] selalu dipanggil di main thread, di-throttle ~250 ms.
 * Output di `cacheDir/code2video-*.mp4`; pemanggil yang menyalinnya
 * ke galeri/Files.
 */
object RenderEngine {

    /**
     * Muat proyek ke [engine] (harus dibuat di main thread) dan baca
     * config komposisinya. Setelah ini [previewFrame] bisa dipakai
     * untuk scrub preview di WebView yang sama.
     */
    suspend fun loadProject(
        context: Context,
        engine: WebEngine,
        project: ImportedProject,
    ): ProjectConfig {
        val html = withContext(Dispatchers.Default) {
            ShellHtml.shell(context, project.bundleJS, project.assets)
        }
        return withContext(Dispatchers.Main) {
            engine.load(html)
            waitReady(engine)
            val result = engine.eval(RustBridge.projectConfigJs())
                ?: throw IllegalStateException("config komposisi tidak terbaca")
            // parseConfig melempar IllegalStateException untuk "ERR:...".
            val config = ProjectImporter.parseConfig(result)
            fetchMixIfNeeded(context, engine, project)
            config
        }
    }

    /** Muat HTML preview live mode Kode ke engine preview khusus. */
    suspend fun loadCodePreview(engine: WebEngine, html: String) {
        withContext(Dispatchers.Main) { engine.load(html) }
    }

    /** Jeda/lanjut loop preview kode (saat render/mode lain aktif). */
    suspend fun setPreviewPaused(engine: WebEngine, paused: Boolean) {
        withContext(Dispatchers.Main) {
            engine.eval("window.__c2vPaused=" + if (paused) "true" else "false")
        }
    }

    /** Tampilkan satu frame proyek di preview (tanpa capture). */
    suspend fun previewFrame(engine: WebEngine, frame: Int) {
        val result = withContext(Dispatchers.Main) {
            engine.eval(RustBridge.projectPreviewJs(maxOf(frame, 0)))
        }
        if (result != null && result.startsWith("ERR:")) {
            throw IllegalStateException(ProjectImporter.stripErrPrefix(result))
        }
    }

    /**
     * Render proyek Remotion jadi MP4. [config] dari [loadProject].
     * Bila proyek punya audio, video dirender silent dulu lalu
     * di-mux; kegagalan mux tidak menggagalkan render, hasilnya
     * video silent + [RenderResult.audioWarning].
     */
    suspend fun renderProject(
        context: Context,
        project: ImportedProject,
        config: ProjectConfig,
        mode: RenderMode = RenderMode.GPU,
        onProgress: (Float, String) -> Unit,
        isCancelled: () -> Boolean,
    ): RenderResult {
        requireEvenDimensions(config.width, config.height)
        if (config.fps <= 0 || config.durationInFrames <= 0) {
            throw IllegalStateException(
                "config komposisi tidak valid " +
                    "(${config.fps} fps, ${config.durationInFrames} frame)"
            )
        }
        val html = withContext(Dispatchers.Default) {
            ShellHtml.shell(context, project.bundleJS, project.assets)
        }
        val silentFile = renderFrames(
            context = context,
            html = html,
            width = config.width,
            height = config.height,
            fps = config.fps,
            totalFrames = config.durationInFrames,
            prepareJs = RustBridge.projectConfigJs(),
            captureJsForFrame = { frame -> RustBridge.projectCaptureJs(frame) },
            mapCaptureError = { text, _ -> ProjectImporter.stripErrPrefix(text) },
            mode = mode,
            onEngineReady = { engine -> fetchMixIfNeeded(context, engine, project) },
            progressScale = if (project.audioFile == null && !project.isMesin) 1f else 0.95f,
            initialStatus = "Menyiapkan proyek…",
            onProgress = onProgress,
            isCancelled = isCancelled,
        )
        val audioFile = project.audioFile
        if (audioFile == null) {
            reportProgress(onProgress, 1f, "Selesai")
            return RenderResult(silentFile, null)
        }
        if (isCancelled() || !currentCoroutineContext().isActive) {
            silentFile.delete()
            throw RenderCancelledException()
        }
        reportProgress(onProgress, 0.95f, "Menggabungkan audio…")
        val finalFile = File(
            context.cacheDir,
            "code2video-${sanitizeName(project.name)}-${System.currentTimeMillis()}.mp4",
        )
        return try {
            withContext(Dispatchers.Default) {
                AudioMuxer.mux(
                    videoFile = silentFile,
                    audioFile = audioFile,
                    outFile = finalFile,
                    durationSec = config.durationSeconds,
                )
            }
            if (isCancelled() || !currentCoroutineContext().isActive) {
                silentFile.delete()
                finalFile.delete()
                throw RenderCancelledException()
            }
            silentFile.delete()
            reportProgress(onProgress, 1f, "Selesai")
            RenderResult(finalFile, null)
        } catch (e: RenderCancelledException) {
            throw e
        } catch (e: Exception) {
            if (!currentCoroutineContext().isActive) {
                silentFile.delete()
                finalFile.delete()
                throw e
            }
            finalFile.delete()
            reportProgress(onProgress, 1f, "Selesai (tanpa audio)")
            RenderResult(
                silentFile,
                "Audio gagal di-mux (${e.message}); video tanpa suara.",
            )
        }
    }

    /**
     * Render HTML/JS canvas jadi MP4 silent. Parameter divalidasi
     * core Rust ([RustBridge.validate]: sisi 16..4096, fps 1..120,
     * durasi (0, 600] detik); lebar/tinggi juga harus genap.
     */
    suspend fun renderCode(
        context: Context,
        html: String,
        width: Int,
        height: Int,
        fps: Int,
        durationSec: Double,
        mode: RenderMode = RenderMode.GPU,
        onProgress: (Float, String) -> Unit,
        isCancelled: () -> Boolean,
    ): RenderResult {
        when (RustBridge.validate(width, height, fps, durationSec)) {
            0 -> Unit
            1 -> throw IllegalStateException("Lebar video tidak valid: $width (16..4096)")
            2 -> throw IllegalStateException("Tinggi video tidak valid: $height (16..4096)")
            3 -> throw IllegalStateException("FPS tidak valid: $fps (1..120)")
            4 -> throw IllegalStateException(
                "Durasi tidak valid: $durationSec detik (maks 600)"
            )
            else -> throw IllegalStateException("Parameter render tidak valid")
        }
        requireEvenDimensions(width, height)
        val totalFrames = RustBridge.frameCount(durationSec, fps)
        val file = renderFrames(
            context = context,
            html = html,
            width = width,
            height = height,
            fps = fps,
            totalFrames = totalFrames,
            prepareJs = null,
            captureJsForFrame = { frame ->
                // JPEG 0.82, bukan PNG: toDataURL PNG 1080x1920 adalah
                // bottleneck terbesar mode Kode (encode PNG + base64
                // megabyte per frame). JPEG ~5-10x lebih kecil/cepat,
                // kualitas cukup untuk frame video H.264.
                RustBridge.captureJs(
                    width, height, frame.toDouble() / fps.toDouble(), frame, fps,
                ).replace(
                    "toDataURL('image/png')",
                    "toDataURL('image/jpeg',0.82)",
                )
            },
            mapCaptureError = { text, _ -> mapCodeCaptureError(text) },
            mode = mode,
            progressScale = 1f,
            initialStatus = "Menyiapkan canvas…",
            onProgress = onProgress,
            isCancelled = isCancelled,
        )
        reportProgress(onProgress, 1f, "Selesai")
        return RenderResult(file, null)
    }

    private suspend fun renderFrames(
        context: Context,
        html: String,
        width: Int,
        height: Int,
        fps: Int,
        totalFrames: Int,
        prepareJs: String?,
        captureJsForFrame: (Int) -> String,
        mapCaptureError: (String, Int) -> String,
        mode: RenderMode,
        onEngineReady: (suspend (WebEngine) -> Unit)? = null,
        progressScale: Float,
        initialStatus: String,
        onProgress: (Float, String) -> Unit,
        isCancelled: () -> Boolean,
    ): File {
        if (totalFrames <= 0) {
            throw IllegalStateException("Jumlah frame tidak valid: $totalFrames")
        }
        val outFile = File(
            context.cacheDir,
            "code2video-${System.currentTimeMillis()}.mp4",
        )
        reportProgress(onProgress, 0f, initialStatus)
        val engine = withContext(Dispatchers.Main) {
            WebEngine(context, hardwareLayer = mode != RenderMode.STANDARD)
                .apply { resize(width, height) }
        }
        var encoder: H264Encoder? = null
        try {
            withContext(Dispatchers.Main) {
                engine.load(html)
                waitReady(engine)
                if (prepareJs != null) {
                    // Inisialisasi __comp/__config di bundle; error
                    // bundle (termasuk vendor three hilang) muncul di sini.
                    val result = engine.eval(prepareJs)
                        ?: throw IllegalStateException("config komposisi tidak terbaca")
                    if (result.startsWith("ERR:")) {
                        throw IllegalStateException(
                            ProjectImporter.stripErrPrefix(result)
                        )
                    }
                }
                onEngineReady?.invoke(engine)
            }
            val activeEncoder = withContext(Dispatchers.Default) {
                H264Encoder(
                    width = width,
                    height = height,
                    fps = fps,
                    bitrate = RustBridge.bitrate(width, height, fps),
                    outFile = outFile,
                    preferHardware = mode != RenderMode.STANDARD,
                ).also { it.start() }
            }
            encoder = activeEncoder

            // Pipeline semua mode (dulu hanya Hybrid): capture frame
            // berikutnya di main thread berjalan paralel dengan
            // decode+encode frame sebelumnya. Encode di satu thread
            // khusus supaya urutan frame ke MediaCodec terjaga;
            // antrean maks 2 frame (backpressure, memori terbatas).
            val encodeDispatcher = java.util.concurrent.Executors
                .newSingleThreadExecutor()
                .asCoroutineDispatcher()
            val encodeScope = CoroutineScope(encodeDispatcher)
            val pending = ArrayDeque<Deferred<Unit>>()
            var lastProgressMs = 0L
            try {
                for (frame in 0 until totalFrames) {
                    if (isCancelled() || !currentCoroutineContext().isActive) {
                        throw RenderCancelledException()
                    }
                    val dataUrl = withContext(Dispatchers.Main) {
                        engine.eval(captureJsForFrame(frame))
                    } ?: throw IllegalStateException(
                        "Frame $frame gagal dibaca dari canvas (hasil kosong)"
                    )
                    if (dataUrl.startsWith("ERR:")) {
                        throw IllegalStateException(mapCaptureError(dataUrl, frame))
                    }
                    val captured = dataUrl
                    val frameIndex = frame
                    pending.addLast(encodeScope.async {
                        val bitmap = decodeDataUrl(captured, frameIndex)
                        val scaled = if (bitmap.width == width && bitmap.height == height) {
                            bitmap
                        } else {
                            Bitmap.createScaledBitmap(bitmap, width, height, true)
                        }
                        try {
                            activeEncoder.encodeFrame(scaled, frameIndex)
                        } finally {
                            if (scaled !== bitmap) scaled.recycle()
                            bitmap.recycle()
                        }
                    })
                    if (pending.size >= 2) {
                        pending.removeFirst().await()
                    }
                    val now = System.currentTimeMillis()
                    if (frame == totalFrames - 1 || now - lastProgressMs >= 250L) {
                        lastProgressMs = now
                        reportProgress(
                            onProgress,
                            (frame + 1).toFloat() / totalFrames.toFloat() * progressScale,
                            "Render frame ${frame + 1}/$totalFrames…",
                        )
                    }
                }
                while (pending.isNotEmpty()) {
                    pending.removeFirst().await()
                }
            } catch (e: Exception) {
                // Tunggu encode yang sedang jalan selesai sebelum
                // encoder di-cancel di catch luar (hindari race codec).
                for (job in pending) {
                    job.cancel()
                    runCatching { job.await() }
                }
                throw e
            } finally {
                encodeDispatcher.close()
            }
            reportProgress(onProgress, progressScale, "Menyelesaikan file…")
            return withContext(Dispatchers.Default) { activeEncoder.finish() }
        } catch (e: Exception) {
            // Cleanup harus jalan walau coroutine pemanggil dibatalkan.
            withContext(NonCancellable + Dispatchers.Default) {
                try {
                    encoder?.cancel()
                } catch (ignored: Exception) {
                }
                outFile.delete()
            }
            throw e
        } finally {
            withContext(NonCancellable + Dispatchers.Main) {
                engine.destroy()
            }
        }
    }

    /**
     * Format mesin init async (font + decode VO + siapkan + sintesis
     * mix): tunggu `__c2vReady` maks 60 detik. Bundle Remotion tidak
     * punya flag itu = langsung siap. Harus di main thread.
     */
    private suspend fun waitReady(engine: WebEngine) {
        val deadline = System.currentTimeMillis() + 60_000
        while (true) {
            val result = try {
                engine.eval(
                    "(window.__bundleError?('ERR:'+window.__bundleError)" +
                        ":(window.__c2vReady===false?'WAIT':'OK'))"
                )
            } catch (e: Exception) {
                return
            }
            when {
                result == null || result == "OK" -> return
                result.startsWith("ERR:") ->
                    throw IllegalStateException(ProjectImporter.stripErrPrefix(result))
            }
            if (System.currentTimeMillis() > deadline) {
                throw IllegalStateException(
                    "mesin tidak siap dalam 60 detik (siapkan/decode VO macet?)"
                )
            }
            kotlinx.coroutines.delay(100)
        }
    }

    /**
     * Ambil WAV mix (VO + musik + SFX hasil sintesis shim) per potong
     * base64, jadikan audio proyek menggantikan VO polos. Gagal ambil
     * = tetap VO polos. Harus di main thread (eval WebView).
     */
    private suspend fun fetchMixIfNeeded(
        context: Context,
        engine: WebEngine,
        project: ImportedProject,
    ) {
        if (!project.isMesin || project.mixFetched) return
        project.mixFetched = true
        val total = engine.eval("window.__mixWavB64?window.__mixWavB64.length:0")
            ?.toIntOrNull() ?: return
        if (total <= 0) return
        val sb = StringBuilder(total)
        var offset = 0
        while (offset < total) {
            val chunk = engine.eval("window.__mixWavB64.substr($offset,262144)")
            if (chunk.isNullOrEmpty()) return
            sb.append(chunk)
            offset += chunk.length
        }
        val wav = try {
            Base64.decode(sb.toString(), Base64.DEFAULT)
        } catch (e: Exception) {
            return
        }
        if (wav.size <= 44) return
        val tmp = File(context.cacheDir, "c2v-mix-${System.currentTimeMillis()}.wav")
        withContext(Dispatchers.Default) { tmp.writeBytes(wav) }
        project.audioFile = tmp
        project.audioName = "mix (VO+musik+SFX)"
    }

    private fun decodeDataUrl(dataUrl: String, frame: Int): Bitmap {
        val comma = dataUrl.indexOf(',')
        if (comma < 0) {
            throw IllegalStateException(
                "Frame $frame gagal dibaca (dataURL ${dataUrl.length} char, " +
                    "awal: ${dataUrl.take(60)})"
            )
        }
        val bytes = try {
            Base64.decode(dataUrl.substring(comma + 1), Base64.DEFAULT)
        } catch (e: Exception) {
            throw IllegalStateException("Frame $frame gagal di-decode base64: ${e.message}")
        }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
            ?: throw IllegalStateException(
                "Frame $frame gagal dibaca (dataURL ${dataUrl.length} char, " +
                    "awal: ${dataUrl.take(60)})"
            )
    }

    private fun mapCodeCaptureError(text: String): String = when {
        text == "ERR:no-canvas" ->
            "Kode tidak punya <canvas id=\"c\">. Tambahkan canvas itu di HTML kamu."
        text == "ERR:no-renderFrame" ->
            "Fungsi renderFrame(t, frame, fps) tidak ditemukan. " +
                "Kode harus mendefinisikan fungsi itu."
        else -> ProjectImporter.stripErrPrefix(text)
    }

    private fun requireEvenDimensions(width: Int, height: Int) {
        if (width % 2 != 0 || height % 2 != 0) {
            throw IllegalStateException(
                "Lebar dan tinggi video harus genap untuk H.264 " +
                    "(dapat ${width}x$height)"
            )
        }
    }

    private fun sanitizeName(name: String): String {
        val cleaned = name.map { ch ->
            if (ch.isLetterOrDigit() || ch == '-' || ch == '_') ch else '-'
        }.joinToString("").trim('-')
        return cleaned.ifEmpty { "proyek" }
    }

    private suspend fun reportProgress(
        onProgress: (Float, String) -> Unit,
        fraction: Float,
        status: String,
    ) {
        withContext(Dispatchers.Main) {
            onProgress(fraction.coerceIn(0f, 1f), status)
        }
    }
}
