package com.xel.code2video

import android.content.Context
import android.graphics.Color
import android.os.Looper
import android.view.View
import android.os.Handler
import android.view.ViewGroup
import android.webkit.JavascriptInterface
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import kotlinx.coroutines.TimeoutCancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.isActive
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeout
import org.json.JSONArray
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/**
 * WebView offscreen untuk menjalankan bundle proyek / kode HTML dan
 * mengambil frame lewat `evaluateJavascript`.
 *
 * SEMUA method (termasuk konstruktor dan [destroy]) harus dipanggil
 * dari main thread; konstruktor melempar [IllegalStateException] bila
 * tidak. Beri context Activity (bukan applicationContext) supaya
 * preview yang di-attach ke UI bertema benar, dan panggil [destroy]
 * saat selesai supaya Activity tidak bocor.
 *
 * Layer type dibiarkan hardware (bukan software): proyek three.js
 * butuh WebGL, dan capture membaca canvas lewat `toDataURL`, bukan
 * screenshot DOM, jadi WebView tidak wajib ter-attach ke window.
 * Ukuran awal 1080x1920 px; pakai [resize] untuk ukuran lain.
 * Bila di-attach untuk preview, parent layout akan menimpa ukuran
 * manual ini pada layout pass berikutnya.
 */
class WebEngine(context: Context, hardwareLayer: Boolean = true) {

    private val webView: WebView
    private var destroyed = false

    /** Renderer WebView mati (OOM/crash): engine tidak bisa dipakai lagi. */
    private var rendererGone = false

    // Continuation load/eval yang sedang menunggu, supaya bisa
    // digagalkan saat renderer mati alih-alih menggantung sampai
    // timeout 30/120 detik. Hanya disentuh di main thread.
    private val pendingFailures = mutableListOf<(Throwable) -> Unit>()

    init {
        check(Looper.myLooper() == Looper.getMainLooper()) {
            "WebEngine harus dibuat di main thread"
        }
        webView = WebView(context)
        webView.setBackgroundColor(Color.BLACK)
        // Mode GPU: layer hardware (WebGL jalan penuh). Mode Standar:
        // layer software; WebGL three.js bisa lebih lambat/gagal di
        // sebagian perangkat, itu konsekuensi pilihan user.
        webView.setLayerType(
            if (hardwareLayer) View.LAYER_TYPE_HARDWARE else View.LAYER_TYPE_SOFTWARE,
            null,
        )
        webView.isVerticalScrollBarEnabled = false
        webView.isHorizontalScrollBarEnabled = false
        val settings = webView.settings
        settings.javaScriptEnabled = true
        settings.domStorageEnabled = true
        settings.useWideViewPort = true
        settings.loadWithOverviewMode = false
        settings.builtInZoomControls = false
        settings.displayZoomControls = false
        settings.mediaPlaybackRequiresUserGesture = false
        settings.cacheMode = WebSettings.LOAD_NO_CACHE
        // Konten selalu inline (loadDataWithBaseURL); tidak ada akses file.
        settings.allowFileAccess = false
        settings.allowContentAccess = false
        webView.webViewClient = makeClient(onFinished = null, onMainFrameError = null)
        resize(DEFAULT_WIDTH, DEFAULT_HEIGHT)
    }

    /** WebView mentah, untuk di-attach sebagai preview oleh UI. */
    fun webView(): WebView = webView

    /**
     * Bridge `C2VFrame.frame(n)` untuk preview live mode Kode:
     * halaman melapor frame loop yang sedang tampil. Callback
     * selalu dipanggil di main thread.
     */
    fun addFrameBridge(onFrame: (Int) -> Unit) {
        checkMainThread("addFrameBridge")
        val handler = Handler(Looper.getMainLooper())
        webView.addJavascriptInterface(object {
            @JavascriptInterface
            fun frame(value: Int) {
                handler.post { onFrame(value) }
            }
        }, "C2VFrame")
    }

    /** Ganti layer hardware/software (main thread), mis. saat menu render berubah. */
    fun setHardwareLayer(hardware: Boolean) {
        checkMainThread("setHardwareLayer")
        webView.setLayerType(
            if (hardware) View.LAYER_TYPE_HARDWARE else View.LAYER_TYPE_SOFTWARE,
            null,
        )
    }

