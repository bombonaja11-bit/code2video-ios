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

// MARK: - Theme (Liquid Glass simulasi iOS 17: material frosted + specular, aksen amber)

private enum Theme {
    static let bg = Color(red: 0.078, green: 0.078, blue: 0.082)        // #141415
    static let card = Color(red: 0.098, green: 0.098, blue: 0.106)      // #19191b
    static let raised = Color(red: 0.137, green: 0.137, blue: 0.145)    // #232325
    static let text = Color(red: 0.929, green: 0.929, blue: 0.929)      // #ededed
    static let secondary = Color(red: 0.757, green: 0.757, blue: 0.776) // terang di atas material kaca
    static let muted = Color(red: 0.678, green: 0.678, blue: 0.698)     // tetap terbaca di atas kaca gelap
    static let hairline = Color.white.opacity(0.20) // tepi kaca terang (specular)
    // Aksen tunggal: amber redup dari dunia edit bay (lampu tally / marker timeline).
    // Hanya untuk seleksi, progress, dan angka yang penting.
    static let accent = Color(red: 0.851, green: 0.643, blue: 0.255)    // #d9a441
    static let warning = Color(red: 0.780, green: 0.604, blue: 0.310)   // amber toned
    static let danger = Color(red: 0.941, green: 0.400, blue: 0.420)    // #f0666b, >=4.5:1 di raised
    static let onPrimary = Color(red: 0.078, green: 0.078, blue: 0.082)
    static let selectedBg = Color(red: 0.851, green: 0.643, blue: 0.255).opacity(0.22)
    static let bgTop = Color(red: 0.106, green: 0.102, blue: 0.094)     // graphite hangat, atas
    static let bgBottom = Color(red: 0.055, green: 0.055, blue: 0.059)  // graphite, bawah
    static let accentSoft = Color(red: 0.851, green: 0.643, blue: 0.255).opacity(0.28)
    static let topHighlight = Color.white.opacity(0.45)
    // Orb ambient di belakang kaca: warna yang dibiaskan panel frosted.
    static let orbAmber = Color(red: 0.851, green: 0.557, blue: 0.180)
    static let orbTeal = Color(red: 0.106, green: 0.639, blue: 0.639)
    static let orbRose = Color(red: 0.851, green: 0.322, blue: 0.420)
    static let glassStroke = LinearGradient(
        colors: [Color.white.opacity(0.65), Color.white.opacity(0.18), Color.white.opacity(0.35)],
        startPoint: .topLeading, endPoint: .bottomTrailing)
    static let glassSheen = LinearGradient(
        colors: [Color.white.opacity(0.22), Color.white.opacity(0.05), Color.clear],
        startPoint: .top, endPoint: .bottom)
}

/// Latar ambient: basis gelap + orb warna blur besar, supaya panel kaca
/// membiaskan warna seperti Liquid Glass iOS 26 (disimulasi di iOS 17).
private struct AmbientBackground: View {
    var body: some View {
        ZStack {
            LinearGradient(colors: [Theme.bgTop, Theme.bg, Theme.bgBottom],
                           startPoint: .top, endPoint: .bottom)
            Circle().fill(Theme.orbAmber.opacity(0.55))
                .frame(width: 340, height: 340)
                .blur(radius: 90)
                .offset(x: -130, y: -320)
            Circle().fill(Theme.orbTeal.opacity(0.45))
                .frame(width: 320, height: 320)
                .blur(radius: 95)
                .offset(x: 150, y: -60)
            Circle().fill(Theme.orbRose.opacity(0.38))
                .frame(width: 300, height: 300)
                .blur(radius: 100)
                .offset(x: -120, y: 300)
            Circle().fill(Theme.orbAmber.opacity(0.35))
                .frame(width: 260, height: 260)
                .blur(radius: 85)
                .offset(x: 140, y: 420)
        }
        .ignoresSafeArea()
        .accessibilityHidden(true)
    }
}

private struct SectionLabel: View {
    let title: String
    var body: some View {
        HStack(spacing: 8) {
            RoundedRectangle(cornerRadius: 1)
                .fill(Theme.accent)
                .frame(width: 3, height: 12)
            Text(title)
                .font(.system(.footnote, design: .monospaced).weight(.medium))
                .foregroundStyle(Theme.secondary)
        }
        .accessibilityElement(children: .combine)
    }
}

/// Logo mark: kotak amber + segitiga play + garis timeline, digambar shape.
private struct LogoMark: View {
    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 13)
                .fill(LinearGradient(colors: [Theme.accent, Theme.orbAmber],
                                     startPoint: .topLeading, endPoint: .bottomTrailing))
            RoundedRectangle(cornerRadius: 13).fill(Theme.glassSheen)
            RoundedRectangle(cornerRadius: 13)
                .stroke(Color.white.opacity(0.7), lineWidth: 1)
            Path { path in
                path.move(to: CGPoint(x: 17, y: 13))
                path.addLine(to: CGPoint(x: 17, y: 27))
                path.addLine(to: CGPoint(x: 29, y: 20))
                path.closeSubpath()
            }
            .fill(Theme.onPrimary)
            Path { path in
                path.move(to: CGPoint(x: 8, y: 34))
                path.addLine(to: CGPoint(x: 36, y: 34))
            }
            .stroke(Theme.onPrimary.opacity(0.55), lineWidth: 2)
        }
        .frame(width: 44, height: 44)
        .shadow(color: Theme.accent.opacity(0.4), radius: 10, y: 4)
        .accessibilityHidden(true)
    }
}

