package com.xel.code2video

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.PowerManager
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
 *   frame deterministik lewat `__captureAsync(frame)` (menunggu
 *   delayRender; hasil Promise tidak diterima sebagai string), dua tahap
 *   video-silent lalu mux audio (satu tahap deadlock di iOS;
 *   di Android pola yang sama dipertahankan).
 * - [renderCode]: HTML/JS canvas `renderFrame(t, frame, fps)`
 *   (Renderer.swift), capture PNG per frame.
 *
 * Threading: WebView hanya disentuh di main thread (eval per frame),
 * decode bitmap + encode H.264 di [Dispatchers.Default] secara serial,
 * jadi UI tetap responsif dan tombol batal bisa disentuh.
 * [onProgress] selalu dipanggil di main thread, di-throttle ~250 ms.
 * Output di `cacheDir/results/code2video-*.mp4`; pemanggil yang menyalinnya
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

    /**
     * Tampilkan satu frame proyek di preview (tanpa capture).
     * delayRender yang dibuat effect frame ini (font/gambar async)
     * ditunggu lewat poll `__pendingDelayCount()` (maks 30 detik,
     * timeout = error jelas), lalu frame yang sama digambar ulang
     * supaya preview tidak hitam/kosong. Format mesin tidak punya
     * fungsi itu = 0 = langsung beres.
     */
    suspend fun previewFrame(engine: WebEngine, frame: Int) {
        val target = maxOf(frame, 0)
        withContext(Dispatchers.Main) {
            setPreviewFrame(engine, target)
            var rounds = 0
            while (rounds < 3 && waitPendingDelay(engine, target)) {
                rounds++
                setPreviewFrame(engine, target)
            }
        }
    }

    /** Satu kali `__setFrame` preview; error JS diteruskan. Main thread. */
    private suspend fun setPreviewFrame(engine: WebEngine, frame: Int) {
        val result = engine.eval(RustBridge.projectPreviewJs(frame))
        if (result != null && result.startsWith("ERR:")) {
            throw IllegalStateException(ProjectImporter.stripErrPrefix(result))
        }
    }

    /**
     * Poll `__pendingDelayCount()` sampai 0. True bila sempat ada
     * handle pending (pemanggil menggambar ulang frame-nya).
     * Main thread; [kotlinx.coroutines.delay] tidak memblokir UI.
     */
    private suspend fun waitPendingDelay(engine: WebEngine, frame: Int): Boolean {
        val deadline = System.currentTimeMillis() + DELAY_WAIT_TIMEOUT_MS
        var hadPending = false
        while (true) {
            val count = engine.eval(
                "(typeof window.__pendingDelayCount==='function')" +
                    "?window.__pendingDelayCount():0"
            )?.toIntOrNull() ?: 0
            if (count <= 0) return hadPending
            hadPending = true
            if (System.currentTimeMillis() > deadline) {
                throw IllegalStateException(
                    "delayRender preview frame $frame tidak selesai dalam " +
                        "${DELAY_WAIT_TIMEOUT_MS / 1000} detik ($count handle " +
                        "masih pending); continueRender tidak dipanggil"
                )
            }
            kotlinx.coroutines.delay(50)
        }
    }

    /**
     * Capture satu frame proyek menunggu delayRender: mulai
     * `__captureAsync` (format mesin tanpa fungsi itu jatuh ke
     * `__capture` sinkron), hasilnya disimpan JS ke
     * `window.__c2vCaptureResult` lalu di-poll native. Promise TIDAK
     * pernah diterima sebagai string: hanya string dataURL/`ERR:`
     * yang lolos, tipe lain jadi error jelas. Timeout total 60 detik
     * (bundle sendiri menyerah di 25 detik dengan `ERR:`).
     * Main thread.
     */
    private suspend fun captureProjectFrame(
        engine: WebEngine,
        frame: Int,
        isCancelled: () -> Boolean,
    ): String {
        val startJs = "(function(){try{" +
            "if(window.__bundleError)return 'ERR:js:'+window.__bundleError;" +
            "window.__c2vCaptureResult=null;" +
            "var p=(typeof window.__captureAsync==='function')" +
            "?window.__captureAsync($frame):window.__capture($frame);" +
            "Promise.resolve(p).then(function(v){" +
            "window.__c2vCaptureResult=(typeof v==='string')?v" +
            ":'ERR:capture frame $frame mengembalikan '" +
            "+(v===null?'null':typeof v)+' bukan string dataURL';" +
            "},function(e){" +
            "window.__c2vCaptureResult='ERR:js:'+" +
            "(window.__errText?window.__errText(e):String(e&&e.stack||e));" +
            "});" +
            "return 'WAIT';" +
            "}catch(e){return 'ERR:js:'+" +
            "(window.__errText?window.__errText(e):String(e&&e.stack||e));}})()"
        val started = engine.eval(startJs)
            ?: throw IllegalStateException(
                "capture frame $frame mengembalikan null dari WebView, bukan string"
            )
        if (started.startsWith("ERR:")) return started
        if (started != "WAIT") {
            throw IllegalStateException(
                "capture frame $frame mengembalikan '${started.take(60)}', " +
                    "bukan WAIT/ERR:"
            )
        }
        val pollJs = "(function(){var r=window.__c2vCaptureResult;" +
            "if(typeof r==='string')return r;" +
            "var n=(typeof window.__pendingDelayCount==='function')" +
            "?window.__pendingDelayCount():0;" +
            "return 'WAIT:'+n;})()"
        val deadline = System.currentTimeMillis() + CAPTURE_TIMEOUT_MS
        var lastPending = 0
        while (true) {
            if (isCancelled() || !currentCoroutineContext().isActive) {
                throw RenderCancelledException()
            }
            val text = engine.eval(pollJs)
                ?: throw IllegalStateException(
                    "capture frame $frame mengembalikan null dari WebView, " +
                        "bukan string dataURL"
                )
            when {
                text.startsWith("WAIT:") ->
                    lastPending = text.substring(5).toIntOrNull() ?: 0
                text == "WAIT" -> Unit // poll lama tanpa hitungan; tetap tunggu
                else -> return text
            }
            if (System.currentTimeMillis() > deadline) {
                throw IllegalStateException(
                    if (lastPending > 0) {
                        "delayRender capture frame $frame tidak selesai dalam " +
                            "${CAPTURE_TIMEOUT_MS / 1000} detik ($lastPending " +
                            "handle masih pending); continueRender tidak dipanggil"
                    } else {
                        "capture frame $frame tidak selesai dalam " +
                            "${CAPTURE_TIMEOUT_MS / 1000} detik (JS macet?)"
                    }
                )
            }
            kotlinx.coroutines.delay(50)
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
    ): RenderResult = withRenderWakeLock(context) {
        cleanupStaleCache(context, keep = setOfNotNull(project.audioFile))
        renderProjectInternal(context, project, config, mode, onProgress, isCancelled)
    }

    private suspend fun renderProjectInternal(
        context: Context,
        project: ImportedProject,
        config: ProjectConfig,
        mode: RenderMode = RenderMode.GPU,
        onProgress: (Float, String) -> Unit,
        isCancelled: () -> Boolean,
    ): RenderResult {
        // Cap ulang di titik render (config bisa datang dari jalur
        // selain parseConfig): resolusi/piksel/fps/durasi terbatas.
        ProjectImporter.validateConfig(config)
        requireEvenDimensions(config.width, config.height)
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
            projectCapture = true,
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
            resultsDir(context),
            "code2video-${sanitizeName(project.name)}-${System.currentTimeMillis()}.mp4",
        )
        return try {
            withContext(Dispatchers.Default) {
                AudioMuxer.mux(
                    videoFile = silentFile,
                    audioFile = audioFile,
                    outFile = finalFile,
                    durationSec = config.durationSeconds,
                    isCancelled = isCancelled,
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
            silentFile.delete()
            finalFile.delete()
            throw e
        } catch (e: Exception) {
            if (isCancelled()) {
                // Batal saat mux bukan kegagalan audio: jangan
                // fallback diam-diam ke video silent.
                silentFile.delete()
                finalFile.delete()
                throw RenderCancelledException()
            }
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
    ): RenderResult = withRenderWakeLock(context) {
        cleanupStaleCache(context)
        renderCodeInternal(
            context, html, width, height, fps, durationSec, mode, onProgress, isCancelled,
        )
    }

    private suspend fun renderCodeInternal(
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
        if (width.toLong() * height.toLong() > ProjectImporter.MAX_PIXELS) {
            throw IllegalStateException("Resolusi terlalu besar: ${width}x$height")
        }
        val totalFrames = RustBridge.frameCount(durationSec, fps)
        if (totalFrames !in 1..(ProjectImporter.MAX_FPS *
                ProjectImporter.MAX_DURATION_SECONDS.toInt())
        ) {
            throw IllegalStateException("Jumlah frame tidak valid: $totalFrames")
        }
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
        // True = capture proyek lewat __captureAsync + poll hasil
        // (menunggu delayRender); false = capture sinkron mode Kode.
        projectCapture: Boolean = false,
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
            resultsDir(context),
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
                ).also {
                    it.isCancelled = isCancelled
                    it.start()
                }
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
                        if (projectCapture) {
                            captureProjectFrame(engine, frame, isCancelled)
                        } else {
                            engine.eval(captureJsForFrame(frame))
                        }
                    } ?: throw IllegalStateException(
                        "Frame $frame gagal dibaca dari canvas (hasil kosong)"
                    )
                    if (dataUrl.startsWith("ERR:")) {
                        throw IllegalStateException(mapCaptureError(dataUrl, frame))
                    }
                    val captured = dataUrl
                    val frameIndex = frame
                    pending.addLast(encodeScope.async {
                        val bitmap = decodeDataUrl(captured, frameIndex, width, height)
                        var scaled: Bitmap? = null
                        try {
                            scaled = if (bitmap.width == width && bitmap.height == height) {
                                bitmap
                            } else {
                                Bitmap.createScaledBitmap(bitmap, width, height, true)
                            }
                            activeEncoder.encodeFrame(scaled, frameIndex)
                        } finally {
                            if (scaled != null && scaled !== bitmap) scaled.recycle()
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
            } catch (e: Throwable) {
                // Tunggu encode yang sedang jalan selesai sebelum
                // encoder di-cancel di catch luar (hindari race codec).
                // Throwable, bukan Exception: OutOfMemoryError dari
                // decode/encode juga harus membersihkan encoder/file.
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
        } catch (e: Throwable) {
            // Cleanup harus jalan walau coroutine pemanggil dibatalkan.
            withContext(NonCancellable + Dispatchers.Default) {
                try {
                    encoder?.cancel()
                } catch (ignored: Exception) {
                }
                outFile.delete()
            }
            if (e is OutOfMemoryError) {
                throw IllegalStateException(
                    "Memori habis saat render frame; turunkan resolusi " +
                        "atau sederhanakan proyek lalu coba lagi"
                )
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
        // mixFetched HANYA diset setelah WAV mix benar-benar tertulis
        // dan terpasang. Gagal di tengah (mix belum siap, chunk kosong,
        // decode gagal, OOM) membiarkannya false supaya percobaan
        // berikutnya (load/render) mengambil ulang, bukan selamanya
        // memakai VO polos.
        val total = engine.eval("window.__mixWavB64?window.__mixWavB64.length:0")
            ?.toIntOrNull() ?: return
        if (total <= 0 || total > MAX_MIX_B64_CHARS) return
        val sb = StringBuilder(total)
        var offset = 0
        while (offset < total) {
            val chunk = engine.eval("window.__mixWavB64.substr($offset,262144)")
            if (chunk.isNullOrEmpty() || chunk.length > 262_144) return
            sb.append(chunk)
            offset += chunk.length
        }
        if (sb.length != total) return
        val wav = try {
            Base64.decode(sb.toString(), Base64.DEFAULT)
        } catch (e: Exception) {
            return
        } catch (e: OutOfMemoryError) {
            return
        }
        if (wav.size <= 44) return
        val tmp = File(context.cacheDir, "c2v-mix-${System.currentTimeMillis()}.wav")
        try {
            withContext(Dispatchers.Default) { tmp.writeBytes(wav) }
        } catch (e: Exception) {
            tmp.delete()
            return
        }
        val oldAudio = project.audioFile
        project.audioFile = tmp
        project.audioName = "mix (VO+musik+SFX)"
        project.mixFetched = true
        // VO polos lama tidak dipakai lagi; jangan menumpuk di cache.
        if (oldAudio != null && oldAudio != tmp) oldAudio.delete()
    }

    /**
     * Decode dataURL frame dengan cek bounds dulu: dimensi/piksel
     * hasil decode dibatasi sebelum bitmap penuh dialokasikan,
     * supaya canvas raksasa/kode jahat tidak OOM. Ukuran sah adalah
     * persis [expectedWidth]x[expectedHeight] (script capture
     * memaksanya); toleransi 2x per sisi untuk variasi DPR, selebihnya
     * ditolak. Bitmap beda ukuran tetap di-scale pemanggil.
     */
    private fun decodeDataUrl(
        dataUrl: String,
        frame: Int,
        expectedWidth: Int,
        expectedHeight: Int,
    ): Bitmap {
        val comma = dataUrl.indexOf(',')
        if (comma < 0) {
            throw IllegalStateException(
                "Frame $frame gagal dibaca (dataURL ${dataUrl.length} char, " +
                    "awal: ${dataUrl.take(60)})"
            )
        }
        if (dataUrl.length > MAX_FRAME_DATA_URL_CHARS) {
            throw IllegalStateException(
                "Frame $frame terlalu besar (${dataUrl.length / (1024 * 1024)} MB dataURL)"
            )
        }
        val bytes = try {
            Base64.decode(dataUrl.substring(comma + 1), Base64.DEFAULT)
        } catch (e: Exception) {
            throw IllegalStateException("Frame $frame gagal di-decode base64: ${e.message}")
        } catch (e: OutOfMemoryError) {
            throw IllegalStateException("Memori habis saat decode frame $frame")
        }
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        val decodedPixels = bounds.outWidth.toLong() * bounds.outHeight.toLong()
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0 ||
            bounds.outWidth > expectedWidth * 2 ||
            bounds.outHeight > expectedHeight * 2 ||
            decodedPixels > ProjectImporter.MAX_PIXELS * 4
        ) {
            throw IllegalStateException(
                "Frame $frame ukuran tidak masuk akal " +
                    "(${bounds.outWidth}x${bounds.outHeight}, " +
                    "target ${expectedWidth}x$expectedHeight)"
            )
        }
        return try {
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size)
        } catch (e: OutOfMemoryError) {
            throw IllegalStateException("Memori habis saat decode frame $frame")
        } ?: throw IllegalStateException(
            "Frame $frame gagal dibaca (dataURL ${dataUrl.length} char, " +
                "awal: ${dataUrl.take(60)})"
        )
    }

    /** Folder hasil render di cache; satu-satunya yang di-share FileProvider. */
    fun resultsDir(context: Context): File =
        File(context.cacheDir, "results").apply { mkdirs() }

    /**
     * Hapus cache lama (>24 jam): hasil render di `results/`, file
     * audio/mix sementara `c2v-*`, dan hasil lama `code2video-*.mp4`
     * di root cache (versi sebelum folder results). File di [keep]
     * (audio proyek aktif, hasil yang sedang ditampilkan) tidak
     * disentuh. Best-effort, tidak pernah melempar.
     */
    fun cleanupStaleCache(context: Context, keep: Set<File> = emptySet()) {
        val keepPaths = keep.mapNotNull {
            try { it.canonicalPath } catch (e: Exception) { null }
        }.toSet()
        val cutoff = System.currentTimeMillis() - CACHE_MAX_AGE_MS
        fun sweep(dir: File, matches: (String) -> Boolean) {
            val files = try { dir.listFiles() } catch (e: Exception) { null } ?: return
            for (file in files) {
                if (!file.isFile || !matches(file.name)) continue
                if (file.lastModified() >= cutoff) continue
                val path = try { file.canonicalPath } catch (e: Exception) { null }
                if (path != null && path in keepPaths) continue
                try { file.delete() } catch (ignored: Exception) { }
            }
        }
        sweep(resultsDir(context)) { true }
        sweep(context.cacheDir) { name ->
            name.startsWith("c2v-") ||
                (name.startsWith("code2video-") && name.endsWith(".mp4"))
        }
    }

    /**
     * Wake lock parsial selama render: layar mati tidak boleh
     * membekukan WebView/encoder di tengah render panjang. Timeout
     * 2 jam sebagai pengaman baterai bila render menggantung;
     * kegagalan mengambil lock tidak menggagalkan render.
     */
    private suspend fun <T> withRenderWakeLock(
        context: Context,
        block: suspend () -> T,
    ): T {
        val wakeLock = try {
            val power = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
            power?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Code2Video:render")
                ?.apply {
                    setReferenceCounted(false)
                    acquire(WAKE_LOCK_TIMEOUT_MS)
                }
        } catch (e: Exception) {
            null
        }
        try {
            return block()
        } finally {
            try {
                if (wakeLock?.isHeld == true) wakeLock.release()
            } catch (ignored: Exception) {
            }
        }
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

    private const val DELAY_WAIT_TIMEOUT_MS = 30_000L
    private const val CAPTURE_TIMEOUT_MS = 60_000L
    private const val MAX_MIX_B64_CHARS = 64 * 1024 * 1024
    private const val MAX_FRAME_DATA_URL_CHARS = 32 * 1024 * 1024
    private const val CACHE_MAX_AGE_MS = 24L * 60 * 60 * 1000
    private const val WAKE_LOCK_TIMEOUT_MS = 2L * 60 * 60 * 1000
}
