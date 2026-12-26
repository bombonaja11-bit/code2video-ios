package com.xel.code2video

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.core.content.FileProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File

// Tema Liquid Glass, cerminan Theme di iOS ContentView.swift.
private val Bg = Color(0xFF141415)
private val BgTop = Color(0xFF1B1A18)
private val BgBottom = Color(0xFF0E0E0F)
private val Ink = Color(0xFFEDEDED)
private val Secondary = Color(0xFFC1C1C6)
private val Muted = Color(0xFFB8B8BE)
private val Amber = Color(0xFFD9A441)
private val OrbAmber = Color(0xFFD98E2E)
private val OrbTeal = Color(0xFF1BA3A3)
private val OrbRose = Color(0xFFD9526B)
private val Hairline = Color.White.copy(alpha = 0.20f)
private val OnPrimary = Color(0xFF141415)

private val GlassStroke = Brush.linearGradient(
    listOf(Color.White.copy(alpha = 0.65f), Color.White.copy(alpha = 0.18f), Color.White.copy(alpha = 0.35f)),
)
private val GlassSheen = Brush.verticalGradient(
    listOf(Color.White.copy(alpha = 0.14f), Color.White.copy(alpha = 0.03f), Color.Transparent),
)
// Isi panel graphite pekat (alpha ~0.82), cerminan ultraThinMaterial
// iOS: orb ambient hanya jadi rona samar, teks tetap kontras.
private val GlassFill = Brush.verticalGradient(
    listOf(
        Color(0xFF2A2A2C).copy(alpha = 0.88f),
        Color(0xFF1E1E20).copy(alpha = 0.84f),
        Color(0xFF232325).copy(alpha = 0.86f),
    ),
)
// Dialog: solid gelap, tidak tembus sama sekali.
private val DialogFill = Color(0xFF1C1C1E)
private val DialogInnerFill = Color(0xFF262628)

/** Panel kaca: isi translusen + sheen + tepi specular gradien + bayangan lembut. */
private fun Modifier.glass(radius: Dp = 20.dp, elevation: Dp = 18.dp): Modifier {
    val shape = RoundedCornerShape(radius)
    return this
        .shadow(elevation, shape, clip = false, ambientColor = Color.Black.copy(alpha = 0.35f), spotColor = Color.Black.copy(alpha = 0.35f))
        .clip(shape)
        .background(GlassFill)
        .background(GlassSheen)
        .border(1.dp, GlassStroke, shape)
}

/** Latar ambient: graphite + orb amber/teal/rose besar, blur di API 31+. */
@Composable
private fun AmbientBackground() {
    Box(Modifier.fillMaxSize().background(Brush.verticalGradient(listOf(BgTop, Bg, BgBottom)))) {
        val orbModifier = if (Build.VERSION.SDK_INT >= 31) Modifier.blur(90.dp) else Modifier
        Canvas(Modifier.fillMaxSize().then(orbModifier)) {
            fun orb(color: Color, alpha: Float, cx: Float, cy: Float, r: Float) {
                drawCircle(
                    brush = Brush.radialGradient(
                        listOf(color.copy(alpha = alpha), color.copy(alpha = 0f)),
                        center = Offset(size.width * cx, size.height * cy), radius = r,
                    ),
                    radius = r, center = Offset(size.width * cx, size.height * cy),
                )
            }
            val w = size.width
            orb(OrbAmber, 0.34f, 0.85f, 0.08f, w * 0.75f)
            orb(OrbTeal, 0.27f, 0.05f, 0.42f, w * 0.70f)
            orb(OrbRose, 0.23f, 0.95f, 0.78f, w * 0.72f)
            orb(OrbAmber, 0.21f, 0.15f, 0.98f, w * 0.65f)
        }
    }
}

/** Logo mark: kotak amber gradien + segitiga play + garis timeline. */
@Composable
private fun LogoMark() {
    Box(
        Modifier.size(48.dp)
            .shadow(10.dp, RoundedCornerShape(13.dp), clip = false, spotColor = Amber.copy(alpha = 0.4f))
            .clip(RoundedCornerShape(13.dp))
            .background(Brush.linearGradient(listOf(Amber, OrbAmber)))
            .background(GlassSheen)
            .border(1.dp, Color.White.copy(alpha = 0.7f), RoundedCornerShape(13.dp)),
    ) {
        Canvas(Modifier.fillMaxSize()) {
            val play = Path().apply {
                moveTo(size.width * 0.40f, size.height * 0.28f)
                lineTo(size.width * 0.40f, size.height * 0.62f)
                lineTo(size.width * 0.68f, size.height * 0.45f)
                close()
            }
            drawPath(play, Color(0xFFFFF8EA))
            drawRoundRect(
                Color(0xFFFFF8EA).copy(alpha = 0.85f),
                topLeft = Offset(size.width * 0.22f, size.height * 0.76f),
                size = Size(size.width * 0.56f, size.height * 0.07f),
                cornerRadius = CornerRadius(4f, 4f),
            )
        }
    }
}