/// Ilustrasi empty state: folder terbuka + panah masuk, shape saja.
private struct EmptyFolderArt: View {
    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 8)
                .fill(Color.white.opacity(0.10))
                .frame(width: 96, height: 64)
                .offset(y: 10)
            RoundedRectangle(cornerRadius: 6)
                .fill(Theme.accentSoft)
                .frame(width: 44, height: 16)
                .offset(x: -24, y: -24)
            RoundedRectangle(cornerRadius: 8)
                .stroke(Theme.hairline, lineWidth: 1)
                .frame(width: 96, height: 64)
                .offset(y: 10)
            Path { path in
                path.move(to: CGPoint(x: 0, y: -22))
                path.addLine(to: CGPoint(x: 0, y: 8))
                path.move(to: CGPoint(x: -9, y: -2))
                path.addLine(to: CGPoint(x: 0, y: 9))
                path.addLine(to: CGPoint(x: 9, y: -2))
            }
            .stroke(Theme.accent, style: StrokeStyle(lineWidth: 3, lineCap: .round, lineJoin: .round))
            .offset(y: -6)
        }
        .frame(height: 96)
        .accessibilityHidden(true)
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
    /// Panel Liquid Glass: material frosted + sheen + specular stroke + shadow lembut.
    func glassPanel(radius: CGFloat = 20) -> some View {
        self
            .background {
                ZStack {
                    RoundedRectangle(cornerRadius: radius).fill(.ultraThinMaterial)
                    RoundedRectangle(cornerRadius: radius).fill(Theme.glassSheen)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: radius))
            .overlay(
                RoundedRectangle(cornerRadius: radius)
                    .stroke(Theme.glassStroke, lineWidth: 1)
            )
            .overlay(alignment: .top) {
                Capsule()
                    .fill(LinearGradient(colors: [.clear, Theme.topHighlight, .clear],
                                         startPoint: .leading, endPoint: .trailing))
                    .frame(height: 1.5)
                    .padding(.horizontal, radius)
                    .padding(.top, 1)
            }
            .shadow(color: .black.opacity(0.35), radius: 18, y: 8)
    }

    func cardStyle() -> some View {
        self.padding(16).glassPanel(radius: 22)
    }

    /// Tombol utama: kaca amber dengan highlight specular, teks gelap.
    func primaryButton() -> some View {
        self
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Theme.onPrimary)
            .frame(maxWidth: .infinity)
            .frame(height: 54)
            .background {
                ZStack {
                    RoundedRectangle(cornerRadius: 16).fill(.ultraThinMaterial)
                    RoundedRectangle(cornerRadius: 16)
                        .fill(LinearGradient(colors: [Theme.accent.opacity(0.95),
                                                      Theme.accent.opacity(0.72)],
                                             startPoint: .top, endPoint: .bottom))
                    RoundedRectangle(cornerRadius: 16).fill(Theme.glassSheen)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 16))
            .overlay(
                RoundedRectangle(cornerRadius: 16)
                    .stroke(LinearGradient(colors: [Color.white.opacity(0.85),
                                                    Color.white.opacity(0.25)],
                                           startPoint: .top, endPoint: .bottom),
                            lineWidth: 1)
            )
            .shadow(color: Theme.accent.opacity(0.35), radius: 14, y: 6)
    }

    /// Tombol sekunder: kaca jernih frosted.
    func secondaryButton() -> some View {
        self
            .font(.subheadline.weight(.medium))
            .foregroundStyle(Theme.text)
            .frame(maxWidth: .infinity)
            .frame(height: 48)
            .glassPanel(radius: 14)
    }

    /// Bingkai stage kaca: sudut lebih bulat, tepi specular terang, shadow dalam lembut.
    func previewFrame() -> some View {
        self
            .clipShape(RoundedRectangle(cornerRadius: 16))
            .overlay(
                RoundedRectangle(cornerRadius: 16)
                    .stroke(Theme.glassStroke, lineWidth: 1.2)
            )
            .shadow(color: .black.opacity(0.4), radius: 16, y: 8)
    }
}

struct ContentView: View {
    @AppStorage(L10n.storageKey) private var appLanguage: String = Lang.id.rawValue
    /// Mesin render: "metal" (default), "cpu", atau "hybrid" (unstable).
    /// Dipilih di menu Setting (gear), bukan di layar utama.
    @AppStorage("renderEngine") private var renderEngineChoice: String = "metal"
    @State private var showSettings = false
    private var lang: Lang { Lang(rawValue: appLanguage) ?? .id }
    private func t(_ id: String, _ en: String) -> String { L10n.t(id, en, lang: lang) }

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
    @State private var previewFrame: Int = 0
    @State private var bottomBarHeight: CGFloat = 96

    /// Ada render/load yang jalan (mode mana pun): picker, mode switch,
    /// dan pengaturan render dikunci supaya tidak ada render ganda atau
    /// parameter berubah di tengah jalan.
    private var isBusy: Bool {
        engine.isRendering || projectEngine.isRendering
            || projectEngine.isLoading || isLoadingProject
    }

    static let presets: [ResolutionPreset] = [
        ResolutionPreset(id: "1080x1920", label: "1080×1920 Vertikal", width: 1080, height: 1920),
        ResolutionPreset(id: "720x1280", label: "720×1280 Vertikal", width: 720, height: 1280),
        ResolutionPreset(id: "1080x1080", label: "1080×1080 Kotak", width: 1080, height: 1080),
        ResolutionPreset(id: "1920x1080", label: "1920×1080 Landscape", width: 1920, height: 1080)
    ]

