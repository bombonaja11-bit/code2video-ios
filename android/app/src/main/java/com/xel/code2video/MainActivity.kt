package com.xel.code2video

import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.provider.OpenableColumns
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

private val Bg = Color(0xFF101012)
private val Panel = Color(0xCC232326)
private val Amber = Color(0xFFD9A441)
private val Ink = Color(0xFFF2EFE9)
private val Muted = Color(0xFFB8B4AA)

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent { MaterialTheme(colorScheme = darkColorScheme(primary = Amber, background = Bg, surface = Panel, onBackground = Ink, onSurface = Ink)) { App() } }
    }
}

@Composable
private fun App() {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var en by remember { mutableStateOf(false) }
    fun t(id: String, e: String) = if (en) e else id
    var mode by remember { mutableStateOf(0) } // 0 zip, 1 code
    var renderMode by remember { mutableStateOf(RenderPrefs.loadMode(ctx)) }
    var showSettings by remember { mutableStateOf(false) }
    var gpu by remember { mutableStateOf<GpuInfo?>(null) }
    LaunchedEffect(Unit) { gpu = withContext(Dispatchers.Default) { GpuDetector.detect() } }
    var project by remember { mutableStateOf<ImportedProject?>(null) }
    var config by remember { mutableStateOf<ProjectConfig?>(null) }
    var engine by remember { mutableStateOf<WebEngine?>(null) }
    var frame by remember { mutableFloatStateOf(0f) }
    var status by remember { mutableStateOf("") }
    var progress by remember { mutableFloatStateOf(-1f) }
    var cancelled by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<File?>(null) }
    var job by remember { mutableStateOf<Job?>(null) }
    var code by remember { mutableStateOf("") }
    var exampleIdx by remember { mutableIntStateOf(0) }
    val examples = remember { runCatching { (0 until RustBridge.exampleCount()).map { RustBridge.exampleName(it) } }.getOrDefault(emptyList()) }
    LaunchedEffect(Unit) { if (code.isEmpty() && examples.isNotEmpty()) code = runCatching { RustBridge.exampleHtml(0) }.getOrDefault("") }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        scope.launch {
            status = t("Memuat proyek…", "Loading project…")
            try {
                val name = queryName(ctx, uri)
                val data = withContext(Dispatchers.IO) { ctx.contentResolver.openInputStream(uri)!!.readBytes() }
                val p = withContext(Dispatchers.Default) { ProjectImporter.importZip(ctx, name, data) }
                project = p; result = null; frame = 0f
                val e = engine ?: WebEngine(ctx, hardwareLayer = renderMode != RenderMode.STANDARD).also { engine = it }
                config = RenderEngine.loadProject(ctx, e, p)
                status = "${p.name} · ${config!!.width}×${config!!.height} · ${config!!.fps} fps · ${config!!.durationInFrames} frame"
            } catch (ex: Exception) { status = ex.message ?: "Error" }
        }
    }

    fun render() {
        cancelled = false; progress = 0f; result = null
        job = scope.launch {
            try {
                val r = if (mode == 0) {
                    val p = project ?: error(t("Pilih ZIP dulu", "Pick a ZIP first"))
                    val c = config ?: error(t("Proyek belum dimuat", "Project not loaded"))
                    RenderEngine.renderProject(ctx, p, c, renderMode, { f, s -> progress = f; status = s }, { cancelled })
                } else {
                    RenderEngine.renderCode(ctx, code, 1080, 1920, 30, 5.0, renderMode, { f, s -> progress = f; status = s }, { cancelled })
                }
                result = r.file
                status = (r.audioWarning ?: t("Selesai", "Done")) + " · " + r.file.name
            } catch (ex: Exception) { status = ex.message ?: "Error" }
            progress = -1f
        }
    }

    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(Color(0xFF2A2114), Bg, Color(0xFF0E1A1C))))) {
        Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Column {
                    Text("Code2Video", fontSize = 24.sp, fontWeight = FontWeight.SemiBold, color = Ink)
                    Text(t("render proyek jadi video · by @xexvyl", "render projects into video · by @xexvyl"), color = Muted, fontSize = 13.sp)
                }
                Column(horizontalAlignment = androidx.compose.ui.Alignment.End) {
                    Text("0.1.4 beta", color = Amber, fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                        modifier = Modifier.clip(RoundedCornerShape(50)).background(Amber.copy(alpha = .18f)).padding(horizontal = 10.dp, vertical = 4.dp))
                    Spacer(Modifier.height(6.dp))
                    Text("⚙", color = Muted, fontSize = 20.sp,
                        modifier = Modifier.clip(RoundedCornerShape(50)).background(Panel)
                            .clickable { showSettings = true }.padding(horizontal = 14.dp, vertical = 4.dp))
                }
            }
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(50)).background(Panel).padding(4.dp)) {
                listOf(t("Proyek ZIP", "ZIP Project"), t("Kode", "Code")).forEachIndexed { i, label ->
                    Text(label, color = if (mode == i) Color.Black else Muted, fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f).clip(RoundedCornerShape(50)).background(if (mode == i) Amber else Color.Transparent)
                            .clickable { mode = i }.padding(vertical = 10.dp), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                }
            }
            if (mode == 0) {
                Button(onClick = { picker.launch(arrayOf("application/zip", "application/octet-stream", "*/*")) },
                    colors = ButtonDefaults.buttonColors(containerColor = Amber, contentColor = Color.Black),
                    modifier = Modifier.fillMaxWidth().height(52.dp), shape = RoundedCornerShape(16.dp)) {
                    Text(t("Pilih ZIP proyek Remotion", "Pick Remotion project ZIP"), fontWeight = FontWeight.Bold)
                }
                if (config != null) {
                    AndroidView(factory = { engine!!.webView() }, modifier = Modifier.fillMaxWidth().aspectRatio(9f / 16f).clip(RoundedCornerShape(16.dp)).background(Color.Black))
                    Slider(value = frame, onValueChange = { frame = it; scope.launch { runCatching { RenderEngine.previewFrame(engine!!, it.toInt()) } } },
                        valueRange = 0f..maxOf(1, (config!!.durationInFrames - 1)).toFloat(), colors = SliderDefaults.colors(thumbColor = Amber, activeTrackColor = Amber))
                    Text("f ${frame.toInt()} / ${config!!.durationInFrames}", color = Muted, fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                } else {
                    Text(t("ZIP berisi proyek Remotion (src/index.tsx + public/audio.mp3).", "ZIP containing a Remotion project (src/index.tsx + public/audio.mp3)."), color = Muted)
                }
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                    examples.forEachIndexed { i, name ->
                        Text(name, color = if (exampleIdx == i) Color.Black else Muted, fontSize = 12.sp,
                            modifier = Modifier.clip(RoundedCornerShape(50)).background(if (exampleIdx == i) Amber else Panel)
                                .clickable { exampleIdx = i; code = runCatching { RustBridge.exampleHtml(i) }.getOrDefault(code) }
                                .padding(horizontal = 12.dp, vertical = 8.dp))
                    }
                }
                OutlinedTextField(value = code, onValueChange = { code = it }, modifier = Modifier.fillMaxWidth().height(320.dp),
                    textStyle = LocalTextStyle.current.copy(fontFamily = FontFamily.Monospace, fontSize = 12.sp, color = Ink),
                    colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = Amber, unfocusedBorderColor = Muted))
                Text("1080×1920 · 30 fps · 5 ${t("dtk", "s")}", color = Muted, fontFamily = FontFamily.Monospace, fontSize = 12.sp)
            }
            if (status.isNotEmpty()) Text(status, color = Muted, fontSize = 13.sp)
            if (progress >= 0f) {
                LinearProgressIndicator(progress = { progress }, color = Amber, modifier = Modifier.fillMaxWidth().height(8.dp).clip(RoundedCornerShape(50)))
                Text("${(progress * 100).toInt()}%", color = Amber, fontFamily = FontFamily.Monospace)
                OutlinedButton(onClick = { cancelled = true }, modifier = Modifier.fillMaxWidth()) { Text(t("Batalkan", "Cancel")) }
            } else {
                Button(onClick = { render() }, colors = ButtonDefaults.buttonColors(containerColor = Amber, contentColor = Color.Black),
                    modifier = Modifier.fillMaxWidth().height(56.dp), shape = RoundedCornerShape(18.dp)) {
                    Text("▶  " + t("Render jadi video", "Render to video"), fontWeight = FontWeight.Bold, fontSize = 17.sp)
                }
            }
            result?.let { f ->
                OutlinedButton(onClick = {
                    val uri = FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
                    ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).apply {
                        type = "video/mp4"; putExtra(Intent.EXTRA_STREAM, uri); addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    }, t("Bagikan video", "Share video")))
                }, modifier = Modifier.fillMaxWidth()) { Text(t("Bagikan / simpan MP4", "Share / save MP4")) }
            }
            Text("Code2Video 0.1.4 beta · by @xexvyl", color = Muted, fontSize = 12.sp, modifier = Modifier.fillMaxWidth(), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            Spacer(Modifier.height(24.dp))
        }
        if (showSettings) {
            AlertDialog(
                onDismissRequest = { showSettings = false },
                containerColor = Color(0xFF1C1C1F),
                title = { Text(t("Pengaturan", "Settings"), color = Ink, fontWeight = FontWeight.Bold) },
                text = {
                    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text(t("Bahasa", "Language"), color = Muted, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                            Row(Modifier.clip(RoundedCornerShape(50)).background(Panel)) {
                                listOf("ID" to false, "EN" to true).forEach { (label, v) ->
                                    Text(label, color = if (en == v) Color.Black else Muted, fontSize = 12.sp, fontWeight = FontWeight.Bold,
                                        modifier = Modifier.clip(RoundedCornerShape(50)).background(if (en == v) Amber else Color.Transparent)
                                            .clickable { en = v }.padding(horizontal = 12.dp, vertical = 6.dp))
                                }
                            }
                        }
            Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(Panel).padding(12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(t("Mesin render", "Render engine"), color = Ink, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                    Text(gpu?.family ?: "GPU", color = Amber, fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                }
                Text(gpu?.label ?: t("Mendeteksi GPU…", "Detecting GPU…"), color = Muted, fontSize = 12.sp, fontFamily = FontFamily.Monospace)
                Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(50)).background(Bg).padding(4.dp)) {
                    listOf(RenderMode.GPU to t("GPU", "GPU"), RenderMode.STANDARD to t("Standar", "Standard"), RenderMode.HYBRID to t("Hybrid ⚠", "Hybrid ⚠")).forEach { (value, label) ->
                        Text(label, color = if (renderMode == value) Color.Black else Muted, fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.weight(1f).clip(RoundedCornerShape(50)).background(if (renderMode == value) Amber else Color.Transparent)
                                .clickable {
                                    renderMode = value
                                    RenderPrefs.saveMode(ctx, value)
                                    engine?.setHardwareLayer(value != RenderMode.STANDARD)
                                }.padding(vertical = 8.dp), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                    }
                }
                if (renderMode == RenderMode.HYBRID) {
                    Text(
                        t("⚠ Tidak stabil (unstable): encoder hardware + decode CPU paralel. Bisa lebih panas, stutter, atau gagal di render panjang. Pakai GPU untuk hasil aman.",
                            "⚠ Unstable: hardware encoder + parallel CPU decode. May run hotter, stutter, or fail on long renders. Use GPU for safe results."),
                        color = Color(0xFFFF9F43), fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
                    )
                } else {
                    Text(
                        if (renderMode == RenderMode.GPU) {
                            t("Encoder hardware + WebView GPU. Lebih cepat, disarankan.",
                                "Hardware encoder + GPU WebView. Faster, recommended.")
                        } else {
                            t("Encoder software + WebView CPU. Lebih lambat, untuk perangkat bermasalah.",
                                "Software encoder + CPU WebView. Slower, for problem devices.")
                        },
                        color = Muted, fontSize = 12.sp,
                    )
                }
            }
                    }
                },
                confirmButton = {
                    TextButton(onClick = { showSettings = false }) {
                        Text(t("Selesai", "Done"), color = Amber, fontWeight = FontWeight.Bold)
                    }
                },
            )
        }
    }
}

private fun queryName(ctx: android.content.Context, uri: Uri): String {
    ctx.contentResolver.query(uri, null, null, null, null)?.use { c ->
        val i = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (i >= 0 && c.moveToFirst()) return c.getString(i) ?: "project.zip"
    }
    return uri.lastPathSegment ?: "project.zip"
}
