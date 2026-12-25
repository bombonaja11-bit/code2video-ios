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

    static let presets: [ResolutionPreset] = [
        ResolutionPreset(id: "1080x1920", label: "1080×1920 Vertikal", width: 1080, height: 1920),
        ResolutionPreset(id: "720x1280", label: "720×1280 Vertikal", width: 720, height: 1280),
        ResolutionPreset(id: "1080x1080", label: "1080×1080 Kotak", width: 1080, height: 1080),
        ResolutionPreset(id: "1920x1080", label: "1920×1080 Landscape", width: 1920, height: 1080)
    ]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Picker("Mode", selection: $mode) {
                        Text("Kode").tag("kode")
                        Text("Proyek ZIP").tag("zip")
                    }
                    .pickerStyle(.segmented)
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
                .padding(16)
            }
            .background(Color.black.ignoresSafeArea())
            .navigationTitle("Code2Video 0.0.6 beta")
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

    // MARK: - Sections

    private var examplePicker: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Contoh").font(.headline)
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
                Text("Preview").font(.headline)
                Spacer()
                Button {
                    previewToken += 1
                } label: {
                    Label("Muat ulang", systemImage: "arrow.clockwise")
                        .font(.subheadline)
                }
            }
            PreviewWebView(html: previewHTML(), token: previewToken)
                .aspectRatio(CGFloat(resolution.width) / CGFloat(resolution.height), contentMode: .fit)
                .frame(maxHeight: 420)
                .clipShape(RoundedRectangle(cornerRadius: 18))
                .overlay(
                    RoundedRectangle(cornerRadius: 18)
                        .stroke(Color.white.opacity(0.14), lineWidth: 1)
                )
        }
    }

    private var editorSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Kode HTML + JS").font(.headline)
            TextEditor(text: $code)
                .font(.system(size: 12, design: .monospaced))
                .frame(minHeight: 260)
                .scrollContentBackground(.hidden)
                .padding(8)
                .background(.ultraThinMaterial)
                .clipShape(RoundedRectangle(cornerRadius: 16))
                .overlay(
                    RoundedRectangle(cornerRadius: 16)
                        .stroke(Color.white.opacity(0.14), lineWidth: 1)
                )
                .onChange(of: code) { _, _ in
                    if selectedExample != "custom",
                       Examples.all.first(where: { $0.id == selectedExample })?.code != code {
                        selectedExample = "custom"
                    }
                }
            Text("Tekan \"Muat ulang\" di preview setelah mengubah kode.")
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    private var settingsSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Pengaturan render").font(.headline)

            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("Durasi")
                    Spacer()
                    Text("\(Int(duration)) detik").foregroundStyle(.secondary)
                }
                Slider(value: $duration, in: 1...60, step: 1)
            }

            HStack {
                Text("FPS")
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
                Text("Resolusi")
                Spacer()
                Picker("Resolusi", selection: $resolution) {
                    ForEach(Self.presets) { preset in
                        Text(preset.label).tag(preset)
                    }
                }
                .pickerStyle(.menu)
            }

            Text("Total \(Int(duration) * fps) frame · MP4 H.264 · tanpa audio (v1)")
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
        .padding(14)
        .background(.ultraThinMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 16))
    }

    // MARK: - Proyek ZIP

    private var projectSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Proyek Remotion (ZIP)").font(.headline)
            Text("Pindahkan file .zip proyek ke folder Code2Video (Files > On My iPhone > Code2Video), lalu pencet namanya di bawah. Proyek canvas 2D dan three.js/WebGL didukung.")
                .font(.footnote).foregroundStyle(.secondary)
            HStack {
                Text("ZIP di folder Code2Video").font(.subheadline.bold())
                Spacer()
                Button { refreshFolderZips() } label: {
                    Label("Muat ulang", systemImage: "arrow.clockwise").font(.subheadline)
                }
            }
            if folderZips.isEmpty {
                Text("Belum ada .zip terdeteksi. Pindahkan zip ke Files > On My iPhone > Code2Video, lalu pencet Muat ulang.")
                    .font(.footnote).foregroundStyle(.orange)
            } else {
                ForEach(folderZips, id: \.path) { url in
                    Button { handleZipPick(.success(url)) } label: {
                        HStack {
                            Image(systemName: "doc.zipper")
                            Text(url.lastPathComponent).lineLimit(1)
                            Spacer()
                            Text(fileSizeText(url)).font(.footnote).foregroundStyle(.secondary)
                        }
                        .frame(maxWidth: .infinity).padding(.vertical, 8)
                    }
                    .buttonStyle(.bordered).tint(.cyan)
                }
            }
            Button {
                showZipPicker = true
            } label: {
                Label("Atau pilih lewat Files", systemImage: "folder")
                    .frame(maxWidth: .infinity).padding(.vertical, 8)
            }
            .buttonStyle(.bordered)

            if let cfg = projectEngine.config {
                VStack(alignment: .leading, spacing: 6) {
                    Text(projectName ?? "Proyek").font(.subheadline.bold())
                    Text("Komposisi \(cfg.id) · \(cfg.width)×\(cfg.height) · \(cfg.fps) fps")
                    Text("\(cfg.durationInFrames) frame · \(String(format: "%.1f", cfg.durationSeconds)) detik")
                    if let audio = projectEngine.project?.audioName {
                        Text("Audio: \(audio) (di-mux ke MP4)")
                    } else {
                        Text("Tanpa audio di public/")
                    }
                    if cfg.durationInFrames > 900 {
                        Text("Render panjang: \(cfg.durationInFrames) frame satu per satu di HP bisa makan waktu lama (perkiraan kasar \(max(1, cfg.durationInFrames / 60))–\(max(2, cfg.durationInFrames / 20)) menit). Layar jangan dikunci; bisa dibatalkan kapan saja.")
                            .foregroundStyle(.orange)
                    }
                }
                .font(.subheadline).foregroundStyle(.secondary)

                if let wv = projectEngine.previewWebView() {
                    ProjectPreviewWebView(webView: wv)
                        .aspectRatio(CGFloat(cfg.width) / CGFloat(cfg.height), contentMode: .fit)
                        .frame(maxHeight: 420)
                        .clipShape(RoundedRectangle(cornerRadius: 18))
                        .overlay(RoundedRectangle(cornerRadius: 18)
                            .stroke(Color.white.opacity(0.14), lineWidth: 1))
                    HStack {
                        Text("Frame \(Int(scrubFrame))").font(.footnote.monospacedDigit())
                        Slider(value: $scrubFrame,
                               in: 0...Double(max(cfg.durationInFrames - 1, 1)), step: 1)
                            .disabled(projectEngine.isRendering)
                            .onChange(of: scrubFrame) { _, v in
                                guard !projectEngine.isRendering else { return }
                                Task { try? await projectEngine.preview(frame: Int(v)) }
                            }
                    }
                }

                if projectEngine.isRendering {
                    ProgressView(value: projectEngine.progress).tint(.cyan)
                    HStack {
                        Text(projectEngine.statusText).font(.subheadline).foregroundStyle(.secondary)
                        Spacer()
                        Text("\(Int(projectEngine.progress * 100))%").font(.subheadline.monospacedDigit())
                    }
                    Button(role: .destructive) { projectEngine.cancel() } label: {
                        Label("Batalkan render", systemImage: "xmark.circle.fill")
                            .frame(maxWidth: .infinity).padding(.vertical, 6)
                    }.buttonStyle(.bordered)
                } else {
                    Button { startProjectRender() } label: {
                        Label("Render proyek jadi video", systemImage: "film.fill")
                            .font(.headline).frame(maxWidth: .infinity).padding(.vertical, 8)
                    }
                    .buttonStyle(.borderedProminent).tint(.cyan).foregroundStyle(.black)
                }
                if let warning = projectEngine.audioWarning {
                    Text(warning).font(.footnote).foregroundStyle(.orange)
                }
                if let url = projectResultURL {
                    resultSection(url: url)
                }
            }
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
            Task {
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
                ProgressView(value: engine.progress)
                    .tint(.cyan)
                HStack {
                    Text(engine.statusText)
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Text("\(Int(engine.progress * 100))%")
                        .font(.subheadline.monospacedDigit())
                }
                Button(role: .destructive) {
                    engine.cancel()
                } label: {
                    Label("Batalkan render", systemImage: "xmark.circle.fill")
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 6)
                }
                .buttonStyle(.bordered)
            } else {
                Button {
                    startRender()
                } label: {
                    Label("Render jadi video", systemImage: "film.fill")
                        .font(.headline)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 8)
                }
                .buttonStyle(.borderedProminent)
                .tint(.cyan)
                .foregroundStyle(.black)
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
            Text("Hasil").font(.headline)
            VideoPlayer(player: AVPlayer(url: url))
                .aspectRatio(resultAspect, contentMode: .fit)
                .frame(maxHeight: 420)
                .clipShape(RoundedRectangle(cornerRadius: 18))
            HStack(spacing: 12) {
                Button {
                    saveToPhotos(url: url)
                } label: {
                    Label("Simpan ke Foto", systemImage: "photo.badge.arrow.down")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.borderedProminent)
                .tint(.green)
                .foregroundStyle(.black)

                Button {
                    showShare = true
                } label: {
                    Label("Bagikan", systemImage: "square.and.arrow.up")
                        .frame(maxWidth: .infinity)
                }
                .buttonStyle(.bordered)
            }
        }
    }

    private var helpSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Cara menulis kode").font(.headline)
            Text("""
            • Kode adalah dokumen HTML lengkap dengan <canvas id="c"></canvas>.
            • Definisikan fungsi renderFrame(t, frame, fps). t = waktu dalam detik.
            • Gambar hanya berdasarkan t (jangan pakai Math.random() tanpa seed, jangan pakai Date.now()), supaya tiap frame deterministik.
            • Ukuran canvas diatur app sesuai resolusi pilihan; baca c.width dan c.height di dalam renderFrame.
            • v1 belum ada audio. Tambahkan musik/suara di editor video lain setelah render.
            """)
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
        .padding(14)
        .background(.ultraThinMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 16))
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