    var body: some View {
        NavigationStack {
            ZStack(alignment: .bottom) {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    header
                    modeSwitch
                    statsStrip
                    Group {
                    if mode == "zip" {
                        projectSection
                    } else {
                        examplePicker
                        previewSection
                        editorSection
                        settingsSection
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
                .padding(.top, 16)
                // Ruang di akhir scroll setinggi bottom bar melayang + margin,
                // supaya konten terakhir bisa discroll penuh ke atas bar.
                .padding(.bottom, bottomBarHeight + 24)
            }
            bottomBar
                .background(
                    GeometryReader { geo in
                        Color.clear
                            .onAppear { bottomBarHeight = geo.size.height }
                            .onChange(of: geo.size.height) { _, h in
                                bottomBarHeight = h
                            }
                    }
                )
            }
            .background(AmbientBackground())
            .foregroundStyle(Theme.text)
            .tint(Theme.accent)
            .preferredColorScheme(.dark)
            .toolbar(.hidden, for: .navigationBar)
            .alert(t("Render gagal", "Render failed"), isPresented: Binding(
                get: { errorMessage != nil },
                set: { if !$0 { errorMessage = nil } }
            )) {
                Button(t("Oke", "OK"), role: .cancel) { errorMessage = nil }
            } message: {
                Text(L10n.mapStatus(errorMessage ?? "", lang: lang))
            }
            .alert(t("Foto", "Photos"), isPresented: Binding(
                get: { saveMessage != nil },
                set: { if !$0 { saveMessage = nil } }
            )) {
                Button(t("Oke", "OK"), role: .cancel) { saveMessage = nil }
            } message: {
                Text(saveMessage ?? "")
            }
            .onAppear { refreshFolderZips() }
            .fileImporter(isPresented: $showZipPicker,
                          allowedContentTypes: [.zip, .data, UTType(filenameExtension: "zip") ?? .data]) { result in
                handleZipPick(result)
            }
            .sheet(isPresented: $showSettings) { settingsSheet }
            .sheet(isPresented: $showShare) {
                if let url = mode == "zip" ? projectResultURL : resultURL {
                    ShareSheet(items: [url])
                }
            }
        }
    }

    private var header: some View {
        HStack(spacing: 12) {
            LogoMark()
            VStack(alignment: .leading, spacing: 2) {
                Text("Code2Video")
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(Theme.text)
                Text(t("render proyek jadi video · by @xexvyl", "render projects into video · by @xexvyl"))
                    .font(.caption)
                    .foregroundStyle(Theme.muted)
            }
            Spacer()
            VStack(alignment: .trailing, spacing: 6) {
                Text("0.1.5 beta")
                    .font(.system(.caption2, design: .monospaced).weight(.medium))
                    .foregroundStyle(Theme.accent)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(.ultraThinMaterial)
                    .background(Theme.accentSoft)
                    .clipShape(Capsule())
                    .overlay(Capsule().stroke(Theme.accent.opacity(0.55), lineWidth: 1))
                Button { showSettings = true } label: {
                    Image(systemName: "gearshape.fill")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(Theme.secondary)
                        .frame(width: 36, height: 36)
                        .background(.ultraThinMaterial)
                        .clipShape(Circle())
                        .overlay(Circle().stroke(Theme.hairline, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(t("Pengaturan", "Settings"))
                HStack(spacing: 6) {
                    Circle()
                        .fill(folderZips.isEmpty ? Theme.muted : Theme.accent)
                        .frame(width: 7, height: 7)
                    Text("\(folderZips.count) zip")
                        .font(.system(.caption2, design: .monospaced))
                        .foregroundStyle(Theme.muted)
                }
            }
        }
        .padding(14)
        .glassPanel(radius: 24)
    }

    /// Pilihan bahasa: pill kaca ID | EN, tersimpan di @AppStorage.
    private var languagePill: some View {
        HStack(spacing: 2) {
            ForEach(Lang.allCases, id: \.rawValue) { option in
                Button {
                    withAnimation(.spring(response: 0.3, dampingFraction: 0.85)) {
                        appLanguage = option.rawValue
                    }
                } label: {
                    Text(option.label)
                        .font(.system(.caption2, design: .monospaced).weight(.semibold))
                        .foregroundStyle(lang == option ? Theme.onPrimary : Theme.secondary)
                        .frame(width: 36, height: 28)
                        .background(lang == option ? AnyShapeStyle(Theme.accent)
                                                    : AnyShapeStyle(Color.clear))
                        .clipShape(Capsule())
                        .contentShape(Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(option.fullName)
                .accessibilityAddTraits(lang == option ? [.isSelected] : [])
            }
        }
        .padding(2)
        .background(.ultraThinMaterial)
        .clipShape(Capsule())
        .overlay(Capsule().stroke(Theme.hairline, lineWidth: 1))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(t("Bahasa", "Language"))
    }

    /// Switch mode custom: pill dengan indikator amber meluncur.
    private var modeSwitch: some View {
        GeometryReader { geo in
            let half = geo.size.width / 2
            ZStack(alignment: .leading) {
                Capsule().fill(.ultraThinMaterial)
                    .overlay(Capsule().fill(Theme.glassSheen))
                    .overlay(Capsule().stroke(Theme.glassStroke, lineWidth: 1))
                    .shadow(color: .black.opacity(0.3), radius: 14, y: 6)
                Capsule()
                    .fill(LinearGradient(colors: [Theme.accent, Theme.accent.opacity(0.78)],
                                         startPoint: .top, endPoint: .bottom))
                    .overlay(Capsule().fill(Theme.glassSheen))
                    .overlay(Capsule().stroke(Color.white.opacity(0.65), lineWidth: 1))
                    .shadow(color: Theme.accent.opacity(0.35), radius: 10, y: 4)
                    .frame(width: half - 4, height: 44)
                    .offset(x: mode == "zip" ? half + 2 : 2)
                    .animation(.spring(response: 0.32, dampingFraction: 0.85), value: mode)
                HStack(spacing: 0) {
                    modeButton(title: t("Kode", "Code"), icon: "chevron.left.forwardslash.chevron.right",
                               value: "kode", width: half)
                    modeButton(title: t("Proyek ZIP", "ZIP Project"), icon: "doc.zipper",
                               value: "zip", width: half)
                }
            }
        }
        .frame(height: 52)
        .disabled(isBusy)
        .opacity(isBusy ? 0.6 : 1)
    }

    private func modeButton(title: String, icon: String, value: String, width: CGFloat) -> some View {
        Button {
            withAnimation(.spring(response: 0.32, dampingFraction: 0.85)) { mode = value }
        } label: {
            HStack(spacing: 8) {
                Image(systemName: icon).font(.footnote.weight(.semibold))
                Text(title).font(.subheadline.weight(.medium))
            }
            .foregroundStyle(mode == value ? Theme.onPrimary : Theme.secondary)
            .frame(width: width, height: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(t("Mode \(title)", "\(title) mode"))
        .accessibilityAddTraits(mode == value ? [.isSelected] : [])
    }

    /// Menu Setting: bahasa + mesin render (Metal/Standar/Hybrid).
    private var settingsSheet: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(t("Bahasa", "Language"))
                            .font(.system(.caption2, design: .monospaced))
                            .foregroundStyle(Theme.muted)
                        languagePill
                    }
                    enginePicker
                    Spacer()
                }
                .padding(20)
            }
            .background(AmbientBackground())
            .foregroundStyle(Theme.text)
            .navigationTitle(t("Pengaturan", "Settings"))
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button(t("Selesai", "Done")) { showSettings = false }
                }
            }
        }
        .preferredColorScheme(.dark)
        .presentationDetents([.medium, .large])
    }

    /// Pilihan mesin render di Setting. Hybrid diberi peringatan
    /// unstable yang jelas sebelum dipilih.
    private var enginePicker: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: "cpu")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(Theme.accent)
                Text(t("Mesin render", "Render engine"))
                    .font(.system(.caption2, design: .monospaced))
                    .foregroundStyle(Theme.muted)
            }
            Picker(t("Mesin render", "Render engine"), selection: $renderEngineChoice) {
                Text(t("Metal (GPU)", "Metal (GPU)")).tag("metal")
                Text(t("Standar (CPU)", "Standard (CPU)")).tag("cpu")
                Text(t("Hybrid ⚠", "Hybrid ⚠")).tag("hybrid")
            }
            .pickerStyle(.segmented)
            .accessibilityLabel(t("Mesin render", "Render engine"))
            if renderEngineChoice == "hybrid" {
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text(t("Tidak stabil (unstable): Metal + CPU jalan barengan. Bisa lebih panas, stutter, atau gagal di render panjang. Pakai Metal untuk hasil aman.",
                           "Unstable: Metal + CPU run together. May run hotter, stutter, or fail on long renders. Use Metal for safe results."))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.orange)
                }
                .padding(10)
                .background(Color.orange.opacity(0.12))
                .clipShape(RoundedRectangle(cornerRadius: 10))
            } else {
                Text(renderEngineChoice == "metal"
                     ? t("Konversi frame di GPU, lebih cepat dan hemat baterai.",
                         "Frame conversion on the GPU, faster and easier on battery.")
                     : t("Konversi frame di CPU, jalur lama yang paling kompatibel.",
                         "Frame conversion on the CPU, the older most-compatible path."))
                    .font(.caption)
                    .foregroundStyle(Theme.secondary)
            }
        }
        .padding(12)
        .background(.ultraThinMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.hairline, lineWidth: 1))
        .onChange(of: renderEngineChoice) { _, value in
            MetalFrameConverter.shared.mode = value
        }
        .disabled(engine.isRendering || projectEngine.isRendering)
        .opacity(engine.isRendering || projectEngine.isRendering ? 0.5 : 1)
    }

    private func timecode(frame: Int, fps: Int) -> String {
        let total = Double(frame) / Double(max(fps, 1))
        let m = Int(total) / 60
        let sec = total - Double(m * 60)
        return String(format: "%02d:%04.1f", m, sec)
    }

    private func statTile(label: String, value: String, icon: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(Theme.accent)
                Text(label)
                    .font(.system(.caption2, design: .monospaced))
                    .foregroundStyle(Theme.muted)
            }
            Text(value)
                .font(.system(.subheadline, design: .monospaced).weight(.semibold))
                .foregroundStyle(Theme.text)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(.ultraThinMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Theme.hairline, lineWidth: 1))
        .overlay(alignment: .top) {
            Rectangle().fill(Theme.topHighlight).frame(height: 1).padding(.horizontal, 14)
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(label) \(value)")
    }

    private var statsStrip: some View {
        HStack(spacing: 8) {
            if mode == "zip", let cfg = projectEngine.config {
                statTile(label: t("resolusi", "resolution"), value: "\(cfg.width)×\(cfg.height)", icon: "rectangle.dashed")
                statTile(label: "fps", value: "\(cfg.fps)", icon: "gauge.with.dots.needle.33percent")
                statTile(label: t("frame", "frames"), value: "\(cfg.durationInFrames)", icon: "film.stack")
                statTile(label: t("durasi", "duration"), value: String(format: t("%.1f dtk", "%.1f s"), cfg.durationSeconds), icon: "timer")
            } else if mode == "zip" {
                statTile(label: "zip", value: "\(folderZips.count)", icon: "doc.zipper")
                statTile(label: "folder", value: "Code2Video", icon: "folder")
                statTile(label: "status", value: isLoadingProject ? t("memuat", "loading") : t("siap", "ready"), icon: "circle.dotted")
            } else {
                statTile(label: t("resolusi", "resolution"), value: "\(resolution.width)×\(resolution.height)", icon: "rectangle.dashed")
                statTile(label: "fps", value: "\(fps)", icon: "gauge.with.dots.needle.33percent")
                statTile(label: t("frame", "frames"), value: "\(Int(duration) * fps)", icon: "film.stack")
                statTile(label: t("durasi", "duration"), value: "\(Int(duration)) \(t("dtk", "s"))", icon: "timer")
            }
        }
    }

    /// Ruler timeline dengan playhead amber di posisi scrub.
    private func timelineRuler(fraction: Double) -> some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                TimelineTicks()
                Rectangle()
                    .fill(Theme.accent)
                    .frame(width: 2, height: 16)
                    .offset(x: max(0, min(geo.size.width - 2, geo.size.width * fraction)))
                Circle()
                    .fill(Theme.accent)
                    .frame(width: 8, height: 8)
                    .offset(x: max(0, min(geo.size.width - 8, geo.size.width * fraction - 3)), y: -4)
            }
        }
        .frame(height: 16)
        .accessibilityHidden(true)
    }

    /// Tanda sudut stage preview, gaya viewfinder.
    private var cornerMarks: some View {
        GeometryReader { geo in
            let l: CGFloat = 18, inset: CGFloat = 8
            Path { path in
                for (x, y, dx, dy) in [(inset, inset, 1.0, 1.0),
                                       (geo.size.width - inset, inset, -1.0, 1.0),
                                       (inset, geo.size.height - inset, 1.0, -1.0),
                                       (geo.size.width - inset, geo.size.height - inset, -1.0, -1.0)] {
                    path.move(to: CGPoint(x: x + l * dx, y: y))
                    path.addLine(to: CGPoint(x: x, y: y))
                    path.addLine(to: CGPoint(x: x, y: y + l * dy))
                }
            }
            .stroke(Theme.accent.opacity(0.75), lineWidth: 2)
        }
        .accessibilityHidden(true)
    }

    /// Kotak stage: preview mengisi lebar stage (dibatasi tinggi maks),
    /// di tengah, aspek persis komposisi. Corner marks + chip jadi overlay
    /// kotak ini, jadi selalu di sudut preview, bukan sudut stage.
    /// (ZStack lama melebar selebar stage gara-gara GeometryReader corner
    /// marks, preview-nya nempel kiri dan ruang kosong menumpuk di kanan.)
    private func stageBox<Content: View, Chip: View>(
        aspect: CGFloat,
        @ViewBuilder content: () -> Content,
        @ViewBuilder chip: () -> Chip
    ) -> some View {
        Color.clear
            .aspectRatio(aspect, contentMode: .fit)
            .frame(maxHeight: 560)
            .overlay { content() }
            .overlay { cornerMarks }
            .overlay(alignment: .topLeading) {
                chip().padding(14)
            }
            .previewFrame()
            .frame(maxWidth: .infinity)
    }

    /// Action bar lengket di bawah: render / progress / batal selalu terlihat.
    private var bottomBar: some View {
        VStack(spacing: 10) {
            if mode == "zip" {
                if projectEngine.isRendering {
                    renderProgress(status: L10n.mapStatus(projectEngine.statusText, lang: lang),
                                   progress: projectEngine.progress) {
                        projectEngine.cancel()
                    }
                } else if projectEngine.config != nil {
                    Button { startProjectRender() } label: {
                        HStack(spacing: 8) {
                            Image(systemName: "play.fill").font(.footnote)
                            Text(t("Render jadi video", "Render to video"))
                        }
                        .primaryButton()
                    }
                    .buttonStyle(.plain)
                } else {
                    Text(isLoadingProject ? t("Memuat proyek…", "Loading project…") : t("Pilih proyek ZIP dulu", "Pick a ZIP project first"))
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(Theme.muted)
                        .frame(maxWidth: .infinity)
                        .frame(height: 52)
                        .glassPanel(radius: 16)
                }
            } else if engine.isRendering {
                renderProgress(status: L10n.mapStatus(engine.statusText, lang: lang),
                               progress: engine.progress) {
                    engine.cancel()
                }
            } else {
                Button { startRender() } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "play.fill").font(.footnote)
                        Text(t("Render jadi video", "Render to video"))
                    }
                    .primaryButton()
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .glassPanel(radius: 26)
        .padding(.horizontal, 16)
        .padding(.bottom, 8)
    }

    // MARK: - Sections

    private var examplePicker: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(title: t("Contoh", "Examples"))
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(Examples.all) { example in
                        chip(title: example.name, selected: selectedExample == example.id) {
                            selectedExample = example.id
                            code = example.code
                            previewToken += 1
                        }
                    }
                    chip(title: t("Kodeku", "My code"), selected: selectedExample == "custom") {
                        selectedExample = "custom"
                    }
                }
                .padding(.vertical, 2)
            }
            .disabled(engine.isRendering)
            .opacity(engine.isRendering ? 0.5 : 1)
        }
    }

    private func chip(title: String, selected: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.footnote.weight(.medium))
                .foregroundStyle(selected ? Theme.onPrimary : Theme.secondary)
                .padding(.horizontal, 14)
                .frame(height: 44)
                .background(selected ? AnyShapeStyle(Theme.accent) : AnyShapeStyle(.ultraThinMaterial))
                .clipShape(Capsule())
                .overlay(Capsule().stroke(selected ? Theme.accent : Theme.hairline, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(t("Contoh \(title)", "Example \(title)"))
        .accessibilityAddTraits(selected ? [.isSelected] : [])
    }

    private var previewSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                SectionLabel(title: "Stage preview")
                Spacer()
                Text("\(resolution.width)×\(resolution.height) · \(fps) fps")
                    .font(.system(.caption, design: .monospaced))
                    .foregroundStyle(Theme.muted)
                Button { previewToken += 1 } label: {
                    Image(systemName: "arrow.clockwise")
                        .font(.subheadline)
                        .foregroundStyle(Theme.secondary)
                        .frame(width: 44, height: 44)
                        .background(.ultraThinMaterial)
                        .clipShape(Circle())
                        .overlay(Circle().stroke(Theme.hairline, lineWidth: 1))
                }
                .accessibilityLabel(t("Muat ulang preview", "Reload preview"))
                .disabled(engine.isRendering)
                .opacity(engine.isRendering ? 0.5 : 1)
            }
            VStack(spacing: 10) {
                timelineRuler(fraction: Double(previewFrame)
                    / Double(max(Int(duration) * fps, 1)))
                stageBox(aspect: CGFloat(resolution.width) / CGFloat(resolution.height)) {
                    PreviewWebView(html: previewHTML(), token: previewToken) { frame in
                        previewFrame = frame
                    }
                } chip: {
                    Text("LIVE")
                        .font(.system(.caption2, design: .monospaced).weight(.semibold))
                        .foregroundStyle(Theme.onPrimary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Theme.accent.opacity(0.92))
                        .clipShape(Capsule())
                        .overlay(Capsule().stroke(Color.white.opacity(0.6), lineWidth: 1))
                        .shadow(color: .black.opacity(0.3), radius: 8, y: 3)
                }
                HStack {
                    Text("f \(previewFrame) / \(Int(duration) * fps)")
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    Text("\(timecode(frame: previewFrame, fps: fps)) · loop \(Int(duration)) \(t("dtk", "s"))")
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Theme.muted)
                }
                .padding(.horizontal, 4)
            }
            .padding(12)
            .background(.ultraThinMaterial)
            .clipShape(RoundedRectangle(cornerRadius: 20))
            .overlay(RoundedRectangle(cornerRadius: 20).stroke(Theme.hairline, lineWidth: 1))
            .overlay(alignment: .top) {
                Rectangle().fill(Theme.topHighlight).frame(height: 1).padding(.horizontal, 20)
            }
        }
    }

    private var editorSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            SectionLabel(title: "Editor")
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    Circle().fill(Theme.danger.opacity(0.8)).frame(width: 10, height: 10)
                    Circle().fill(Theme.warning.opacity(0.9)).frame(width: 10, height: 10)
                    Circle().fill(Theme.accent).frame(width: 10, height: 10)
                    Text("main.html")
                        .font(.system(.caption, design: .monospaced).weight(.medium))
                        .foregroundStyle(Theme.secondary)
                        .padding(.leading, 6)
                    Spacer()
                    Text("\(code.components(separatedBy: "\n").count) \(t("baris", "lines"))")
                        .font(.system(.caption2, design: .monospaced))
                        .foregroundStyle(Theme.muted)
                }
                .padding(.horizontal, 14)
                .frame(height: 44)
                .background(.thinMaterial)
                Rectangle().fill(Theme.hairline).frame(height: 1)
                HStack(alignment: .top, spacing: 0) {
                    VStack(alignment: .trailing, spacing: 3) {
                        ForEach(1...24, id: \.self) { n in
                            Text("\(n)")
                                .font(.system(.caption2, design: .monospaced))
                                .foregroundStyle(Theme.muted.opacity(0.65))
                        }
                    }
                    .padding(.top, 14)
                    .padding(.horizontal, 8)
                    .frame(width: 36)
                    .accessibilityHidden(true)
                    Rectangle().fill(Theme.hairline).frame(width: 1)
                    TextEditor(text: $code)
                        .disabled(engine.isRendering)
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Theme.text)
                        .frame(minHeight: 260)
                        .scrollContentBackground(.hidden)
                        .padding(8)
                        .onChange(of: code) { _, _ in
                            if selectedExample != "custom",
                               Examples.all.first(where: { $0.id == selectedExample })?.code != code {
                                selectedExample = "custom"
                            }
                        }
                }
            }
            .background(.ultraThinMaterial)
            .clipShape(RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).stroke(Theme.hairline, lineWidth: 1))
            Text(t("Pencet ikon muat ulang di stage setelah mengubah kode", "Tap the reload icon on the stage after editing code"))
                .font(.caption)
                .foregroundStyle(Theme.muted)
        }
    }

    private func settingRow(icon: String, title: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon)
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Theme.accent)
                .frame(width: 32, height: 32)
                .background(Theme.accentSoft)
                .clipShape(RoundedRectangle(cornerRadius: 9))
                .accessibilityHidden(true)
            Text(title).font(.subheadline)
        }
    }

    private func presetLabel(_ preset: ResolutionPreset) -> String {
        preset.label
            .replacingOccurrences(of: "Vertikal", with: t("Vertikal", "Vertical"))
            .replacingOccurrences(of: "Kotak", with: t("Kotak", "Square"))
    }

    private var settingsSection: some View {
        VStack(alignment: .leading, spacing: 16) {
            SectionLabel(title: t("Pengaturan render", "Render settings"))
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    settingRow(icon: "timer", title: t("Durasi", "Duration"))
                    Spacer()
                    Text("\(Int(duration)) \(t("dtk", "s"))")
                        .font(.system(.footnote, design: .monospaced).weight(.semibold))
                        .foregroundStyle(Theme.accent)
                }
                Slider(value: $duration, in: 1...60, step: 1)
                    .accessibilityLabel(t("Durasi", "Duration"))
                    .accessibilityValue(t("\(Int(duration)) detik", "\(Int(duration)) seconds"))
            }
            Rectangle().fill(Theme.hairline).frame(height: 1)
            HStack {
                settingRow(icon: "gauge.with.dots.needle.33percent", title: "FPS")
                Spacer()
                HStack(spacing: 6) {
                    ForEach([24, 30, 60], id: \.self) { value in
                        Button { fps = value } label: {
                            Text("\(value)")
                                .font(.system(.footnote, design: .monospaced).weight(.medium))
                                .foregroundStyle(fps == value ? Theme.onPrimary : Theme.secondary)
                                .frame(width: 48, height: 44)
                                .background(fps == value ? AnyShapeStyle(Theme.accent) : AnyShapeStyle(.thinMaterial))
                                .clipShape(RoundedRectangle(cornerRadius: 10))
                                .overlay(RoundedRectangle(cornerRadius: 10)
                                    .stroke(fps == value ? Theme.accent : Theme.hairline, lineWidth: 1))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("\(value) fps")
                        .accessibilityAddTraits(fps == value ? [.isSelected] : [])
                    }
                }
            }
            Rectangle().fill(Theme.hairline).frame(height: 1)
            HStack {
                settingRow(icon: "rectangle.dashed", title: t("Resolusi", "Resolution"))
                Spacer()
                Picker(t("Resolusi", "Resolution"), selection: $resolution) {
                    ForEach(Self.presets) { preset in
                        Text(presetLabel(preset)).tag(preset)
                    }
                }
                .pickerStyle(.menu)
            }
            Text(t("\(Int(duration) * fps) frame · MP4 H.264 · tanpa audio", "\(Int(duration) * fps) frames · MP4 H.264 · no audio"))
                .font(.system(.caption, design: .monospaced))
                .foregroundStyle(Theme.muted)
        }
        .cardStyle()
        .disabled(engine.isRendering)
        .opacity(engine.isRendering ? 0.5 : 1)
    }

    // MARK: - Proyek ZIP

    private var projectSection: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 4) {
                SectionLabel(title: t("Proyek Remotion", "Remotion project"))
                Text(t("Pindahkan .zip ke Files > On My iPhone > Code2Video, lalu pencet namanya", "Move the .zip to Files > On My iPhone > Code2Video, then tap its name"))
                    .font(.footnote)
                    .foregroundStyle(Theme.muted)
                    .lineSpacing(3)
            }

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text(t("Di folder Code2Video", "In the Code2Video folder"))
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    Button { refreshFolderZips() } label: {
                        Image(systemName: "arrow.clockwise")
                            .font(.subheadline)
                            .foregroundStyle(Theme.secondary)
                            .frame(width: 44, height: 44)
                    }
                    .accessibilityLabel(t("Muat ulang daftar ZIP", "Reload ZIP list"))
                    .disabled(isBusy)
                    .opacity(isBusy ? 0.5 : 1)
                }
                if folderZips.isEmpty {
                    VStack(spacing: 10) {
                        EmptyFolderArt()
                        Text(t("Belum ada .zip di folder Code2Video", "No .zip in the Code2Video folder yet"))
                            .font(.subheadline.weight(.medium))
                        Text(t("1. Buka Files > On My iPhone > Code2Video\n2. Pindahkan file .zip proyek ke folder itu\n3. Kembali ke sini, pencet muat ulang", "1. Open Files > On My iPhone > Code2Video\n2. Move your project .zip into that folder\n3. Come back here and tap reload"))
                            .font(.footnote)
                            .foregroundStyle(Theme.secondary)
                            .lineSpacing(4)
                            .multilineTextAlignment(.center)
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 8)
                    .cardStyle()
                } else {
                    ForEach(folderZips, id: \.path) { url in
                        let selected = selectedZipPath == url.path
                        Button { handleZipPick(.success(url)) } label: {
                            HStack(spacing: 12) {
                                ZStack {
                                    RoundedRectangle(cornerRadius: 12)
                                        .fill(selected ? Theme.accent : Theme.accentSoft)
                                    Image(systemName: "doc.zipper")
                                        .font(.body.weight(.semibold))
                                        .foregroundStyle(selected ? Theme.onPrimary : Theme.accent)
                                }
                                .frame(width: 48, height: 48)
                                .accessibilityHidden(true)
                                VStack(alignment: .leading, spacing: 3) {
                                    Text(url.lastPathComponent)
                                        .font(.subheadline.weight(.medium))
                                        .foregroundStyle(Theme.text)
                                        .lineLimit(1)
                                    Text("Remotion ZIP · \(fileSizeText(url))")
                                        .font(.system(.caption, design: .monospaced))
                                        .foregroundStyle(Theme.muted)
                                }
                                Spacer()
                                if selected {
                                    Image(systemName: "checkmark.circle.fill")
                                        .font(.title3)
                                        .foregroundStyle(Theme.accent)
                                } else {
                                    Image(systemName: "chevron.right")
                                        .font(.footnote.weight(.semibold))
                                        .foregroundStyle(Theme.muted)
                                }
                            }
                            .padding(12)
                            .frame(minHeight: 72)
                            .background(.ultraThinMaterial)
                            .background(selected ? Theme.selectedBg : Color.clear)
                            .clipShape(RoundedRectangle(cornerRadius: 16))
                            .overlay(
                                RoundedRectangle(cornerRadius: 16)
                                    .stroke(selected ? Theme.accent : Theme.hairline,
                                            lineWidth: selected ? 1.5 : 1)
                            )
                            .overlay(alignment: .top) {
                                Rectangle().fill(Theme.topHighlight).frame(height: 1)
                                    .padding(.horizontal, 16)
                            }
                            .shadow(color: selected ? Theme.accent.opacity(0.18) : .clear,
                                    radius: 10, y: 4)
                        }
                        .buttonStyle(.plain)
                        .disabled(isBusy)
                        .opacity(isBusy ? 0.5 : 1)
                        .accessibilityLabel(t("Proyek \(url.lastPathComponent), \(fileSizeText(url))", "Project \(url.lastPathComponent), \(fileSizeText(url))"))
                        .accessibilityAddTraits(selected ? [.isSelected] : [])
                    }
                }
                if isLoadingProject {
                    HStack(spacing: 8) {
                        ProgressView().tint(Theme.accent)
                        Text(t("Memuat proyek…", "Loading project…"))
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
                        Text(t("Pilih lewat Files", "Pick via Files"))
                    }
                    .secondaryButton()
                }
                .buttonStyle(.plain)
                .disabled(isBusy)
                .opacity(isBusy ? 0.5 : 1)
            }

            if let cfg = projectEngine.config {
                VStack(alignment: .leading, spacing: 12) {
                    HStack(spacing: 12) {
                        ZStack {
                            RoundedRectangle(cornerRadius: 10).fill(Theme.accent)
                            Image(systemName: "film.fill")
                                .font(.footnote.weight(.semibold))
                                .foregroundStyle(Theme.onPrimary)
                        }
                        .frame(width: 40, height: 40)
                        .accessibilityHidden(true)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(projectName ?? t("Proyek", "Project"))
                                .font(.subheadline.weight(.semibold))
                                .lineLimit(1)
                            Text("\(cfg.id) · \(cfg.width)×\(cfg.height) · \(cfg.fps) fps")
                                .font(.system(.caption, design: .monospaced))
                                .foregroundStyle(Theme.secondary)
                        }
                        Spacer()
                        if let audio = projectEngine.project?.audioName {
                            Label(audio, systemImage: "waveform")
                                .font(.system(.caption2, design: .monospaced))
                                .foregroundStyle(Theme.accent)
                                .lineLimit(1)
                        } else {
                            Label(t("tanpa audio", "no audio"), systemImage: "speaker.slash")
                                .font(.system(.caption2, design: .monospaced))
                                .foregroundStyle(Theme.muted)
                        }
                    }
                    if cfg.durationInFrames > 900 {
                        HStack(spacing: 8) {
                            Image(systemName: "clock.badge.exclamationmark")
                                .foregroundStyle(Theme.warning)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(t("Render panjang, perkiraan \(max(1, cfg.durationInFrames / 60))–\(max(2, cfg.durationInFrames / 20)) menit", "Long render, roughly \(max(1, cfg.durationInFrames / 60))–\(max(2, cfg.durationInFrames / 20)) minutes"))
                                    .font(.footnote.weight(.medium))
                                    .foregroundStyle(Theme.warning)
                                Text(t("Layar jangan dikunci. Bisa dibatalkan kapan saja", "Keep the screen unlocked. You can cancel anytime"))
                                    .font(.caption)
                                    .foregroundStyle(Theme.muted)
                            }
                        }
                    }
                }
                .cardStyle()

                if let wv = projectEngine.previewWebView() {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack {
                            SectionLabel(title: "Stage preview")
                            Spacer()
                            Text("\(cfg.width)×\(cfg.height)")
                                .font(.system(.caption, design: .monospaced))
                                .foregroundStyle(Theme.muted)
                        }
                        VStack(spacing: 10) {
                            timelineRuler(fraction: cfg.durationInFrames > 1
                                ? min(max(scrubFrame / Double(cfg.durationInFrames - 1), 0), 1) : 0)
                            stageBox(aspect: CGFloat(cfg.width) / CGFloat(cfg.height)) {
                                ProjectPreviewWebView(webView: wv)
                            } chip: {
                                Text(timecode(frame: Int(scrubFrame), fps: cfg.fps))
                                    .font(.system(.caption2, design: .monospaced).weight(.semibold))
                                    .foregroundStyle(Theme.onPrimary)
                                    .padding(.horizontal, 7)
                                    .padding(.vertical, 3)
                                    .background(Theme.accent.opacity(0.92))
                                    .clipShape(Capsule())
                                    .overlay(Capsule().stroke(Color.white.opacity(0.6), lineWidth: 1))
                                    .shadow(color: .black.opacity(0.3), radius: 8, y: 3)
                            }
                            HStack(spacing: 12) {
                                Text("f \(Int(scrubFrame))")
                                    .font(.system(.caption, design: .monospaced).weight(.semibold))
                                    .foregroundStyle(Theme.accent)
                                    .frame(width: 64, alignment: .leading)
                                Slider(value: $scrubFrame,
                                       in: 0...Double(max(cfg.durationInFrames - 1, 1)), step: 1)
                                    .disabled(projectEngine.isRendering || projectEngine.isLoading)
                                    .opacity(projectEngine.isRendering || projectEngine.isLoading ? 0.4 : 1)
                                    .accessibilityLabel(t("Frame preview", "Preview frame"))
                                    .accessibilityValue(t("Frame \(Int(scrubFrame)) dari \(cfg.durationInFrames)", "Frame \(Int(scrubFrame)) of \(cfg.durationInFrames)"))
                                    .onChange(of: scrubFrame) { _, v in
                                        guard !projectEngine.isRendering,
                                              !projectEngine.isLoading else { return }
                                        // Clamp + conflation di engine:
                                        // scrub cepat tidak menumpuk eval JS.
                                        let clamped = min(max(Int(v), 0),
                                                          max(cfg.durationInFrames - 1, 0))
                                        Task { try? await projectEngine.preview(frame: clamped) }
                                    }
                                Text("/ \(cfg.durationInFrames)")
                                    .font(.system(.caption, design: .monospaced))
                                    .foregroundStyle(Theme.muted)
                            }
                            HStack {
                                Text(timecode(frame: Int(scrubFrame), fps: cfg.fps))
                                    .font(.system(.caption2, design: .monospaced))
                                    .foregroundStyle(Theme.secondary)
                                Spacer()
                                Text(t("total \(timecode(frame: cfg.durationInFrames, fps: cfg.fps))", "total \(timecode(frame: cfg.durationInFrames, fps: cfg.fps))"))
                                    .font(.system(.caption2, design: .monospaced))
                                    .foregroundStyle(Theme.muted)
                            }
                            .padding(.horizontal, 4)
                        }
                        .padding(12)
                        .background(.ultraThinMaterial)
                        .clipShape(RoundedRectangle(cornerRadius: 20))
                        .overlay(RoundedRectangle(cornerRadius: 20).stroke(Theme.hairline, lineWidth: 1))
                        .overlay(alignment: .top) {
                            Rectangle().fill(Theme.topHighlight).frame(height: 1).padding(.horizontal, 20)
                        }
                    }
                }

                if let warning = projectEngine.audioWarning {
                    Text(L10n.mapStatus(warning, lang: lang))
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
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text("\(Int(progress * 100))%")
                    .font(.system(.title, design: .monospaced).weight(.semibold))
                    .foregroundStyle(Theme.accent)
                VStack(alignment: .leading, spacing: 2) {
                    Text(t("Merender", "Rendering"))
                        .font(.subheadline.weight(.medium))
                    Text(status)
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(Theme.secondary)
                        .lineLimit(1)
                }
                Spacer()
                if progress < 0.01 {
                    ProgressView().tint(Theme.accent)
                }
            }
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.white.opacity(0.14))
                    Capsule().fill(Theme.accent)
                        .frame(width: max(10, geo.size.width * progress))
                        .animation(.easeInOut(duration: 0.25), value: progress)
                }
            }
            .frame(height: 10)
            .accessibilityElement()
            .accessibilityLabel(t("Kemajuan render", "Render progress"))
            .accessibilityValue(t("\(Int(progress * 100)) persen", "\(Int(progress * 100)) percent"))
            TimelineTicks()
            Button(role: .destructive, action: cancel) {
                HStack(spacing: 8) {
                    Image(systemName: "xmark.circle.fill")
                    Text(t("Batalkan render", "Cancel render"))
                }
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Theme.danger)
                .frame(maxWidth: .infinity)
                .frame(height: 48)
                .background(.thinMaterial)
                .clipShape(RoundedRectangle(cornerRadius: 12))
                .overlay(RoundedRectangle(cornerRadius: 12).stroke(Theme.hairline, lineWidth: 1))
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
            guard !isBusy else { return }
            projectResultURL = nil
            selectedZipPath = url.path
            isLoadingProject = true
            Task {
                defer { isLoadingProject = false }
                do {
                    // Impor (baca ZIP + inflate + bundle Rust) di thread
                    // background: ZIP besar tidak membekukan UI.
                    let project = try await Task.detached(priority: .userInitiated) {
                        try ProjectImporter.importZip(url: url)
                    }.value
                    projectName = project.name
                    let cfg = try await projectEngine.load(project: project)
                    scrubFrame = Double(min(30, max(cfg.durationInFrames - 1, 0)))
                } catch {
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func startProjectRender() {
        guard !isBusy else { return }
        MetalFrameConverter.shared.mode = renderEngineChoice
        projectResultURL = nil
        Task {
            do {
                projectResultURL = try await projectEngine.render()
            } catch {
                errorMessage = error.localizedDescription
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
            SectionLabel(title: t("Hasil", "Result"))
            stageBox(aspect: resultAspect) {
                VideoPlayer(player: AVPlayer(url: url))
            } chip: {
                EmptyView()
            }
            .padding(12)
            .background(.ultraThinMaterial)
            .clipShape(RoundedRectangle(cornerRadius: 20))
            .overlay(RoundedRectangle(cornerRadius: 20).stroke(Theme.hairline, lineWidth: 1))
            HStack(spacing: 12) {
                Button {
                    saveToPhotos(url: url)
                } label: {
                    Text(t("Simpan ke Foto", "Save to Photos")).primaryButton()
                }
                .buttonStyle(.plain)

                Button {
                    showShare = true
                } label: {
                    Text(t("Bagikan", "Share")).secondaryButton()
                }
                .buttonStyle(.plain)
            }
        }
    }

    private var helpSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(title: t("Cara menulis kode", "How to write code"))
            Text(t("""
            • Dokumen HTML lengkap dengan <canvas id="c"></canvas>
            • Definisikan renderFrame(t, frame, fps), t dalam detik
            • Gambar hanya dari t, tanpa Math.random() tanpa seed atau Date.now()
            • Ukuran canvas diatur app, baca c.width dan c.height
            • Mode kode tanpa audio, tambahkan di editor lain
            """, """
            • A complete HTML document with <canvas id="c"></canvas>
            • Define renderFrame(t, frame, fps), t in seconds
            • Draw only from t, no unseeded Math.random() or Date.now()
            • The app sets the canvas size, read c.width and c.height
            • Code mode has no audio, add it in another editor
            """))
            .font(.footnote)
            .foregroundStyle(Theme.secondary)
            .lineSpacing(4)
        }
        .cardStyle()
    }

    // MARK: - Actions

    private func startRender() {
        guard !isBusy else { return }
        MetalFrameConverter.shared.mode = renderEngineChoice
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
                    saveMessage = t("Izin Foto ditolak. Aktifkan di Pengaturan > Privasi > Foto > Code2Video.", "Photos permission denied. Enable it in Settings > Privacy > Photos > Code2Video.")
                    return
                }
                PHPhotoLibrary.shared().performChanges {
                    PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: url)
                } completionHandler: { success, error in
                    DispatchQueue.main.async {
                        if success {
                            saveMessage = t("Video tersimpan ke Foto.", "Video saved to Photos.")
                        } else {
                            saveMessage = t("Gagal menyimpan: \(error?.localizedDescription ?? "error tidak diketahui")", "Save failed: \(error?.localizedDescription ?? "unknown error")")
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
          var lastFrame = -1;
          function loop(now){
            var t = ((now - start) / 1000) % \(duration);
            var frame = Math.floor(t * \(fps));
            try { renderFrame(t, frame, \(fps)); } catch(e) {}
            if (frame !== lastFrame) {
              lastFrame = frame;
              try {
                window.webkit.messageHandlers.frame.postMessage(frame);
              } catch(e) {}
            }
            requestAnimationFrame(loop);
          }
          requestAnimationFrame(loop);
        })();
        </script>
        """
        // Tanpa viewport meta, WKWebView memakai layout viewport ~980px:
        // canvas width:100vw jadi jauh lebih lebar dari kotak preview dan
        // isinya kepotong kanan. Paksa viewport selebar webview dan canvas
        // persis 100% kotak preview (aspeknya sama dengan komposisi).
        let headFix = """
        <meta name="viewport" content="width=device-width, initial-scale=1, maximum-scale=1, user-scalable=no">
        <style>
        html,body{margin:0!important;padding:0!important;width:100%;height:100%;overflow:hidden}
        canvas#c{width:100%!important;height:100%!important;display:block}
        </style>
        """
        var html = code
        if let range = html.range(of: "</head>", options: .caseInsensitive) {
            html.replaceSubrange(range, with: headFix + "</head>")
        } else {
            html = headFix + html
        }
        if let range = html.range(of: "</body>", options: .caseInsensitive) {
            return html.replacingCharacters(in: range, with: script + "</body>")
        }
        return html + script
    }
}

// MARK: - Preview WebView

struct PreviewWebView: UIViewRepresentable {
    let html: String
    let token: Int
    var onFrame: (Int) -> Void = { _ in }

    func makeCoordinator() -> Coordinator { Coordinator(onFrame: onFrame) }

    func makeUIView(context: Context) -> WKWebView {
        // Konfigurasi aman yang sama dengan webview render: data store
        // non-persistent + blokir jaringan remote. Rule list di-compile
        // async (sekali, lalu cache), jadi load pertama menunggu itu.
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        config.userContentController.add(context.coordinator, name: "frame")
        let webView = WKWebView(frame: .zero, configuration: config)
        webView.isOpaque = true
        webView.backgroundColor = .black
        webView.scrollView.isScrollEnabled = false
        webView.navigationDelegate = context.coordinator
        context.coordinator.webView = webView
        context.coordinator.lastToken = token
        context.coordinator.load(html: html, token: token)
        return webView
    }

    func updateUIView(_ webView: WKWebView, context: Context) {
        context.coordinator.onFrame = onFrame
        if context.coordinator.lastToken != token {
            context.coordinator.lastToken = token
            context.coordinator.load(html: html, token: token)
        }
    }

    final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
        var lastToken: Int = -1
        var onFrame: (Int) -> Void
        weak var webView: WKWebView?
        private var lastHTML: String = ""
        private var terminateReloads = 0
        private var ruleListInstalled = false

        init(onFrame: @escaping (Int) -> Void) {
            self.onFrame = onFrame
        }

        /// Muat HTML setelah content rule list pemblokir jaringan
        /// terpasang; token basi (preview sudah diganti) diabaikan.
        func load(html: String, token: Int) {
            lastHTML = html
            Task { @MainActor [weak self] in
                guard let self, self.lastToken == token,
                      let webView = self.webView else { return }
                let ruleList = await C2VWebPolicy.shared.ruleList()
                guard self.lastToken == token else { return }
                // Pasang rule list ke controller webview yang sudah ada
                // (configuration webview tidak bisa diganti setelah dibuat).
                if !self.ruleListInstalled, let ruleList {
                    self.ruleListInstalled = true
                    webView.configuration.userContentController.add(ruleList)
                }
                webView.loadHTMLString(html, baseURL: nil)
            }
        }

        func userContentController(_ userContentController: WKUserContentController,
                                   didReceive message: WKScriptMessage) {
            guard message.name == "frame",
                  let frame = (message.body as? NSNumber)?.intValue else { return }
            DispatchQueue.main.async { [onFrame] in onFrame(frame) }
        }

        func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction,
                     decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
            decisionHandler(c2vNavigationAllowed(navigationAction) ? .allow : .cancel)
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            terminateReloads = 0
        }

        func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
            // Proses web mati (memori): muat ulang preview, maks 3x
            // berturut-turut supaya tidak loop reload selamanya.
            guard terminateReloads < 3, !lastHTML.isEmpty else { return }
            terminateReloads += 1
            load(html: lastHTML, token: lastToken)
        }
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
