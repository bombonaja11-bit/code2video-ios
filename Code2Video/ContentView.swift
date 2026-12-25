import SwiftUI
import WebKit
import AVKit
import Photos
import UniformTypeIdentifiers

struct ResolutionPreset: Identifiable, Hashable {
    let id: String
    let label: String
    let width: Int
    let height: Int
}

// MARK: - Theme (unslop: graphite ramp, satu aksen, chrome tenang)

private enum Theme {
    static let bg = Color(red: 0.078, green: 0.078, blue: 0.082)        // #141415
    static let card = Color(red: 0.098, green: 0.098, blue: 0.106)      // #19191b
    static let raised = Color(red: 0.137, green: 0.137, blue: 0.145)    // #232325
    static let text = Color(red: 0.929, green: 0.929, blue: 0.929)      // #ededed
    static let secondary = Color(red: 0.631, green: 0.631, blue: 0.651) // #a1a1a6
    static let muted = Color(red: 0.576, green: 0.576, blue: 0.596)     // #939398, >=4.5:1 di semua surface
    static let hairline = Color.white.opacity(0.08)
    // Aksen tunggal: amber redup dari dunia edit bay (lampu tally / marker timeline).
    // Hanya untuk seleksi, progress, dan angka yang penting.
    static let accent = Color(red: 0.851, green: 0.643, blue: 0.255)    // #d9a441
    static let warning = Color(red: 0.780, green: 0.604, blue: 0.310)   // amber toned
    static let danger = Color(red: 0.941, green: 0.400, blue: 0.420)    // #f0666b, >=4.5:1 di raised
    static let onPrimary = Color(red: 0.078, green: 0.078, blue: 0.082)
    static let selectedBg = Color(red: 0.851, green: 0.643, blue: 0.255).opacity(0.12)
}

private struct SectionLabel: View {
    let title: String
    var body: some View {
        Text(title)
            .font(.footnote.weight(.medium))
            .foregroundStyle(Theme.secondary)
    }
}

/// Tick marks timeline: tanda khas edit bay di bawah preview/scrub.
private struct TimelineTicks: View {
    var body: some View {
        Canvas { context, size in
            let step: CGFloat = 12
            var x: CGFloat = 0
            var i = 0
            while x <= size.width {
                let tall = i % 5 == 0
                let h: CGFloat = tall ? 8 : 4
                let rect = CGRect(x: x, y: size.height - h, width: 1, height: h)
                context.fill(Path(rect), with: .color(Theme.muted.opacity(tall ? 0.55 : 0.30)))
                x += step
                i += 1
            }
        }
        .frame(height: 8)
        .accessibilityHidden(true)
    }
}

private extension View {
    func cardStyle() -> some View {
        self
            .padding(16)
            .background(Theme.card)
            .clipShape(RoundedRectangle(cornerRadius: 16))
            .overlay(
                RoundedRectangle(cornerRadius: 16)
                    .stroke(Theme.hairline, lineWidth: 1)
            )
    }

    /// Tombol utama: off-white di atas gelap, teks gelap.
    func primaryButton() -> some View {
        self
            .font(.subheadline.weight(.medium))
            .foregroundStyle(Theme.onPrimary)
            .frame(maxWidth: .infinity)
            .frame(height: 48)
            .background(Theme.text)
            .clipShape(RoundedRectangle(cornerRadius: 10))
    }

    /// Tombol sekunder: permukaan raised + hairline.
    func secondaryButton() -> some View {
        self
            .font(.subheadline)
            .foregroundStyle(Theme.text)
            .frame(maxWidth: .infinity)
            .frame(height: 44)
            .background(Theme.raised)
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .stroke(Theme.hairline, lineWidth: 1)
            )
    }

    func previewFrame() -> some View {
        self
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .overlay(
                RoundedRectangle(cornerRadius: 12)
                    .stroke(Theme.hairline, lineWidth: 1)
            )
    }
}

struct ContentView: View {
    @State private var code: String = Examples.all[0].code
    @State private var selectedExample: String = Examples.all[0].id
    @State private var duration: Double = 5
    @State private var fps: Int = 30
    @State private var resolution: ResolutionPreset = ContentView.presets[0]
    @State private var previewToken: Int = 0

