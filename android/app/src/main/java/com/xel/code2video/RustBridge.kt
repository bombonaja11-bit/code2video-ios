package com.xel.code2video

/**
 * Jembatan ke core Rust Code2Video (`libcode2video_core.so`, dibangun
 * dari `rust/` dengan feature `android`).
 *
 * Semua string melintasi JNI sebagai [ByteArray] UTF-8, bukan String:
 * `NewStringUTF` di sisi native memakai modified UTF-8 yang merusak
 * emoji/karakter di luar BMP pada JS bundle dan HTML contoh. Wrapper
 * publik di bawah yang meng-encode/decode UTF-8-nya.
 *
 * Kontrak hasil sama dengan jalur iOS: fungsi yang bisa gagal
 * mengembalikan string berawalan `"ERR:"` diikuti pesan, bukan
 * exception. Pengecualian hanya [OutOfMemoryError] dari alokasi
 * array hasil di sisi native.
 *
 * Fungsi native dideklarasikan `@JvmStatic` supaya jadi static method
 * di class ini, sesuai tanda tangan JNI `(JNIEnv, jclass, ...)` di
 * `rust/src/android.rs`.
 */
object RustBridge {

    init {
        System.loadLibrary("code2video_core")
    }

    @JvmStatic
    private external fun nativeZipEntries(data: ByteArray): ByteArray

    @JvmStatic
    private external fun nativeBundleProject(manifest: ByteArray): ByteArray

    @JvmStatic
    private external fun nativeProjectConfigJs(): ByteArray

    @JvmStatic
    private external fun nativeProjectCaptureJs(frame: Int): ByteArray

    @JvmStatic
    private external fun nativeProjectPreviewJs(frame: Int): ByteArray

    @JvmStatic
    private external fun nativeMesinShimJs(): ByteArray

    @JvmStatic
    private external fun nativeMesinConfig(spec: ByteArray, voDuration: Double): ByteArray

    @JvmStatic
    private external fun nativeCaptureJs(
        width: Int,
        height: Int,
        t: Double,
        frame: Int,
        fps: Int,
    ): ByteArray

    @JvmStatic
    private external fun nativeExampleCount(): Int

    @JvmStatic
    private external fun nativeExampleId(index: Int): ByteArray

    @JvmStatic
    private external fun nativeExampleName(index: Int): ByteArray

    @JvmStatic
    private external fun nativeExampleHtml(index: Int): ByteArray

    @JvmStatic
    private external fun nativeBitrate(width: Int, height: Int, fps: Int): Long

    @JvmStatic
    private external fun nativeFrameCount(duration: Double, fps: Int): Int

    @JvmStatic
    private external fun nativeValidate(
        width: Int,
        height: Int,
        fps: Int,
        duration: Double,
    ): Int

    private fun ByteArray.utf8(): String = String(this, Charsets.UTF_8)

    /** Daftar entry ZIP sebagai JSON, atau `"ERR:<pesan>"`. */
    fun zipEntries(data: ByteArray): String = nativeZipEntries(data).utf8()

    /**
     * Bundle manifest proyek `{"path":"teks"}` jadi JS siap WebView,
     * atau `"ERR:<pesan>"` (mis. proyek three.js/WebGL).
     */
    fun bundleProject(manifest: String): String =
        nativeBundleProject(manifest.toByteArray(Charsets.UTF_8)).utf8()

    /** JS untuk membaca config komposisi proyek. */
    fun projectConfigJs(): String = nativeProjectConfigJs().utf8()

    /** JS capture satu frame proyek. */
    fun projectCaptureJs(frame: Int): String = nativeProjectCaptureJs(frame).utf8()

    /** Shim JS format mesin (video.json + scripts/mesin.js). */
    fun mesinShimJs(): String = nativeMesinShimJs().utf8()

    /** Config JSON format mesin, atau "ERR:<pesan>". */
    fun mesinConfig(spec: String, voDuration: Double): String =
        nativeMesinConfig(spec.toByteArray(Charsets.UTF_8), voDuration).utf8()

    /** JS preview satu frame proyek (tanpa capture). */
    fun projectPreviewJs(frame: Int): String = nativeProjectPreviewJs(frame).utf8()

    /** Script JS capture satu frame canvas contoh bawaan. */
    fun captureJs(w: Int, h: Int, t: Double, frame: Int, fps: Int): String =
        nativeCaptureJs(w, h, t, frame, fps).utf8()

    /** Jumlah contoh bawaan. */
    fun exampleCount(): Int = nativeExampleCount()

    /** ID stabil contoh ke-[i] (mis. `"jedag"`); kosong bila di luar rentang. */
    fun exampleId(i: Int): String = nativeExampleId(i).utf8()

    /** Nama tampilan contoh ke-[i]; kosong bila di luar rentang. */
    fun exampleName(i: Int): String = nativeExampleName(i).utf8()

    /** HTML lengkap contoh ke-[i]; kosong bila di luar rentang. */
    fun exampleHtml(i: Int): String = nativeExampleHtml(i).utf8()

    /** Bitrate H.264 (bit/detik) untuk resolusi dan fps tertentu. */
    fun bitrate(w: Int, h: Int, fps: Int): Long =
        nativeBitrate(w, h, fps)

    /** Jumlah frame total untuk [duration] detik pada [fps] tertentu. */
    fun frameCount(duration: Double, fps: Int): Int =
        nativeFrameCount(duration, fps)

    /**
     * Validasi parameter render: 0 = OK, 1 = lebar, 2 = tinggi,
     * 3 = fps, 4 = durasi di luar batas.
     */
    fun validate(w: Int, h: Int, fps: Int, duration: Double): Int =
        nativeValidate(w, h, fps, duration)
}