@Composable
private fun SectionLabel(text: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.width(3.dp).height(14.dp).clip(RoundedCornerShape(2.dp)).background(Amber))
        Text(text.uppercase(), color = Muted, fontSize = 11.sp, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.SemiBold)
    }
}

@Composable
private fun StatTile(label: String, value: String, modifier: Modifier = Modifier) {
    Column(
        modifier.glass(14.dp, 10.dp).padding(12.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Text(label, color = Muted, fontSize = 10.sp, fontFamily = FontFamily.Monospace, maxLines = 1)
        Text(
            value, color = Ink, fontSize = 14.sp, fontFamily = FontFamily.Monospace,
            fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Tanda sudut stage preview, gaya viewfinder. */
@Composable
private fun CornerMarks(modifier: Modifier = Modifier) {
    Canvas(modifier) {
        val len = 18.dp.toPx()
        val inset = 8.dp.toPx()
        val stroke = Stroke(width = 2.dp.toPx())
        val color = Amber.copy(alpha = 0.75f)
        val corners = listOf(
            Offset(inset, inset) to Offset(1f, 1f),
            Offset(size.width - inset, inset) to Offset(-1f, 1f),
            Offset(inset, size.height - inset) to Offset(1f, -1f),
            Offset(size.width - inset, size.height - inset) to Offset(-1f, -1f),
        )
        for ((origin, dir) in corners) {
            drawLine(color, origin, Offset(origin.x + len * dir.x, origin.y), stroke.width)
            drawLine(color, origin, Offset(origin.x, origin.y + len * dir.y), stroke.width)
        }
    }
}


/** Timecode mm:ss.d seperti iOS. */
private fun timecode(frame: Int, fps: Int): String {
    val total = if (fps > 0) frame.toDouble() / fps else 0.0
    val m = (total / 60).toInt()
    val sec = total - m * 60
    return String.format(java.util.Locale.US, "%02d:%04.1f", m, sec)
}

/** Ruler timeline dengan playhead amber di posisi scrub (cerminan iOS). */
@Composable
private fun TimelineRuler(fraction: Float) {
    Canvas(Modifier.fillMaxWidth().height(16.dp)) {
        val tickColor = Color.White.copy(alpha = 0.35f)
        val ticks = 40
        for (i in 0..ticks) {
            val x = size.width * i / ticks
            val h = if (i % 5 == 0) 12.dp.toPx() else 7.dp.toPx()
            drawLine(tickColor, Offset(x, size.height - h), Offset(x, size.height), 1.dp.toPx())
        }
        val x = (size.width * fraction.coerceIn(0f, 1f)).coerceIn(0f, size.width - 2.dp.toPx())
        drawRect(Amber, Offset(x, 0f), Size(2.dp.toPx(), 16.dp.toPx()))
        drawCircle(Amber, 4.dp.toPx(), Offset(x + 1.dp.toPx(), 4.dp.toPx()))
    }
}

/** Chip amber di sudut stage (timecode / LIVE). */
@Composable
private fun StageChip(text: String) {
    Text(
        text, color = OnPrimary, fontFamily = FontFamily.Monospace,
        fontSize = 11.sp, fontWeight = FontWeight.SemiBold,
        modifier = Modifier.clip(CircleShape).background(Amber.copy(alpha = 0.92f))
            .border(1.dp, Color.White.copy(alpha = 0.6f), CircleShape)
            .padding(horizontal = 8.dp, vertical = 4.dp),
    )
}

/**
 * Stage preview bersama mode Kode + ZIP, cerminan iOS: panel kaca
 * radius 20, ruler, kotak stage radius 16 aspek persis komposisi
 * (tinggi maks 560dp, di tengah), corner marks, chip sudut kiri atas.
 * [footer] diisi slider scrub (ZIP) atau baris frame/waktu (Kode).
 */
@Composable
private fun StagePreview(
    aspect: Float,
    chip: String,
    fraction: Float,
    headerRight: String,
    onReload: (() -> Unit)? = null,
    content: @Composable () -> Unit,
    footer: @Composable () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            SectionLabel("Stage preview")
            Spacer(Modifier.weight(1f))
            Text(headerRight, color = Muted, fontFamily = FontFamily.Monospace, fontSize = 12.sp)
            if (onReload != null) {
                Spacer(Modifier.width(8.dp))
                Box(
                    Modifier.size(36.dp).glass(18.dp, 8.dp).clickable { onReload() },
                    contentAlignment = Alignment.Center,
                ) { Text("↻", color = Secondary, fontSize = 16.sp) }
            }
        }
        Column(
            Modifier.fillMaxWidth().glass(20.dp).padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            TimelineRuler(fraction)
            BoxWithConstraints(Modifier.fillMaxWidth()) {
                val stageWidth = minOf(maxWidth, 560.dp * aspect)
                Box(
                    Modifier.width(stageWidth).aspectRatio(aspect).align(Alignment.Center)
                        .shadow(16.dp, RoundedCornerShape(16.dp), clip = false, spotColor = Color.Black.copy(alpha = 0.4f))
                        .clip(RoundedCornerShape(16.dp)).background(Color.Black)
                        .border(1.dp, GlassStroke, RoundedCornerShape(16.dp)),
                ) {
                    content()
                    CornerMarks(Modifier.fillMaxSize())
                    Box(Modifier.align(Alignment.TopStart).padding(14.dp)) { StageChip(chip) }
                }
            }
            footer()
        }
    }
}

/** Attach WebView engine ke stage; lepas dari parent lama dulu. */
@Composable
private fun EngineView(engine: WebEngine) {
    AndroidView(
        factory = {
            val wv = engine.webView()
            (wv.parent as? ViewGroup)?.removeView(wv)
            wv
        },
        modifier = Modifier.fillMaxSize(),
    )
}

/** HTML preview live mode Kode: loop rAF renderFrame, lapor frame via bridge. */
private fun codePreviewHtml(code: String): String {
    val headFix = """
        <meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no">
        <style>html,body{margin:0!important;padding:0!important;width:100%;height:100%;overflow:hidden}
        canvas#c{width:100%!important;height:100%!important;display:block}</style>
    """.trimIndent()
    val script = """
        <script>(function(){
          var c=document.getElementById('c');
          if(!c||typeof renderFrame!=='function')return;
          c.width=540;c.height=960;
          var start=performance.now(),lastFrame=-1;
          function loop(now){
            if(!window.__c2vPaused){
              var t=((now-start)/1000)%5;
              var frame=Math.floor(t*30);
              try{renderFrame(t,frame,30);}catch(e){}
              if(frame!==lastFrame){lastFrame=frame;
                try{C2VFrame.frame(frame);}catch(e){}}
            } else { start=now-(lastFrame<0?0:lastFrame/30*1000); }
            requestAnimationFrame(loop);
          }
          requestAnimationFrame(loop);
        })();</script>
    """.trimIndent()
    var html = code
    val headIdx = html.indexOf("</head>", ignoreCase = true)
    html = if (headIdx >= 0) html.substring(0, headIdx) + headFix + html.substring(headIdx) else headFix + html
    val bodyIdx = html.indexOf("</body>", ignoreCase = true)
    return if (bodyIdx >= 0) html.substring(0, bodyIdx) + script + html.substring(bodyIdx) else html + script
}

/** Tombol utama: kaca amber gradien + sheen + tepi specular terang. */
@Composable
private fun PrimaryButton(text: String, enabled: Boolean = true, modifier: Modifier = Modifier, onClick: () -> Unit) {
    val shape = RoundedCornerShape(16.dp)
    Box(
        modifier
            .height(56.dp)
            .shadow(14.dp, shape, clip = false, spotColor = Amber.copy(alpha = 0.35f))
            .clip(shape)
            .background(
                Brush.verticalGradient(
                    listOf(Amber.copy(alpha = if (enabled) 0.95f else 0.45f), Amber.copy(alpha = if (enabled) 0.78f else 0.35f)),
                ),
            )
            .background(GlassSheen)
            .border(1.dp, Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.85f), Color.White.copy(alpha = 0.25f))), shape)
            .clickable(enabled = enabled) { onClick() },
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = OnPrimary, fontWeight = FontWeight.Bold, fontSize = 16.sp)
    }
}