    @StateObject private var engine = RenderEngine()
    @StateObject private var projectEngine = ProjectEngine()
    @State private var mode: String = "kode"
    @State private var showZipPicker = false
    @State private var folderZips: [URL] = []
    @State private var projectName: String?
    @State private var scrubFrame: Double = 0
    @State private var projectResultURL: URL?
    @State private var resultURL: URL?
    @State private var errorMessage: String?
    @State private var showShare = false
    @State private var saveMessage: String?
    @State private var selectedZipPath: String?
    @State private var isLoadingProject = false

    static let presets: [ResolutionPreset] = [
        ResolutionPreset(id: "1080x1920", label: "1080×1920 Vertikal", width: 1080, height: 1920),
        ResolutionPreset(id: "720x1280", label: "720×1280 Vertikal", width: 720, height: 1280),
        ResolutionPreset(id: "1080x1080", label: "1080×1080 Kotak", width: 1080, height: 1080),
        ResolutionPreset(id: "1920x1080", label: "1920×1080 Landscape", width: 1920, height: 1080)
    ]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    header
                    Picker("Mode", selection: $mode) {
                        Text("Kode").tag("kode")
                        Text("Proyek ZIP").tag("zip")
                    }
                    .pickerStyle(.segmented)
                    Group {
                    if mode == "zip" {
                        projectSection
                    } else {
                        examplePicker
                        previewSection
                        editorSection
                        settingsSection
                        renderSection
                        if let resultURL = resultURL {
                            resultSection(url: resultURL)
                        }
                        helpSection
                    }
                    }
                    .transition(.opacity)
                    .animation(.easeInOut(duration: 0.2), value: mode)
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 16)
            }
            .background(Theme.bg.ignoresSafeArea())
            .foregroundStyle(Theme.text)
            .tint(Theme.accent)
            .preferredColorScheme(.dark)
            .navigationTitle("Code2Video")
            .navigationBarTitleDisplayMode(.inline)
            .alert("Render gagal", isPresented: Binding(
                get: { errorMessage != nil },
                set: { if !$0 { errorMessage = nil } }
            )) {
                Button("Oke", role: .cancel) { errorMessage = nil }
            } message: {
                Text(errorMessage ?? "")
            }
            .alert("Foto", isPresented: Binding(
                get: { saveMessage != nil },
                set: { if !$0 { saveMessage = nil } }
            )) {
                Button("Oke", role: .cancel) { saveMessage = nil }
            } message: {
                Text(saveMessage ?? "")
            }
            .onAppear { refreshFolderZips() }
            .fileImporter(isPresented: $showZipPicker,
                          allowedContentTypes: [.zip, .data, UTType(filenameExtension: "zip") ?? .data]) { result in
                handleZipPick(result)
            }
            .sheet(isPresented: $showShare) {
                if let url = mode == "zip" ? projectResultURL : resultURL {
                    ShareSheet(items: [url])
                }
            }
        }
    }

    private var header: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text("Code2Video")
                .font(.title3.weight(.medium))
                .foregroundStyle(Theme.text)
            Text("0.0.10 beta")
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(Theme.muted)
            Spacer()
        }
    }

    // MARK: - Sections

    private var examplePicker: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(title: "Contoh")
            Picker("Contoh", selection: $selectedExample) {
                ForEach(Examples.all) { example in
                    Text(example.name).tag(example.id)
                }
                Text("Kodeku").tag("custom")
            }
            .pickerStyle(.segmented)
            .onChange(of: selectedExample) { _, newValue in
                if let example = Examples.all.first(where: { $0.id == newValue }) {
                    code = example.code
                    previewToken += 1
                }
            }
        }
    }

    private var previewSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                SectionLabel(title: "Preview")
                Spacer()
                Text("\(resolution.width)×\(resolution.height)")
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Theme.muted)
                Button {
                    previewToken += 1
                } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.subheadline)
                        .foregroundStyle(Theme.secondary)
                        .frame(width: 44, height: 44)
                }
                .accessibilityLabel("Muat ulang preview")
            }
            PreviewWebView(html: previewHTML(), token: previewToken)
                .aspectRatio(CGFloat(resolution.width) / CGFloat(resolution.height), contentMode: .fit)
                .frame(maxHeight: 420)
                .previewFrame()
            TimelineTicks()
        }
    }

    private var editorSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(title: "Kode HTML + JS")
            TextEditor(text: $code)
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(Theme.text)
                .frame(minHeight: 260)
                .scrollContentBackground(.hidden)
                .padding(12)
                .background(Theme.card)
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .overlay(
                    RoundedRectangle(cornerRadius: 12)
                        .stroke(Theme.hairline, lineWidth: 1)
                )
                .onChange(of: code) { _, _ in
                    if selectedExample != "custom",
                       Examples.all.first(where: { $0.id == selectedExample })?.code != code {
                        selectedExample = "custom"
                    }
                }
            Text("Pencet ikon muat ulang di preview setelah mengubah kode")
                .font(.caption)
                .foregroundStyle(Theme.muted)
        }
    }

    private var settingsSection: some View {
        VStack(alignment: .leading, spacing: 16) {
            SectionLabel(title: "Pengaturan render")

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("Durasi").font(.subheadline)
                    Spacer()
                    Text("\(Int(duration)) dtk")
                        .font(.system(.footnote, design: .monospaced))
                        .foregroundStyle(Theme.secondary)
                }
                Slider(value: $duration, in: 1...60, step: 1)
                    .accessibilityLabel("Durasi")
                    .accessibilityValue("\(Int(duration)) detik")
            }

            HStack {
                Text("FPS").font(.subheadline)
                Spacer()
                Picker("FPS", selection: $fps) {
                    Text("24").tag(24)
                    Text("30").tag(30)
                    Text("60").tag(60)
                }
                .pickerStyle(.segmented)
                .frame(width: 180)
            }

            HStack {
                Text("Resolusi").font(.subheadline)
                Spacer()
                Picker("Resolusi", selection: $resolution) {
                    ForEach(Self.presets) { preset in
                        Text(preset.label).tag(preset)
                    }
                }
                .pickerStyle(.menu)
            }

            Text("\(Int(duration) * fps) frame · MP4 H.264 · tanpa audio")
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(Theme.muted)
        }
        .cardStyle()
    }

    // MARK: - Proyek ZIP

    private var projectSection: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                SectionLabel(title: "Proyek Remotion")
                Text("Pindahkan .zip ke Files > On My iPhone > Code2Video, lalu pencet namanya")
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
                    .lineSpacing(3)
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("Di folder Code2Video")
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    Button { refreshFolderZips() } label: {
                        Image(systemName: "arrow.clockwise")
                            .font(.subheadline)
                            .foregroundStyle(Theme.secondary)
                            .frame(width: 44, height: 44)
                    }
                    .accessibilityLabel("Muat ulang daftar ZIP")
                }
                if folderZips.isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        Image(systemName: "tray")
                            .font(.title3)
                            .foregroundStyle(Theme.muted)
                            .accessibilityHidden(true)
                        Text("Belum ada .zip di folder Code2Video")
                            .font(.subheadline.weight(.medium))
                        Text("1. Buka Files > On My iPhone > Code2Video\n2. Pindahkan file .zip proyek ke folder itu\n3. Kembali ke sini, pencet muat ulang")
                            .font(.footnote)
                            .foregroundStyle(Theme.secondary)
                            .lineSpacing(3)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .cardStyle()
                } else {
                    ForEach(folderZips, id: \.path) { url in
                        Button { handleZipPick(.success(url)) } label: {
                            HStack(spacing: 8) {
                                Image(systemName: selectedZipPath == url.path ? "checkmark.circle.fill" : "doc.zipper")
                                    .font(.subheadline)
                                    .foregroundStyle(selectedZipPath == url.path ? Theme.accent : Theme.muted)
                                    .frame(width: 20)
                                    .accessibilityHidden(true)
                                Text(url.lastPathComponent)
                                    .font(.subheadline)
                                    .lineLimit(1)
                                Spacer()
                                Text(fileSizeText(url))
                                    .font(.system(.caption, design: .monospaced))
                                    .foregroundStyle(Theme.muted)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 48)
                            .background(selectedZipPath == url.path ? Theme.selectedBg : Theme.raised)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                            .overlay(
                                RoundedRectangle(cornerRadius: 10)
                                    .stroke(selectedZipPath == url.path ? Theme.accent : Theme.hairline,
                                            lineWidth: selectedZipPath == url.path ? 1.5 : 1)
                            )
                        }
                        .buttonStyle(.plain)
                        .disabled(isLoadingProject || projectEngine.isRendering)
                        .opacity(isLoadingProject || projectEngine.isRendering ? 0.5 : 1)
                        .accessibilityLabel("Proyek \(url.lastPathComponent), \(fileSizeText(url))")
                        .accessibilityAddTraits(selectedZipPath == url.path ? [.isSelected] : [])
                    }
                }
                if isLoadingProject {
                    HStack(spacing: 8) {
                        ProgressView().tint(Theme.accent)
                        Text("Memuat proyek…")
                            .font(.footnote)
                            .foregroundStyle(Theme.secondary)
                    }
                    .accessibilityElement(children: .combine)
                }
                Button {
                    showZipPicker = true
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "folder")
                            .font(.subheadline)
                            .foregroundStyle(Theme.secondary)
                        Text("Pilih lewat Files")
                    }
                    .secondaryButton()
                }
                .buttonStyle(.plain)
            }

            if let cfg = projectEngine.config {
                VStack(alignment: .leading, spacing: 4) {
                    Text(projectName ?? "Proyek")
                        .font(.subheadline.weight(.medium))
                    Text("\(cfg.id) · \(cfg.width)×\(cfg.height) · \(cfg.fps) fps")
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Theme.secondary)
                    Text("\(cfg.durationInFrames) frame · \(String(format: "%.1f", cfg.durationSeconds)) dtk")
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Theme.secondary)
                    if let audio = projectEngine.project?.audioName {
                        Text("Audio \(audio)")
                            .font(.system(.caption, design: .monospaced))
                            .foregroundStyle(Theme.muted)
                    } else {
                        Text("Tanpa audio")
                            .font(.system(.caption, design: .monospaced))
                            .foregroundStyle(Theme.muted)
                    }
                    if cfg.durationInFrames > 900 {
                        Text("Render panjang, perkiraan \(max(1, cfg.durationInFrames / 60))–\(max(2, cfg.durationInFrames / 20)) menit")
                            .font(.footnote)
                            .foregroundStyle(Theme.warning)
                            .padding(.top, 4)
                        Text("Layar jangan dikunci. Bisa dibatalkan kapan saja")
                            .font(.caption)
                            .foregroundStyle(Theme.muted)
                    }
                }

                if let wv = projectEngine.previewWebView() {
                    VStack(alignment: .leading, spacing: 8) {
                        ProjectPreviewWebView(webView: wv)
                            .aspectRatio(CGFloat(cfg.width) / CGFloat(cfg.height), contentMode: .fit)
                            .frame(maxHeight: 420)
                            .previewFrame()
                        TimelineTicks()
                        HStack(spacing: 12) {
                            Text("f \(Int(scrubFrame))")
                                .font(.system(.caption, design: .monospaced))
                                .foregroundStyle(Theme.secondary)
                                .frame(width: 64, alignment: .leading)
                            Slider(value: $scrubFrame,
                                   in: 0...Double(max(cfg.durationInFrames - 1, 1)), step: 1)
                                .disabled(projectEngine.isRendering)
                                .opacity(projectEngine.isRendering ? 0.4 : 1)
                                .accessibilityLabel("Frame preview")
                                .accessibilityValue("Frame \(Int(scrubFrame)) dari \(cfg.durationInFrames)")
                                .onChange(of: scrubFrame) { _, v in
                                    guard !projectEngine.isRendering else { return }
                                    Task { try? await projectEngine.preview(frame: Int(v)) }
                                }
                            Text("\(cfg.durationInFrames)")
                                .font(.system(.caption, design: .monospaced))
                                .foregroundStyle(Theme.muted)
                        }
                    }
                }

                if projectEngine.isRendering {
                    renderProgress(status: projectEngine.statusText,
                                   progress: projectEngine.progress) {
                        projectEngine.cancel()
                    }
                } else {
                    Button { startProjectRender() } label: {
                        Text("Render jadi video").primaryButton()
                    }
                    .buttonStyle(.plain)
                }
                if let warning = projectEngine.audioWarning {
                    Text(warning)
                        .font(.caption)
                        .foregroundStyle(Theme.warning)
                }
                if let url = projectResultURL {
                    resultSection(url: url)
                }
            }
        }
    }

    private func renderProgress(status: String, progress: Double,
                                cancel: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ProgressView(value: progress)
                .tint(Theme.accent)
                .accessibilityLabel("Kemajuan render")
                .accessibilityValue("\(Int(progress * 100)) persen")
            HStack(spacing: 8) {
                if progress < 0.01 {
                    ProgressView().tint(Theme.accent)
                }
                Text(status)
                    .font(.footnote)
                    .foregroundStyle(Theme.secondary)
                Spacer()
                Text("\(Int(progress * 100))%")
                    .font(.system(.footnote, design: .monospaced))
                    .foregroundStyle(Theme.accent)
            }
            Button(role: .destructive, action: cancel) {
                Text("Batalkan render")
                    .font(.subheadline)
                    .foregroundStyle(Theme.danger)
                    .frame(maxWidth: .infinity)
                    .frame(height: 44)
                    .background(Theme.raised)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                    .overlay(
                        RoundedRectangle(cornerRadius: 10)
                            .stroke(Theme.hairline, lineWidth: 1)
                    )
            }
            .buttonStyle(.plain)
        }
    }

    private func refreshFolderZips() {
        let docs = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first
        guard let docs else { folderZips = []; return }
        let items = (try? FileManager.default.contentsOfDirectory(
            at: docs, includingPropertiesForKeys: [.fileSizeKey])) ?? []
        folderZips = items
            .filter { $0.pathExtension.lowercased() == "zip" }
            .sorted { $0.lastPathComponent < $1.lastPathComponent }
    }

    private func fileSizeText(_ url: URL) -> String {
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        return ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)
    }

    private func handleZipPick(_ result: Result<URL, Error>) {
        switch result {
        case .failure(let error):
            errorMessage = error.localizedDescription
        case .success(let url):
            projectResultURL = nil
            selectedZipPath = url.path
            isLoadingProject = true
            Task {
                defer { isLoadingProject = false }
                do {
                    let project = try ProjectImporter.importZip(url: url)
                    projectName = project.name
                    scrubFrame = 30
                    _ = try await projectEngine.load(project: project)
                } catch {
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func startProjectRender() {
        projectResultURL = nil
        Task {
            do {
                projectResultURL = try await projectEngine.render()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private var renderSection: some View {
        VStack(spacing: 12) {
            if engine.isRendering {
                renderProgress(status: engine.statusText,
                               progress: engine.progress) {
                    engine.cancel()
                }
            } else {
                Button {
                    startRender()
                } label: {
                    Text("Render jadi video").primaryButton()
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var resultAspect: CGFloat {
        if mode == "zip", let cfg = projectEngine.config {
            return CGFloat(cfg.width) / CGFloat(cfg.height)
        }
        return CGFloat(resolution.width) / CGFloat(resolution.height)
    }

    private func resultSection(url: URL) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            SectionLabel(title: "Hasil")
            VideoPlayer(player: AVPlayer(url: url))
                .aspectRatio(resultAspect, contentMode: .fit)
                .frame(maxHeight: 420)
                .previewFrame()
            HStack(spacing: 12) {
                Button {
                    saveToPhotos(url: url)
                } label: {
                    Text("Simpan ke Foto").primaryButton()
                }
                .buttonStyle(.plain)

                Button {
                    showShare = true
                } label: {
                    Text("Bagikan").secondaryButton()
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var helpSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(title: "Cara menulis kode")
            Text("""
            • Dokumen HTML lengkap dengan <canvas id="c"></canvas>
            • Definisikan renderFrame(t, frame, fps), t dalam detik
            • Gambar hanya dari t, tanpa Math.random() tanpa seed atau Date.now()
            • Ukuran canvas diatur app, baca c.width dan c.height
            • Mode kode tanpa audio, tambahkan di editor lain
            """)
            .font(.footnote)
            .foregroundStyle(Theme.secondary)
            .lineSpacing(4)
        }
        .cardStyle()
    }

    // MARK: - Actions

    private func startRender() {
        resultURL = nil
        let html = code
        let width = resolution.width
        let height = resolution.height
        let fpsValue = fps
        let durationValue = duration
        Task {
            do {
                let url = try await engine.render(
                    html: html, width: width, height: height,
                    fps: fpsValue, duration: durationValue
                )
                resultURL = url
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private func saveToPhotos(url: URL) {
        PHPhotoLibrary.requestAuthorization(for: .addOnly) { status in
            DispatchQueue.main.async {
                guard status == .authorized || status == .limited else {
                    saveMessage = "Izin Foto ditolak. Aktifkan di Pengaturan > Privasi > Foto > Code2Video."
                    return
                }
                PHPhotoLibrary.shared().performChanges {
                    PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: url)
                } completionHandler: { success, error in
                    DispatchQueue.main.async {
                        if success {
                            saveMessage = "Video tersimpan ke Foto."
                        } else {
                            saveMessage = "Gagal menyimpan: \(error?.localizedDescription ?? "error tidak diketahui")"
                        }
                    }
                }
            }
        }
    }

    private func previewHTML() -> String {
        // Canvas preview diskalakan maks 540px sisi terpanjang, aspek sama dengan output.
        let maxSide = 540.0
        let scale = maxSide / Double(max(resolution.width, resolution.height))
        let pw = Int(Double(resolution.width) * scale)
        let ph = Int(Double(resolution.height) * scale)
        let script = """
        <script>
        (function(){
          var c = document.getElementById('c');
          if (!c || typeof renderFrame !== 'function') return;
          c.width = \(pw); c.height = \(ph);
          var start = performance.now();
          function loop(now){
            var t = ((now - start) / 1000) % \(duration);
            try { renderFrame(t, Math.floor(t * \(fps)), \(fps)); } catch(e) {}
            requestAnimationFrame(loop);
          }
          requestAnimationFrame(loop);
        })();
        </script>
        """
        if let range = code.range(of: "</body>", options: .caseInsensitive) {
            return code.replacingCharacters(in: range, with: script + "</body>")
        }
        return code + script
    }
}

// MARK: - Preview WebView

struct PreviewWebView: UIViewRepresentable {
    let html: String
    let token: Int

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeUIView(context: Context) -> WKWebView {
        let webView = WKWebView()
        webView.isOpaque = true
        webView.backgroundColor = .black
        webView.scrollView.isScrollEnabled = false
        context.coordinator.lastToken = token
        webView.loadHTMLString(html, baseURL: nil)
        return webView
    }

    func updateUIView(_ webView: WKWebView, context: Context) {
        if context.coordinator.lastToken != token {
            context.coordinator.lastToken = token
            webView.loadHTMLString(html, baseURL: nil)
        }
    }

    final class Coordinator {
        var lastToken: Int = -1
    }
}

// MARK: - Share sheet

struct ShareSheet: UIViewControllerRepresentable {
    let items: [Any]

    func makeUIViewController(context: Context) -> UIActivityViewController {
        UIActivityViewController(activityItems: items, applicationActivities: nil)
    }

    func updateUIViewController(_ uiViewController: UIActivityViewController, context: Context) {}
}


/// Menampilkan WKWebView milik ProjectEngine apa adanya untuk scrub preview.
struct ProjectPreviewWebView: UIViewRepresentable {
    let webView: WKWebView
    func makeUIView(context: Context) -> WKWebView { webView }
    func updateUIView(_ uiView: WKWebView, context: Context) {}
}
