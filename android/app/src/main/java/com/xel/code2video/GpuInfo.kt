package com.xel.code2video

import android.content.Context
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.EGLContext
import android.opengl.EGLDisplay
import android.opengl.EGLSurface
import android.opengl.GLES20

/** Pilihan mesin render Android, cerminan menu Metal/Standar di iOS. */
enum class RenderMode {
    /** GPU: encoder MediaCodec hardware + layer WebView hardware. */
    GPU,

    /** Standar: encoder software bila ada + layer WebView software. */
    STANDARD,

    /**
     * Hybrid (UNSTABLE): encoder hardware + decode/scale frame
     * paralel di CPU sambil capture frame berikutnya, encode
     * tetap urut. Bisa panas/stutter/gagal di render panjang.
     */
    HYBRID,
}

/** Preferensi render tersimpan (SharedPreferences). */
object RenderPrefs {
    private const val PREFS = "code2video"
    private const val KEY_MODE = "renderMode"
    private const val KEY_LANGUAGE = "language"

    fun loadMode(context: Context): RenderMode {
        val name = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_MODE, RenderMode.GPU.name)
        return RenderMode.entries.firstOrNull { it.name == name } ?: RenderMode.GPU
    }

    fun saveMode(context: Context, mode: RenderMode) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_MODE, mode.name)
            .apply()
    }

    /** Bahasa UI tersimpan: true = English, false = Indonesia (default). */
    fun loadEnglish(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY_LANGUAGE, "id") == "en"

    fun saveEnglish(context: Context, english: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_LANGUAGE, if (english) "en" else "id")
            .apply()
    }
}

/** Identitas GPU perangkat dari GLES (GL_RENDERER / GL_VENDOR). */
data class GpuInfo(
    val renderer: String,
    val vendor: String,
) {
    /** Keluarga GPU untuk label UI: Adreno, PowerVR, Mali, Xclipse, dst. */
    val family: String
        get() {
            val text = (renderer + " " + vendor).lowercase()
            return when {
                "adreno" in text -> "Adreno"
                "powervr" in text || "power vr" in text -> "PowerVR"
                "xclipse" in text -> "Xclipse"
                "immortalis" in text -> "Immortalis"
                "mali" in text -> "Mali"
                "tegra" in text -> "Tegra"
                "apple" in text -> "Apple GPU"
                "swiftshader" in text -> "SwiftShader"
                "angle" in text -> "ANGLE"
                else -> "GPU"
            }
        }

    /** Label ringkas, mis. "Adreno (TM) 740 · Qualcomm". */
    val label: String
        get() = if (vendor.isBlank() || renderer.contains(vendor, ignoreCase = true)) {
            renderer
        } else {
            "$renderer · $vendor"
        }
}

/**
 * Deteksi GPU lewat konteks EGL pbuffer 1x1 + GLES20 glGetString.
 * Hasil di-cache; kegagalan apa pun menghasilkan label generik,
 * tidak pernah melempar (deteksi hanya untuk tampilan UI).
 * Aman dipanggil dari thread mana pun.
 */
object GpuDetector {
    @Volatile
    private var cached: GpuInfo? = null

    fun detect(): GpuInfo {
        cached?.let { return it }
        val info = runCatching { queryGlStrings() }.getOrNull()
            ?: GpuInfo(renderer = "GPU tidak terdeteksi", vendor = "")
        cached = info
        return info
    }

    private fun queryGlStrings(): GpuInfo? {
        val display: EGLDisplay = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
        if (display == EGL14.EGL_NO_DISPLAY) return null
        val version = IntArray(2)
        if (!EGL14.eglInitialize(display, version, 0, version, 1)) return null
        var context: EGLContext = EGL14.EGL_NO_CONTEXT
        var surface: EGLSurface = EGL14.EGL_NO_SURFACE
        try {
            val configAttribs = intArrayOf(
                EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
                EGL14.EGL_SURFACE_TYPE, EGL14.EGL_PBUFFER_BIT,
                EGL14.EGL_RED_SIZE, 8,
                EGL14.EGL_GREEN_SIZE, 8,
                EGL14.EGL_BLUE_SIZE, 8,
                EGL14.EGL_ALPHA_SIZE, 8,
                EGL14.EGL_NONE,
            )
            val configs = arrayOfNulls<EGLConfig>(1)
            val numConfigs = IntArray(1)
            val chosen = EGL14.eglChooseConfig(
                display, configAttribs, 0, configs, 0, 1, numConfigs, 0,
            )
            if (!chosen || numConfigs[0] == 0) return null
            val config = configs[0] ?: return null
            val contextAttribs = intArrayOf(
                EGL14.EGL_CONTEXT_CLIENT_VERSION, 2,
                EGL14.EGL_NONE,
            )
            context = EGL14.eglCreateContext(
                display, config, EGL14.EGL_NO_CONTEXT, contextAttribs, 0,
            )
            if (context == EGL14.EGL_NO_CONTEXT) return null
            val surfaceAttribs = intArrayOf(
                EGL14.EGL_WIDTH, 1,
                EGL14.EGL_HEIGHT, 1,
                EGL14.EGL_NONE,
            )
            surface = EGL14.eglCreatePbufferSurface(display, config, surfaceAttribs, 0)
            if (surface == EGL14.EGL_NO_SURFACE) return null
            if (!EGL14.eglMakeCurrent(display, surface, surface, context)) return null
            val renderer = GLES20.glGetString(GLES20.GL_RENDERER)?.trim().orEmpty()
            val vendor = GLES20.glGetString(GLES20.GL_VENDOR)?.trim().orEmpty()
            if (renderer.isEmpty()) return null
            return GpuInfo(renderer = renderer, vendor = vendor)
        } finally {
            EGL14.eglMakeCurrent(
                display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE,
                EGL14.EGL_NO_CONTEXT,
            )
            if (surface != EGL14.EGL_NO_SURFACE) {
                EGL14.eglDestroySurface(display, surface)
            }
            if (context != EGL14.EGL_NO_CONTEXT) {
                EGL14.eglDestroyContext(display, context)
            }
            EGL14.eglTerminate(display)
        }
    }
}