@Composable
private fun GlassButton(text: String, modifier: Modifier = Modifier, onClick: () -> Unit) {
    Box(
        modifier.height(48.dp).glass(14.dp, 8.dp).clickable { onClick() },
        contentAlignment = Alignment.Center,
    ) {
        Text(text, color = Secondary, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
    }
}

/** Pill pilihan melayang dengan indikator amber meluncur, cerminan modeSwitch iOS. */
@Composable
private fun SlidingPill(labels: List<String>, selected: Int, height: Dp = 52.dp, onSelect: (Int) -> Unit) {
    val fraction by animateFloatAsState(
        targetValue = selected.toFloat(),
        animationSpec = spring(dampingRatio = 0.85f, stiffness = 320f),
        label = "pill",
    )
    BoxWithConstraints(Modifier.fillMaxWidth().height(height).glass(height / 2, 14.dp)) {
        val segment = maxWidth / labels.size
        Box(
            Modifier
                .offset(x = segment * fraction + 4.dp)
                .width(segment - 8.dp)
                .fillMaxHeight()
                .padding(vertical = 4.dp)
                .shadow(10.dp, CircleShape, clip = false, spotColor = Amber.copy(alpha = 0.35f))
                .clip(CircleShape)
                .background(Brush.verticalGradient(listOf(Amber, Amber.copy(alpha = 0.78f))))
                .background(GlassSheen)
                .border(1.dp, Color.White.copy(alpha = 0.65f), CircleShape),
        )
        Row(Modifier.fillMaxSize()) {
            labels.forEachIndexed { i, label ->
                Box(
                    Modifier.weight(1f).fillMaxHeight().clickable { onSelect(i) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        label,
                        color = if (selected == i) OnPrimary else Secondary,
                        fontWeight = FontWeight.SemiBold, fontSize = 14.sp,
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
    }
}

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(
                colorScheme = darkColorScheme(primary = Amber, background = Bg, surface = Bg, onBackground = Ink, onSurface = Ink),
            ) { App() }
        }
    }
}

@Composable
private fun App() {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    var en by remember { mutableStateOf(RenderPrefs.loadEnglish(ctx)) }
    fun t(id: String, e: String) = if (en) e else id
    var mode by remember { mutableStateOf(0) } // 0 zip, 1 code
    var renderMode by remember { mutableStateOf(RenderPrefs.loadMode(ctx)) }
    var showSettings by remember { mutableStateOf(false) }
    var gpu by remember { mutableStateOf<GpuInfo?>(null) }
    LaunchedEffect(Unit) { gpu = withContext(Dispatchers.Default) { GpuDetector.detect() } }
    // Bersihkan hasil/audio cache >24 jam dari sesi sebelumnya.
    LaunchedEffect(Unit) {
        withContext(Dispatchers.IO) { RenderEngine.cleanupStaleCache(ctx) }
    }
    var project by remember { mutableStateOf<ImportedProject?>(null) }
    var config by remember { mutableStateOf<ProjectConfig?>(null) }
    var engine by remember { mutableStateOf<WebEngine?>(null) }
    var frame by remember { mutableFloatStateOf(0f) }
    var status by remember { mutableStateOf("") }
    var progress by remember { mutableFloatStateOf(-1f) }
    var cancelled by remember { mutableStateOf(false) }
    var result by remember { mutableStateOf<File?>(null) }
    var job by remember { mutableStateOf<Job?>(null) }
    var importing by remember { mutableStateOf(false) }
    var code by remember { mutableStateOf("") }
    var codeEngine by remember { mutableStateOf<WebEngine?>(null) }
    var codeFrame by remember { mutableIntStateOf(0) }
    var previewToken by remember { mutableIntStateOf(0) }
    var scrubPending by remember { mutableIntStateOf(-1) }
    var scrubBusy by remember { mutableStateOf(false) }
    var exampleIdx by remember { mutableIntStateOf(0) }
    val examples = remember { runCatching { (0 until RustBridge.exampleCount()).map { RustBridge.exampleName(it) } }.getOrDefault(emptyList()) }
    LaunchedEffect(Unit) { if (code.isEmpty() && examples.isNotEmpty()) code = runCatching { RustBridge.exampleHtml(0) }.getOrDefault("") }

    LaunchedEffect(mode, previewToken, code.isEmpty()) {
        if (mode != 1 || code.isEmpty()) return@LaunchedEffect
        val e = codeEngine ?: WebEngine(ctx, hardwareLayer = renderMode != RenderMode.STANDARD)
            .also { eng -> eng.addFrameBridge { f -> codeFrame = f }; codeEngine = eng }
        try {
            RenderEngine.loadCodePreview(e, codePreviewHtml(code))
        } catch (ex: Exception) {
            // Renderer mati/gagal muat: buang engine supaya muat
            // ulang berikutnya membuat WebView baru.
            runCatching { e.destroy() }
            if (codeEngine === e) codeEngine = null
        }
    }
    LaunchedEffect(mode, progress >= 0f) {
        codeEngine?.let { e ->
            runCatching { RenderEngine.setPreviewPaused(e, mode != 1 || progress >= 0f) }
        }
    }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri: Uri? ->
        if (uri == null) return@rememberLauncherForActivityResult
        // Impor saat render berjalan dilarang: engine preview dan
        // state proyek/config tidak boleh berganti di tengah render.
        if (progress >= 0f || importing) {
            status = t(
                "Tunggu render/impor selesai dulu sebelum memilih ZIP lain",
                "Wait for the current render/import before picking another ZIP",
            )
            return@rememberLauncherForActivityResult
        }
        importing = true
        scope.launch {
            status = t("Memuat proyek…", "Loading project…")
            var imported: ImportedProject? = null
            try {
                val name = queryName(ctx, uri)
                val data = withContext(Dispatchers.IO) { readZipBounded(ctx, uri) }
                val p = withContext(Dispatchers.Default) { ProjectImporter.importZip(ctx, name, data) }
                imported = p
                val e = engine ?: WebEngine(ctx, hardwareLayer = renderMode != RenderMode.STANDARD).also { engine = it }
                val loadedConfig = RenderEngine.loadProject(ctx, e, p)
                // Project/config lama baru diganti setelah load sukses;
                // audio proyek lama dibersihkan dari cache.
                val oldAudio = project?.audioFile
                val oldResult = result
                project = p; config = loadedConfig; result = null; frame = 0f
                if (oldAudio != null && oldAudio != p.audioFile) oldAudio.delete()
                oldResult?.delete()
                status = "${p.name} · ${loadedConfig.width}×${loadedConfig.height} · ${loadedConfig.fps} fps · ${loadedConfig.durationInFrames} frame"
                runCatching { RenderEngine.previewFrame(e, 0) }
            } catch (ex: OutOfMemoryError) {
                imported?.audioFile?.delete()
                project?.audioFile?.delete()
                result?.delete()
                project = null; config = null; result = null; frame = 0f
                runCatching { engine?.destroy() }
                engine = null
                status = t(
                    "Memori habis saat memuat proyek; ZIP terlalu besar untuk HP ini",
                    "Out of memory loading project; ZIP too large for this phone",
                )
            } catch (ex: Exception) {
                // Load gagal: config/project lama dibersihkan supaya
                // tidak ada pasangan config lama + proyek baru yang
                // bisa ter-render, dan engine (mungkin renderer-nya
                // mati) dibuat ulang pada impor berikutnya.
                imported?.audioFile?.delete()
                project?.audioFile?.delete()
                result?.delete()
                project = null; config = null; result = null; frame = 0f
                runCatching { engine?.destroy() }
                engine = null
                status = ex.message ?: "Error"
            } finally {
                importing = false
            }
        }
    }

    fun render() {
        if (progress >= 0f || importing) return
        // Snapshot parameter: ganti mode/bahasa/setting di tengah
        // render tidak mengubah render yang sedang berjalan.
        val renderModeSnapshot = renderMode
        val modeSnapshot = mode
        val projectSnapshot = project
        val configSnapshot = config
        val codeSnapshot = code
        cancelled = false; progress = 0f
        job = scope.launch {
            try {
                val r = if (modeSnapshot == 0) {
                    val p = projectSnapshot ?: error(t("Pilih ZIP dulu", "Pick a ZIP first"))
                    val c = configSnapshot ?: error(t("Proyek belum dimuat", "Project not loaded"))
                    RenderEngine.renderProject(ctx, p, c, renderModeSnapshot, { f, s -> progress = f; status = s }, { cancelled })
                } else {
                    RenderEngine.renderCode(ctx, codeSnapshot, 1080, 1920, 30, 5.0, renderModeSnapshot, { f, s -> progress = f; status = s }, { cancelled })
                }
                val oldResult = result
                result = r.file
                if (oldResult != null && oldResult != r.file) oldResult.delete()
                status = (r.audioWarning ?: t("Selesai", "Done")) + " · " + r.file.name
            } catch (ex: OutOfMemoryError) {
                status = t(
                    "Memori habis saat render; turunkan resolusi/sederhanakan proyek",
                    "Out of memory while rendering; lower the resolution/simplify the project",
                )
            } catch (ex: Exception) { status = ex.message ?: "Error" }
            progress = -1f
        }
    }

    Box(Modifier.fillMaxSize()) {
        AmbientBackground()
        Column(
            Modifier.fillMaxSize().verticalScroll(rememberScrollState())
                .padding(horizontal = 20.dp).padding(top = 16.dp, bottom = 148.dp),
            verticalArrangement = Arrangement.spacedBy(20.dp),
        ) {
            // Header melayang kaca
            Row(
                Modifier.fillMaxWidth().glass(24.dp).padding(14.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                LogoMark()
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text("Code2Video", fontSize = 20.sp, fontWeight = FontWeight.SemiBold, color = Ink)
                    Text(
                        t("render proyek jadi video · by @xexvyl", "render projects into video · by @xexvyl"),
                        color = Muted, fontSize = 12.sp, maxLines = 2,
                    )
                }
                Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        "0.1.5 beta", color = Amber, fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp, fontWeight = FontWeight.Medium,
                        modifier = Modifier.clip(CircleShape).background(Amber.copy(alpha = 0.28f))
                            .border(1.dp, Amber.copy(alpha = 0.55f), CircleShape)
                            .padding(horizontal = 8.dp, vertical = 4.dp),
                    )
                    Box(
                        Modifier.size(36.dp).glass(18.dp, 8.dp).clickable { showSettings = true },
                        contentAlignment = Alignment.Center,
                    ) { Text("⚙", color = Secondary, fontSize = 16.sp) }
                }
            }

            // Pill mode melayang: Kode | Proyek ZIP (urutan iOS), mode 0 = zip
            SlidingPill(
                labels = listOf(t("Kode", "Code"), t("Proyek ZIP", "ZIP Project")),
                selected = if (mode == 1) 0 else 1,
            ) { i -> mode = if (i == 0) 1 else 0 }

            // Stats strip
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (mode == 0 && config != null) {
                    StatTile(t("resolusi", "resolution"), "${config!!.width}×${config!!.height}", Modifier.weight(1f))
                    StatTile("fps", "${config!!.fps}", Modifier.weight(0.6f))
                    StatTile(t("frame", "frames"), "${config!!.durationInFrames}", Modifier.weight(0.8f))
                    StatTile(t("durasi", "duration"), String.format(t("%.1f dtk", "%.1f s"), config!!.durationSeconds), Modifier.weight(0.8f))
                } else if (mode == 0) {
                    StatTile("zip", if (project != null) "1" else "0", Modifier.weight(0.6f))
                    StatTile("folder", "Code2Video", Modifier.weight(1f))
                    StatTile("status", if (project != null) t("siap", "ready") else t("kosong", "empty"), Modifier.weight(0.8f))
                } else {
                    StatTile(t("resolusi", "resolution"), "1080×1920", Modifier.weight(1f))
                    StatTile("fps", "30", Modifier.weight(0.6f))
                    StatTile(t("frame", "frames"), "150", Modifier.weight(0.8f))
                    StatTile(t("durasi", "duration"), "5 ${t("dtk", "s")}", Modifier.weight(0.8f))
                }
            }

            if (mode == 0) {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SectionLabel(t("Proyek Remotion", "Remotion project"))
                    PrimaryButton(
                        t("Pilih ZIP proyek Remotion", "Pick Remotion project ZIP"),
                        enabled = progress < 0f && !importing,
                        modifier = Modifier.fillMaxWidth(),
                    ) { picker.launch(arrayOf("application/zip", "application/octet-stream", "*/*")) }
                    if (config != null) {
                        val cfg = config!!
                        StagePreview(
                            aspect = cfg.width.toFloat() / cfg.height.toFloat(),
                            chip = timecode(frame.toInt(), cfg.fps),
                            fraction = if (cfg.durationInFrames > 1) frame / (cfg.durationInFrames - 1) else 0f,
                            headerRight = "${cfg.width}×${cfg.height}",
                            content = {
                            EngineView(engine!!)
                        },
                        footer = {
                            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                    Text(
                                        "f ${frame.toInt()}", color = Amber,
                                        fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        modifier = Modifier.width(64.dp),
                                    )
                                    Slider(
                                        value = frame,
                                        onValueChange = { v ->
                                            frame = v
                                            // Conflation: scrub cepat tidak menumpuk eval;
                                            // hanya frame terakhir yang dikejar.
                                            scrubPending = v.toInt()
                                            if (!scrubBusy) {
                                                scrubBusy = true
                                                scope.launch {
                                                    var shown = -1
                                                    while (scrubPending != shown) {
                                                        val target = scrubPending
                                                        runCatching { RenderEngine.previewFrame(engine!!, target) }
                                                        shown = target
                                                    }
                                                    scrubBusy = false
                                                }
                                            }
                                        },
                                        valueRange = 0f..maxOf(1, cfg.durationInFrames - 1).toFloat(),
                                        steps = maxOf(0, cfg.durationInFrames - 2),
                                        enabled = progress < 0f,
                                        modifier = Modifier.weight(1f),
                                        colors = SliderDefaults.colors(
                                            thumbColor = Amber, activeTrackColor = Amber,
                                            inactiveTrackColor = Color.White.copy(alpha = 0.18f),
                                        ),
                                    )
                                    Text(
                                        "/ ${cfg.durationInFrames}", color = Muted,
                                        fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                                    )
                                }
                                Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) {
                                    Text(
                                        timecode(frame.toInt(), cfg.fps), color = Secondary,
                                        fontFamily = FontFamily.Monospace, fontSize = 11.sp,
                                    )
                                    Spacer(Modifier.weight(1f))
                                    Text(
                                        t("total ", "total ") + timecode(cfg.durationInFrames, cfg.fps),
                                        color = Muted, fontFamily = FontFamily.Monospace, fontSize = 11.sp,
                                    )
                                }
                            }
                        },
                        )
                    } else {
                        Column(
                            Modifier.fillMaxWidth().glass(22.dp).padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Text(
                                t("Belum ada proyek", "No project yet"),
                                color = Ink, fontWeight = FontWeight.SemiBold, fontSize = 15.sp,
                            )
                            Text(
                                t("ZIP berisi proyek Remotion (src/index.tsx + public/audio.mp3).",
                                    "ZIP containing a Remotion project (src/index.tsx + public/audio.mp3)."),
                                color = Muted, fontSize = 13.sp,
                            )
                        }
                    }
                }
            } else {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    StagePreview(
                        aspect = 1080f / 1920f,
                        chip = "LIVE",
                        fraction = codeFrame / 150f,
                        headerRight = "1080×1920 · 30 fps",
                        onReload = { previewToken += 1 },
                        content = {
                        if (codeEngine != null) {
                            EngineView(codeEngine!!)
                        } else {
                            Box(Modifier.fillMaxSize().background(Color.Black))
                        }
                    },
                    footer = {
                        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) {
                            Text(
                                "f $codeFrame / 150", color = Secondary,
                                fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                            )
                            Spacer(Modifier.weight(1f))
                            Text(
                                timecode(codeFrame, 30) + " · loop 5 " + t("dtk", "s"),
                                color = Muted, fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                            )
                        }
                    },
                    )
                    SectionLabel(t("Contoh", "Examples"))
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        examples.forEachIndexed { i, name ->
                            val selected = exampleIdx == i
                            Box(
                                Modifier
                                    .shadow(8.dp, CircleShape, clip = false, spotColor = if (selected) Amber.copy(alpha = 0.35f) else Color.Black.copy(alpha = 0.3f))
                                    .clip(CircleShape)
                                    .background(
                                        if (selected) Brush.verticalGradient(listOf(Amber, Amber.copy(alpha = 0.78f)))
                                        else GlassFill,
                                    )
                                    .background(GlassSheen)
                                    .border(1.dp, if (selected) Color.White.copy(alpha = 0.65f) else Hairline, CircleShape)
                                    .clickable {
                                        exampleIdx = i
                                        code = runCatching { RustBridge.exampleHtml(i) }.getOrDefault(code)
                                        previewToken += 1
                                    }
                                    .padding(horizontal = 14.dp, vertical = 9.dp),
                            ) {
                                Text(
                                    name, color = if (selected) OnPrimary else Secondary,
                                    fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
                                )
                            }
                        }
                    }
                    SectionLabel("Editor")
                    Box(Modifier.fillMaxWidth().height(340.dp).glass(16.dp).background(Color(0xFF161618).copy(alpha = 0.55f)).padding(14.dp)) {
                        BasicTextField(
                            value = code,
                            onValueChange = { code = it },
                            modifier = Modifier.fillMaxSize().verticalScroll(rememberScrollState()),
                            textStyle = LocalTextStyle.current.copy(
                                fontFamily = FontFamily.Monospace, fontSize = 12.sp,
                                lineHeight = 17.sp, color = Ink,
                            ),
                            cursorBrush = SolidColor(Amber),
                        )
                    }
                    Text(
                        t("Pencet ikon muat ulang di stage setelah mengubah kode",
                            "Tap the reload icon on the stage after editing code"),
                        color = Muted, fontSize = 12.sp,
                    )
                }
            }

            result?.let { f ->
                Column(Modifier.fillMaxWidth().glass(22.dp).padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    SectionLabel(t("Hasil", "Result"))
                    Text(f.name, color = Ink, fontFamily = FontFamily.Monospace, fontSize = 13.sp)
                    GlassButton(t("Bagikan / simpan MP4", "Share / save MP4"), Modifier.fillMaxWidth()) {
                        val uri = FileProvider.getUriForFile(ctx, ctx.packageName + ".files", f)
                        ctx.startActivity(
                            Intent.createChooser(
                                Intent(Intent.ACTION_SEND).apply {
                                    type = "video/mp4"
                                    putExtra(Intent.EXTRA_STREAM, uri)
                                    addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                                },
                                t("Bagikan video", "Share video"),
                            ),
                        )
                    }
                }
            }
            Text(
                "Code2Video 0.1.5 beta · by @xexvyl", color = Muted, fontSize = 12.sp,
                modifier = Modifier.fillMaxWidth(), textAlign = TextAlign.Center,
            )
        }

        // Bottom bar melayang kaca: status + progress + tombol render
        Column(
            Modifier.align(Alignment.BottomCenter).fillMaxWidth()
                .padding(horizontal = 20.dp).padding(bottom = 20.dp)
                .glass(24.dp).padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            if (status.isNotEmpty()) {
                Text(status, color = Secondary, fontSize = 13.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            if (progress >= 0f) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    LinearProgressIndicator(
                        progress = { progress }, color = Amber,
                        trackColor = Color.White.copy(alpha = 0.18f),
                        modifier = Modifier.weight(1f).height(8.dp).clip(CircleShape),
                    )
                    Text("${(progress * 100).toInt()}%", color = Amber, fontFamily = FontFamily.Monospace, fontSize = 13.sp)
                }
                GlassButton(t("Batalkan", "Cancel"), Modifier.fillMaxWidth()) { cancelled = true }
            } else {
                PrimaryButton(
                    "▶  " + t("Render jadi video", "Render to video"),
                    enabled = !importing && (mode == 1 || config != null),
                    modifier = Modifier.fillMaxWidth(),
                ) { render() }
            }
        }

        if (showSettings) {
            Dialog(onDismissRequest = { showSettings = false }) {
                Column(
                    Modifier.fillMaxWidth()
                        .shadow(24.dp, RoundedCornerShape(24.dp), clip = false, ambientColor = Color.Black.copy(alpha = 0.5f), spotColor = Color.Black.copy(alpha = 0.5f))
                        .clip(RoundedCornerShape(24.dp))
                        .background(DialogFill)
                        .background(GlassSheen)
                        .border(1.dp, GlassStroke, RoundedCornerShape(24.dp))
                        .padding(20.dp),
                    verticalArrangement = Arrangement.spacedBy(16.dp),
                ) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                        Text(t("Pengaturan", "Settings"), color = Ink, fontWeight = FontWeight.Bold, fontSize = 18.sp)
                        Box(
                            Modifier.size(32.dp).glass(16.dp, 6.dp).clickable { showSettings = false },
                            contentAlignment = Alignment.Center,
                        ) { Text("✕", color = Secondary, fontSize = 13.sp) }
                    }
                    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(t("Bahasa", "Language"), color = Muted, fontSize = 11.sp, fontFamily = FontFamily.Monospace)
                        SlidingPill(labels = listOf("ID", "EN"), selected = if (en) 1 else 0, height = 40.dp) {
                            en = it == 1
                            RenderPrefs.saveEnglish(ctx, en)
                        }
                    }
                    Column(
                        Modifier.fillMaxWidth()
                            .clip(RoundedCornerShape(16.dp))
                            .background(DialogInnerFill)
                            .border(1.dp, Hairline, RoundedCornerShape(16.dp))
                            .padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                            Text(t("Mesin render", "Render engine"), color = Ink, fontWeight = FontWeight.SemiBold, fontSize = 14.sp)
                            Text(gpu?.family ?: "GPU", color = Amber, fontFamily = FontFamily.Monospace, fontSize = 12.sp)
                        }
                        Text(
                            gpu?.label ?: t("Mendeteksi GPU…", "Detecting GPU…"),
                            color = Muted, fontSize = 12.sp, fontFamily = FontFamily.Monospace,
                        )
                        val modes = listOf(RenderMode.GPU, RenderMode.STANDARD, RenderMode.HYBRID)
                        SlidingPill(
                            labels = listOf(t("GPU", "GPU"), t("Standar", "Standard"), t("Hybrid ⚠", "Hybrid ⚠")),
                            selected = modes.indexOf(renderMode).coerceAtLeast(0),
                            height = 44.dp,
                        ) { i ->
                            val value = modes[i]
                            renderMode = value
                            RenderPrefs.saveMode(ctx, value)
                            engine?.setHardwareLayer(value != RenderMode.STANDARD)
                            codeEngine?.setHardwareLayer(value != RenderMode.STANDARD)
                        }
                        if (renderMode == RenderMode.HYBRID) {
                            Text(
                                t("⚠ Tidak stabil (unstable): pipeline capture+encode agresif. Bisa lebih panas, stutter, atau gagal di render panjang. Pakai GPU untuk hasil aman.",
                                    "⚠ Unstable: aggressive capture+encode pipeline. May run hotter, stutter, or fail on long renders. Use GPU for safe results."),
                                color = Color(0xFFFF9F43), fontSize = 12.sp, fontWeight = FontWeight.SemiBold,
                                modifier = Modifier.clip(RoundedCornerShape(10.dp))
                                    .background(Color(0xFFFF9F43).copy(alpha = 0.12f)).padding(10.dp),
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
                    PrimaryButton(t("Selesai", "Done"), modifier = Modifier.fillMaxWidth()) { showSettings = false }
                }
            }
        }
    }
}

