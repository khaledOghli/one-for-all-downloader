import AVKit
import SwiftUI
import UniformTypeIdentifiers
import UserNotifications

struct SettingsSheet: View {
    let model: Downloads
    @State private var usual = Choice.best
    @State private var photos = true
    @State private var direct = false
    @State private var mp3 = 0
    @State private var folder: String?
    @State private var choosing = false
    @State private var silent = false
    @Environment(\.openURL) private var open
    @Environment(\.scenePhase) private var phase
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Group {
                    Section("Usual quality") {
                        Picker("Usual quality", selection: $usual) { ForEach(Choice.allCases) { Text("\($0.name), \($0.note)").tag($0) } }.pickerStyle(.inline).labelsHidden()
                    }
                    Section {
                        Toggle("Start at once when I share", isOn: $direct)
                    } footer: { Text("Uses the usual quality, without asking. One for All opens to start it; go back with the link at the top left and it keeps going.") }
                    Section {
                        Picker("MP3 quality", selection: $mp3) {
                            Text("Best, varying").tag(0)
                            ForEach([320, 192, 128], id: \.self) { Text("\($0) kbit/s").tag($0) }
                        }
                    }
                    Section {
                        Toggle("Put videos into Photos", isOn: $photos)
                        Button { choosing = true } label: {
                            HStack { Text("Also copy to a folder"); Spacer(); Text(folder ?? "Choose").foregroundStyle(Color.quiet) }
                        }
                        if folder != nil { Button("Stop copying", role: .destructive) { model.shelf.folder = nil; folder = nil } }
                    } header: { Text("Where to save") } footer: { Text("Everything is always in the Files app, under On My iPhone, One for All.") }
                    Section {
                        Toggle("Only on Wi-Fi", isOn: Binding { model.wifi } set: { model.only(wifi: $0) })
                        if silent, let url = URL(string: UIApplication.openNotificationSettingsURLString) { Button("Notifications are off. Turn them on") { open(url) } }
                    } header: { Text("When to download") } footer: {
                        Text("What has a time starts by itself while the app is open. When it is closed, iOS decides whether and when it may work in the background, which can be hours later or not at all. At the time you get a notification, and tapping it starts the download. Converting always needs the app on the screen.")
                    }
                    Section { LabeledContent("Download copied link", value: "Siri, Shortcuts") } footer: { Text("You can also put it on the Action button or on Back Tap, in the Settings app. iOS may ask whether the app may paste.") }
                    Section { NavigationLink("Privacy policy") { PrivacyView() } } footer: { Text("No accounts, no ads, no tracking. What you save stays on this \(UIDevice.current.model).") }
                }
                .listRowBackground(Color.card)
            }
            .tint(Color.stored).foregroundStyle(Color.ink)
            .scrollContentBackground(.hidden).background(Color.ground)
            .navigationTitle("Settings").navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }
        .onAppear { usual = model.shelf.usual; photos = model.shelf.photos; direct = model.shelf.direct; mp3 = model.shelf.mp3; folder = name() }
        .task(id: phase) { silent = await UNUserNotificationCenter.current().notificationSettings().authorizationStatus == .denied }
        .onChange(of: usual) { model.shelf.usual = usual }
        .onChange(of: mp3) { model.shelf.mp3 = mp3 }
        .onChange(of: photos) { model.shelf.photos = photos }
        .onChange(of: direct) { model.shelf.direct = direct }
        .fileImporter(isPresented: $choosing, allowedContentTypes: [.folder]) { result in
            guard let url = try? result.get(), url.startAccessingSecurityScopedResource() else { return }
            defer { url.stopAccessingSecurityScopedResource() }
            model.shelf.folder = try? url.bookmarkData()
            folder = name()
        }
    }

    private func name() -> String? {
        var stale = false
        guard let url = model.shelf.folder.flatMap({ try? URL(resolvingBookmarkData: $0, bookmarkDataIsStale: &stale) }) else { return nil }
        // The folder behind "On My iPhone" has a name nobody has seen.
        return url.lastPathComponent == "File Provider Storage" ? "On My iPhone" : (try? url.resourceValues(forKeys: [.localizedNameKey]).localizedName) ?? url.lastPathComponent
    }
}

/// The privacy policy that comes with the app, so it can be read without a connection.
struct PrivacyView: View {
    private struct Block: Identifiable { let id: Int; let kind: Character; let text: String }
    private let blocks: [Block] = {
        guard let url = Bundle.main.url(forResource: "Privacy", withExtension: "md"), let text = try? String(contentsOf: url, encoding: .utf8) else { return [] }
        var out: [Block] = []
        for raw in text.components(separatedBy: "\n\n") {
            let lines = raw.trimmingCharacters(in: .whitespacesAndNewlines).components(separatedBy: "\n")
            guard let first = lines.first, !first.isEmpty else { continue }
            if first.hasPrefix("# ") { continue }
            if first.hasPrefix("## ") { out.append(Block(id: out.count, kind: "h", text: String(first.dropFirst(3)))); continue }
            if first.hasPrefix("- ") {
                var items: [String] = []
                for l in lines { if l.hasPrefix("- ") { items.append(String(l.dropFirst(2))) } else if !items.isEmpty { items[items.count - 1] += " " + l.trimmingCharacters(in: .whitespaces) } }
                out += items.map { Block(id: out.count + items.firstIndex(of: $0)!, kind: "l", text: $0) }
                continue
            }
            out.append(Block(id: out.count, kind: "p", text: lines.map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: " ")))
        }
        return out
    }()

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                ForEach(blocks) { b in
                    let words = (try? AttributedString(markdown: b.text)) ?? AttributedString(b.text)
                    switch b.kind {
                    case "h": Text(words).font(.headline).padding(.top, 10).accessibilityAddTraits(.isHeader)
                    case "l": HStack(alignment: .firstTextBaseline, spacing: 8) { Text("•"); Text(words) }
                    default: Text(words)
                    }
                }
            }
            .padding(20).frame(maxWidth: .infinity, alignment: .leading)
        }
        .foregroundStyle(Color.ink).background(Color.ground).navigationTitle("Privacy policy").navigationBarTitleDisplayMode(.inline)
    }
}

/// Apple's own player: picture in picture, speed, AirPlay, and sound that goes on
/// with the screen off.
struct Player: View {
    let url: URL
    var body: some View {
        NativePlayer(url: url).ignoresSafeArea().background(.black).navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(.hidden, for: .navigationBar)
    }
}

private struct NativePlayer: UIViewControllerRepresentable {
    let url: URL

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
        try? AVAudioSession.sharedInstance().setActive(true)
        let c = AVPlayerViewController()
        let p = AVPlayer(url: url)
        // Sound files keep playing when the phone is locked.
        p.audiovisualBackgroundPlaybackPolicy = .continuesIfPossible
        c.player = p
        c.allowsPictureInPicturePlayback = true
        c.canStartPictureInPictureAutomaticallyFromInline = true
        c.speeds = [AVPlaybackSpeed(rate: 0.5, localizedName: "0.5×"), AVPlaybackSpeed(rate: 1, localizedName: "1×"), AVPlaybackSpeed(rate: 1.25, localizedName: "1.25×"), AVPlaybackSpeed(rate: 1.5, localizedName: "1.5×"), AVPlaybackSpeed(rate: 2, localizedName: "2×")]
        p.play()
        return c
    }

    func updateUIViewController(_ c: AVPlayerViewController, context: Context) {}

    /// Leaving the player stops it; picture in picture starts when the app goes away.
    static func dismantleUIViewController(_ c: AVPlayerViewController, coordinator: ()) { c.player?.pause() }
}
