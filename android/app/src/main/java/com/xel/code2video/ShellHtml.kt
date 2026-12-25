package com.xel.code2video

import android.content.Context
import org.json.JSONObject

/**
 * Shell HTML untuk bundle proyek Remotion di WebView.
 * Cerminan `ProjectEngine.shellHTML` di iOS (ProjectRenderer.swift).
 */
object ShellHtml {

    private val scriptCloseRegex = Regex("(?i)</script")

    /** Cache vendor three.js (~700 KB) supaya tidak dibaca ulang tiap shell. */
    @Volatile
    private var cachedThreeVendor: String? = null

    /**
     * Bangun HTML lengkap: meta viewport, `#root`, `window.__assets`,
     * vendor three.js (hanya bila bundle berpenanda `/*c2v-three* /`
     * dari bundler Rust), lalu bundle dalam try/catch yang menyimpan
     * kegagalan ke `window.__bundleError`.
     *
     * Vendor dibaca dari `assets/three-vendor.js` di APK. Bila file itu
     * tidak ada, `window.__vendorMissing` diset dan bundle three.js
     * akan gagal dengan pesan lewat `__bundleError` (sama seperti iOS).
     *
     * String hasil bisa beberapa MB (bundle + data URI gambar):
     * bangun di background dispatcher, muat ke WebView di main thread.
     */
    fun shell(context: Context, bundleJS: String, assets: Map<String, String>): String {
        val vendor = if (bundleJS.startsWith("/*c2v-three*/")) {
            val vendorJS = threeVendorJS(context) ?: "window.__vendorMissing=true;"
            "<script>try{" + escapeScript(vendorJS) +
                "}catch(e){window.__bundleError='vendor three: '+(e&&e.stack||e);}</script>"
        } else {
            ""
        }
        val assetsJSON = try {
            JSONObject(assets).toString()
        } catch (e: Exception) {
            "{}"
        }
        return "<!doctype html><html><head><meta charset=\"utf-8\">\n" +
            "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n" +
            "<style>html,body{margin:0;padding:0;background:#000;height:100%;overflow:hidden}\n" +
            "#root{position:absolute;inset:0}canvas{width:100%;height:100%;display:block}</style>\n" +
            "</head><body><div id=\"root\"></div>\n" +
            "<script>window.__assets=" + escapeScript(assetsJSON) + ";</script>\n" +
            vendor + "\n" +
            "<script>try{" + escapeScript(bundleJS) +
            "}catch(e){window.__bundleError=String(e&&e.stack||e);}</script>\n" +
            "</body></html>"
    }

    /** Escape agar string proyek berisi `</script>` tidak memutus shell. */
    private fun escapeScript(js: String): String =
        scriptCloseRegex.replace(js) { "<\\/script" }

    private fun threeVendorJS(context: Context): String? {
        cachedThreeVendor?.let { return it }
        val loaded = try {
            context.assets.open("three-vendor.js").bufferedReader(Charsets.UTF_8)
                .use { it.readText() }
        } catch (e: Exception) {
            null
        }
        if (loaded != null) {
            cachedThreeVendor = loaded
        }
        return loaded
    }
}