/**
 * Baca ZIP dari picker dengan batas [ProjectImporter.MAX_ZIP_BYTES]:
 * stream dibaca per potong dan ditolak begitu melewati batas,
 * bukan readBytes() tanpa batas yang OOM duluan sebelum cap impor.
 */
private fun readZipBounded(ctx: android.content.Context, uri: Uri): ByteArray {
    val input = ctx.contentResolver.openInputStream(uri)
        ?: throw IllegalStateException("File ZIP tidak bisa dibuka")
    input.use { stream ->
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(64 * 1024)
        var total = 0L
        while (true) {
            val read = stream.read(buffer)
            if (read < 0) break
            total += read.toLong()
            if (total > ProjectImporter.MAX_ZIP_BYTES.toLong()) {
                throw IllegalStateException(
                    "ZIP terlalu besar (maks " +
                        "${ProjectImporter.MAX_ZIP_BYTES / (1024 * 1024)} MB)"
                )
            }
            out.write(buffer, 0, read)
        }
        return out.toByteArray()
    }
}

private fun queryName(ctx: android.content.Context, uri: Uri): String {
    ctx.contentResolver.query(uri, null, null, null, null)?.use { c ->
        val i = c.getColumnIndex(OpenableColumns.DISPLAY_NAME)
        if (i >= 0 && c.moveToFirst()) return c.getString(i) ?: "project.zip"
    }
    return uri.lastPathSegment ?: "project.zip"
}