    /**
     * Measure + layout persis [width]x[height] px. Untuk WebView
     * offscreen ini menentukan `window.innerWidth/innerHeight`
     * (dalam CSS px, dibagi density perangkat). Canvas capture tetap
     * resolusi penuh karena script capture memaksa ukuran canvas.
     */
    fun resize(width: Int, height: Int) {
        checkMainThread("resize")
        val w = maxOf(width, 1)
        val h = maxOf(height, 1)
        webView.measure(
            View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY),
        )
        webView.layout(0, 0, w, h)
    }

    /**
     * Muat HTML inline dan tunggu `onPageFinished`.
     * Timeout 30 detik -> [IllegalStateException].
     */
    suspend fun load(html: String) {
        checkMainThread("load")
        check(!destroyed) { goneMessage() }
        try {
            withTimeout(LOAD_TIMEOUT_MS) {
                suspendCancellableCoroutine<Unit> { cont ->
                    val fail: (Throwable) -> Unit = { e ->
                        if (cont.isActive) cont.resumeWithException(e)
                    }
                    pendingFailures += fail
                    cont.invokeOnCancellation { pendingFailures -= fail }
                    webView.webViewClient = makeClient(
                        onFinished = {
                            pendingFailures -= fail
                            if (cont.isActive) cont.resume(Unit)
                        },
                        onMainFrameError = { message ->
                            pendingFailures -= fail
                            fail(IllegalStateException(message))
                        },
                    )
                    webView.loadDataWithBaseURL(null, html, "text/html", "utf-8", null)
                }
            }
        } catch (e: TimeoutCancellationException) {
            if (!currentCoroutineContext().isActive) throw e
            throw IllegalStateException("WebView timeout memuat halaman (30 detik)")
        }
    }

    /**
     * Evaluasi JS dan kembalikan hasilnya sebagai String.
     *
     * `evaluateJavascript` mengembalikan hasil ter-encode JSON:
     * string JS datang sebagai `"..."` ter-quote, `null`/`undefined`
     * sebagai `"null"`. Di sini string di-decode, `null` jadi null,
     * nilai lain (angka/boolean) dikembalikan apa adanya.
     *
     * Catatan: exception JS yang tidak tertangkap di dalam script
     * menghasilkan null di Android (tidak ada pesan error seperti
     * WKWebView), karena itu semua script capture/config dari Rust
     * mengembalikan string `"ERR:..."` dan shell menyimpan error
     * bundle ke `window.__bundleError`.
     *
     * Timeout 120 detik per eval (frame three.js berat di HP lambat
     * masih dapat ruang; script yang hang total tidak menggantung
     * render selamanya). Timeout tidak bisa menghentikan JS yang
     * sedang jalan di thread WebView; engine harus di-[destroy]
     * setelahnya.
     */
    suspend fun eval(js: String): String? {
        checkMainThread("eval")
        check(!destroyed) { goneMessage() }
        val raw: String? = try {
            withTimeout(EVAL_TIMEOUT_MS) {
                suspendCancellableCoroutine<String?> { cont ->
                    val fail: (Throwable) -> Unit = { e ->
                        if (cont.isActive) cont.resumeWithException(e)
                    }
                    pendingFailures += fail
                    cont.invokeOnCancellation { pendingFailures -= fail }
                    webView.evaluateJavascript(js) { result ->
                        pendingFailures -= fail
                        if (cont.isActive) cont.resume(result)
                    }
                }
            }
        } catch (e: TimeoutCancellationException) {
            if (!currentCoroutineContext().isActive) throw e
            throw IllegalStateException(
                "JavaScript timeout (>120 detik) saat mengambil frame; " +
                    "kode mungkin hang atau terlalu berat untuk HP ini"
            )
        }
        return decodeResult(raw)
    }

    /** Lepas WebView dari parent (bila ter-attach) dan destroy. Idempoten. */
    fun destroy() {
        checkMainThread("destroy")
        if (destroyed) return
        destroyed = true
        val failures = pendingFailures.toList()
        pendingFailures.clear()
        failures.forEach { it(IllegalStateException(goneMessage())) }
        try {
            webView.stopLoading()
            (webView.parent as? ViewGroup)?.removeView(webView)
            webView.removeAllViews()
            webView.destroy()
        } catch (e: Exception) {
            // Destroy tidak boleh menggagalkan jalur cleanup render.
        }
    }

    private fun goneMessage(): String =
        if (rendererGone) {
            "Proses renderer WebView mati (memori habis/crash); " +
                "muat ulang proyek untuk mencoba lagi"
        } else {
            "WebEngine sudah di-destroy"
        }

    /**
     * Client WebView bersama. [onRenderProcessGone] wajib ditangani:
     * tanpa override, renderer yang mati (OOM saat proyek three.js
     * berat) membunuh seluruh app. Di sini load/eval yang menunggu
     * digagalkan dengan pesan jelas, WebView di-destroy, dan engine
     * ditandai tidak bisa dipakai lagi (pemanggil membuat engine baru).
     */
    private fun makeClient(
        onFinished: (() -> Unit)?,
        onMainFrameError: ((String) -> Unit)?,
    ): WebViewClient = object : WebViewClient() {
        override fun onPageFinished(view: WebView?, url: String?) {
            onFinished?.invoke()
        }

        override fun onReceivedError(
            view: WebView?,
            request: WebResourceRequest?,
            error: WebResourceError?,
        ) {
            if (request?.isForMainFrame == true) {
                onMainFrameError?.invoke(
                    "WebView gagal memuat halaman: " +
                        (error?.description?.toString() ?: "error tidak dikenal")
                )
            }
        }

        override fun onRenderProcessGone(
            view: WebView,
            detail: RenderProcessGoneDetail,
        ): Boolean {
            rendererGone = true
            destroyed = true
            val failures = pendingFailures.toList()
            pendingFailures.clear()
            val error = IllegalStateException(goneMessage())
            failures.forEach { it(error) }
            try {
                (webView.parent as? ViewGroup)?.removeView(webView)
                webView.removeAllViews()
                webView.destroy()
            } catch (e: Exception) {
                // Renderer sudah mati; destroy best-effort saja.
            }
            return true
        }
    }

    private fun checkMainThread(method: String) {
        check(Looper.myLooper() == Looper.getMainLooper()) {
            "WebEngine.$method harus dipanggil di main thread"
        }
    }

    private fun decodeResult(result: String?): String? {
        if (result == null || result == "null") return null
        if (result.startsWith("\"")) {
            // Jalur cepat frame capture: dataURL base64 tidak punya
            // escape JSON, jadi cukup lepas quote luar. JSONArray
            // parse string megabyte per frame itu mahal.
            if (result.length >= 2 && result.endsWith("\"") &&
                result.indexOf('\\') < 0
            ) {
                return result.substring(1, result.length - 1)
            }
            return try {
                JSONArray("[" + result + "]").getString(0)
            } catch (e: Exception) {
                result
            }
        }
        return result
    }

    companion object {
        private const val DEFAULT_WIDTH = 1080
        private const val DEFAULT_HEIGHT = 1920
        private const val LOAD_TIMEOUT_MS = 30_000L
        private const val EVAL_TIMEOUT_MS = 120_000L
    }
}
