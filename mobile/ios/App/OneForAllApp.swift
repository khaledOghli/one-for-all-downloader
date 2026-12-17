import QuickLook
import QuickLookThumbnailing
import SwiftUI
import UniformTypeIdentifiers

@main
struct OneForAllApp: App {
    @UIApplicationDelegateAdaptor(Delegate.self) private var delegate
    @State private var model = Downloads.shared
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Home(model: model)
                .tint(Color.ink)
                // The share button opens the app with this; the links are on the shelf,
                // or, from "Download with One for All", in the link itself.
                .onOpenURL { url in
                    if let h = Handover.read(url) { model.add(Pending(url: h.link, title: h.title, choice: model.shelf.usual)) }
                    model.catchUp()
                }
                .onChange(of: phase, initial: true) { _, now in
                    if now == .active {
                        model.catchUp()
                        Task { await model.lookAtPasteboard() }
                        Task { await Newer.shared.look() }
                    } else if now == .background { model.left() }
                }
        }
    }
}

struct Home: View {
    @Bindable var model: Downloads
    @State private var text = ""
    @State private var choosing: Link?
    @State private var sheet: Sheet?
    @State private var deleting: Job?
    @State private var playing: URL?
    /// Files that are not videos open in Quick Look.
    @State private var showing: URL?
    @State private var query = ""

    struct Link: Identifiable { let url: URL; var id: String { url.absoluteString } }
    enum Sheet: String, Identifiable { case settings, convert; var id: Self { self } }

    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(spacing: 12) {
                    HStack(spacing: 4) {
                        Image(systemName: "link").foregroundStyle(Color.quiet).padding(.leading, 16).accessibilityHidden(true)
                        TextField("Paste any link", text: $text)
                            .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled().submitLabel(.go)
                            .padding(.horizontal, 8).frame(minHeight: 58)
                            .onSubmit { look(text) }
                            .accessibilityIdentifier("link")
                        Button { if text.isEmpty { paste() } else { look(text) } } label: { Text(text.isEmpty ? "Paste" : "Get").font(.headline).frame(minWidth: 84, minHeight: 46).contentShape(.rect) }
                            .background(Color.signal, in: .rect(cornerRadius: 13)).foregroundStyle(Color.onSignal).buttonStyle(.plain).padding(.trailing, 6)
                    }
                    .background(Color.card, in: .rect(cornerRadius: 18))
                    .overlay { RoundedRectangle(cornerRadius: 18).strokeBorder(Color.line, lineWidth: 1) }
                    Button { sheet = .convert } label: {
                        HStack(spacing: 14) {
                            Image(systemName: "wand.and.rays").font(.body.weight(.semibold)).frame(width: 42, height: 42).background(Color.tint, in: .rect(cornerRadius: 12)).foregroundStyle(Color.stored)
                            VStack(alignment: .leading, spacing: 1) {
                                Text("Convert and edit").font(.headline)
                                Text("Videos and sounds: MP3, smaller, GIF, cut").font(.subheadline).foregroundStyle(Color.quiet)
                            }
                            Spacer()
                            Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Color.quiet)
                        }
                        .padding(12).frame(maxWidth: .infinity).card().contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    if model.offer { Copied(model: model) { look($0) } }
                    if let newer = Newer.shared.offer { NewerRow(offer: newer) }
                    if model.paused || model.jobs.contains(where: \.active) {
                        HStack {
                            Text(model.paused ? "Paused" : waiting).foregroundStyle(Color.quiet)
                            Spacer()
                            Button { if model.paused { model.continueAll() } else { model.pauseAll() } } label: {
                                Label(model.paused ? "Continue all" : "Pause all", systemImage: model.paused ? "play.fill" : "pause.fill").font(.subheadline.weight(.semibold)).frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                        }
                        .font(.subheadline).padding(.horizontal, 4)
                    }
                    if model.jobs.isEmpty { Welcome() }
                    let shown = query.isEmpty ? model.jobs : model.jobs.filter { $0.title.localizedStandardContains(query) || $0.url.absoluteString.localizedStandardContains(query) }
                    let going = shown.filter { $0.active || $0.state == .paused }, rest = shown.filter { !$0.active && $0.state != .paused }
                    if !query.isEmpty, shown.isEmpty { ContentUnavailableView.search(text: query).padding(.top, 24) }
                    if !going.isEmpty {
                        heading("In progress", count: going.count)
                        // Its state in the identity: a row moving to the other list is drawn anew.
                        ForEach(going) { job in Row(job: job, model: model, play: open) { deleting = job }.id("\(job.id)|\(job.state)") }
                    }
                    if !rest.isEmpty {
                        heading("Saved", count: rest.count)
                        ForEach(rest) { job in Row(job: job, model: model, play: open) { deleting = job }.id("\(job.id)|\(job.state)") }
                    }
                }
                .padding(16)
                // On an iPad the list stays a readable width, in the middle.
                .frame(maxWidth: 840)
                .frame(maxWidth: .infinity)
            }
            .background(Color.ground.ignoresSafeArea())
            .foregroundStyle(Color.ink)
            .navigationTitle("One for All")
            .modifier(Search(query: $query, shown: !model.jobs.isEmpty))
            .navigationDestination(item: $playing) { Player(url: $0) }
            .quickLookPreview($showing)
            .toolbar {
                Button("Settings", systemImage: "slider.horizontal.3") { sheet = .settings }
            }
        }
        .sheet(item: $choosing, onDismiss: askNext) { l in ChooseSheet(url: l.url, usual: model.shelf.usual) { chosen in
            text = ""
            model.add(chosen)
        } }
        // Links shared with "Every quality" come here one at a time.
        .onChange(of: model.asking, initial: true) { askNext() }
        .sheet(item: $sheet) { which in
            switch which {
            case .settings: SettingsSheet(model: model)
            case .convert: ConvertSheet(model: model)
            }
        }
        .onChange(of: model.films, initial: true) { if !model.films.isEmpty { choosing = nil; sheet = .convert } }
        .alert("That is not a link", isPresented: $model.notALink) {} message: { Text("Copy a link first: to a video, a song or any file.") }
        .confirmationDialog("Delete this?", isPresented: Binding { deleting != nil } set: { if !$0 { deleting = nil } }, titleVisibility: .visible, presenting: deleting) { job in
            if !job.files.isEmpty { Button(model.inPhotos(job) ? "Delete from iPhone and Photos" : "Delete the file", role: .destructive) { model.remove(job, files: true) } }
            Button("Only take it off the list") { model.remove(job, files: false) }
        } message: { job in
            if !job.files.isEmpty, model.inPhotos(job) { Text("iOS asks once more before it removes the copy in Photos.") }
        }
    }

    private func heading(_ name: String, count: Int) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(name).font(.title3.weight(.semibold))
            Text("\(count)").font(.subheadline.weight(.semibold)).monospacedDigit().foregroundStyle(Color.quiet)
            Spacer()
        }
        .padding(.top, 8).padding(.horizontal, 4).accessibilityElement(children: .combine).accessibilityAddTraits(.isHeader)
    }

    private func open(_ file: URL) { if playable(file) { playing = file } else { showing = file } }

    private func askNext() {
        guard choosing == nil, sheet == nil, !model.asking.isEmpty else { return }
        choosing = Link(url: model.asking.removeFirst())
    }

    private var waiting: String {
        let n = model.jobs.count { $0.state == .waiting }
        if !model.online, n > 0 { return "No connection, \(n) waiting" }
        return n == 0 ? "Working" : "\(n) waiting"
    }
    private func paste() {
        let board = UIPasteboard.general
        // When iOS does not let the app paste, its own button still may.
        if let text = board.string ?? board.url?.absoluteString { look(text) } else if board.hasStrings || board.hasURLs { model.offer = true } else { look("") }
    }
    private func look(_ raw: String) {
        model.offer = false
        let plain = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let url = link(in: raw) ?? (plain.contains(".") && !plain.contains(" ") && !plain.contains(":") ? URL(string: "https://\(plain)") : nil)
        if let url, isWeb(url) { choosing = Link(url: url) } else { model.notALink = true }
    }
}

/// Apple's own button, so that the app reads nothing before it is pressed.
/// A newer version is on the website.
struct NewerRow: View {
    let offer: Newer.Offer
    @Environment(\.openURL) private var openURL

    var body: some View {
        HStack(spacing: 8) {
            Label("Version \(offer.version) is out", systemImage: "arrow.down.app")
            Spacer()
            Button("Get it") { openURL(offer.page) }.buttonStyle(.borderedProminent).buttonBorderShape(.capsule).tint(Color.stored)
            Button { Newer.shared.later() } label: { Image(systemName: "xmark").font(.footnote.weight(.semibold)).frame(minWidth: 44, minHeight: 44) }.buttonStyle(.plain).foregroundStyle(Color.quiet).accessibilityLabel("Later")
        }
        .padding(.leading, 16).padding(.trailing, 4).frame(minHeight: 54).card()
    }
}

struct Copied: View {
    let model: Downloads
    let take: (String) -> Void

    var body: some View {
        HStack(spacing: 8) {
            Label("Link copied", systemImage: "link")
            Spacer()
            PasteButton(supportedContentTypes: [.url, .plainText]) { providers in Task { take(await read(providers)) } }.buttonBorderShape(.capsule).tint(Color.stored)
            Button { model.offer = false } label: { Image(systemName: "xmark").font(.footnote.weight(.semibold)).frame(minWidth: 44, minHeight: 44) }.buttonStyle(.plain).foregroundStyle(Color.quiet).accessibilityLabel("Not now")
        }
        .padding(.leading, 16).padding(.trailing, 4).frame(minHeight: 54).card()
    }

    private func read(_ providers: [NSItemProvider]) async -> String {
        for p in providers {
            if p.canLoadObject(ofClass: URL.self), let u = await withCheckedContinuation({ c in _ = p.loadObject(ofClass: URL.self) { @Sendable u, _ in c.resume(returning: u) } }) { return u.absoluteString }
            if p.canLoadObject(ofClass: String.self), let t = await withCheckedContinuation({ c in _ = p.loadObject(ofClass: String.self) { @Sendable t, _ in c.resume(returning: t) } }) { return t }
        }
        return ""
    }
}

/// The first screen, before anything was downloaded: what a link can bring, in four cards.
struct Welcome: View {
    @Environment(\.horizontalSizeClass) private var size
    private var columns: Int { size == .regular ? 4 : 2 }
    private let cards: [(icon: String, title: String, text: String)] = [
        ("play.rectangle.fill", "Videos and music", "From almost any site, in the quality you pick."),
        ("doc.zipper", "Any file", "ZIP, RAR, PDF, apps, games: whatever the link leads to."),
        ("checkmark.shield.fill", "Checked first", "Every file is looked at before it is kept. A dangerous one waits for you."),
        ("pause.circle.fill", "Pause and go on", "What arrived is kept, even when the connection drops."),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            // Four across on an iPad, two on an iPhone; the cards of a row are as tall as each other.
            Grid(horizontalSpacing: 12, verticalSpacing: 12) {
                ForEach(Array(stride(from: 0, to: cards.count, by: columns)), id: \.self) { first in
                    GridRow {
                        ForEach(cards[first..<min(first + columns, cards.count)], id: \.title) { card in
                            VStack(alignment: .leading, spacing: 10) {
                                Image(systemName: card.icon).font(.title3.weight(.semibold)).foregroundStyle(Color.stored)
                                    .frame(width: 44, height: 44).background(Color.tint, in: .rect(cornerRadius: 12)).accessibilityHidden(true)
                                Text(card.title).font(.headline)
                                Text(card.text).font(.subheadline).foregroundStyle(Color.quiet).fixedSize(horizontal: false, vertical: true)
                                Spacer(minLength: 0)
                            }
                            .padding(16).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading).card()
                            .accessibilityElement(children: .combine)
                        }
                    }
                }
            }
            Label("Or share a link to One for All from any app.", systemImage: "square.and.arrow.up")
                .font(.subheadline).foregroundStyle(Color.quiet).padding(.horizontal, 4).padding(.top, 4)
        }
    }
}

struct Row: View {
    let job: Job
    let model: Downloads
    let play: (URL) -> Void
    let remove: () -> Void

    var body: some View {
        let files = job.state == .done ? model.urls(job) : []
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                Button { if let f = files.first { play(f) } } label: { picture(files.first) }.disabled(files.isEmpty).accessibilityLabel(playable(files) ? "Play \(name)" : "Open \(name)")
                VStack(alignment: .leading, spacing: 2) {
                    Text(name).font(.subheadline.weight(.semibold)).lineLimit(2).truncationMode(.middle)
                    Text(info).font(.footnote).lineLimit(4).foregroundStyle(job.state == .failed ? Color.red : Color.quiet)
                    if job.state == .done, let s = job.safety {
                        // The verdict on its own line; the reasons are one tap away.
                        Button { about = true } label: {
                            HStack(spacing: 4) {
                                Label(s.level.name, systemImage: s.level.symbol)
                                Image(systemName: "chevron.right").font(.caption2.weight(.semibold)).accessibilityHidden(true)
                            }
                            .font(.footnote.weight(.medium)).foregroundStyle(s.level.color).lineLimit(1).padding(.top, 2)
                        }
                        .accessibilityHint("Shows why")
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
                .onTapGesture { if let f = files.first { play(f) } }
                actions(files)
            }
            if job.state == .running || job.state == .paused || job.state == .waiting && (job.kept ?? 0) > 0, job.share > 0 { ProgressView(value: job.share).tint(job.state == .paused ? Color.quiet : Color.stored).animation(.default, value: job.share) }
        }
        .buttonStyle(.plain)
        .padding(12).frame(maxWidth: .infinity, alignment: .leading).card()
        .sheet(isPresented: $about) { if let s = job.safety { AboutFile(job: job, report: s) } }
        .contextMenu {
            if let f = files.first { Button(playable(files) ? "Play" : "Open", systemImage: playable(files) ? "play.fill" : "eye") { play(f) } }
            if job.safety != nil { Button("About this file", systemImage: "checkmark.shield") { about = true } }
            if held { Button("Save anyway", systemImage: "square.and.arrow.down") { model.saveAnyway(job) } }
            if !files.isEmpty { ShareLink(items: files) { Label("Share", systemImage: "square.and.arrow.up") } }
            if job.state == .running { Button("Pause", systemImage: "pause.fill") { model.pause(job) }; Button("Stop and throw away", systemImage: "xmark") { model.stop(job) } }
            if job.state == .paused { Button("Continue", systemImage: "play.fill") { model.resume(job) } }
            if job.state == .failed && !held || job.state == .stopped { Button("Try again", systemImage: "arrow.clockwise") { model.again(job) } }
            Button("Delete", systemImage: "trash", role: .destructive, action: remove)
        }
    }

    @State private var about = false
    private var name: String { job.title.isEmpty ? job.url.absoluteString : job.title }
    private func playable(_ files: [URL]) -> Bool { files.first.map(OneForAll.playable) ?? false }
    private var held: Bool { job.state == .failed && job.safety?.level == .danger && job.risky != true }

    private func picture(_ file: URL?) -> some View {
        Thumbnail(file: file, remote: job.thumb, badge: job.file == true && !held && job.state != .failed ? Safety.ext(job.files.first ?? job.title).uppercased() : nil, icon: held ? "xmark.shield" : job.state == .failed ? "exclamationmark.triangle" : job.file == true ? fileIcon(job.files.first ?? job.title) : job.choice.isSound ? "waveform" : job.active ? "arrow.down" : "film")
            .overlay { if playable([file].compactMap(\.self)) { Image(systemName: "play.fill").font(.caption).foregroundStyle(.white).padding(8).background(.black.opacity(0.55), in: .circle) } }
    }

    @ViewBuilder private func actions(_ files: [URL]) -> some View {
        if job.state == .done {
            if !files.isEmpty { ShareLink(items: files) { icon("square.and.arrow.up") }.accessibilityLabel("Share \(name)") }
            Menu {
                if job.safety != nil { Button("About this file", systemImage: "checkmark.shield") { about = true } }
                Button("Delete", systemImage: "trash", role: .destructive, action: remove)
            } label: { icon("ellipsis") }.accessibilityLabel("More for \(name)")
        } else if job.state == .paused {
            Button { model.resume(job) } label: { icon("play.fill") }.accessibilityLabel("Continue")
            Button(action: remove) { icon("trash") }.accessibilityLabel("Delete")
        } else if job.active {
            if job.state == .running { Button { model.pause(job) } label: { icon("pause.fill") }.accessibilityLabel("Pause") }
            if job.state == .waiting, !model.paused {
                if case .later = model.gate.hold(job) { Button { model.startNow(job) } label: { icon("play.fill") }.accessibilityLabel("Start now") } else if model.canMove(job) {
                    Button { model.moveToFront(job) } label: { icon("arrow.up.to.line") }.accessibilityLabel("Move to front")
                }
            }
            if job.state != .running { Button { model.stop(job) } label: { icon("xmark") }.accessibilityLabel("Stop") }
        } else if held {
            Button { about = true } label: { icon("info.circle") }.accessibilityLabel("Why")
            Menu {
                Button("Save anyway", systemImage: "square.and.arrow.down") { model.saveAnyway(job) }
                Button("Delete", systemImage: "trash", role: .destructive, action: remove)
            } label: { icon("ellipsis") }.accessibilityLabel("More for \(name)")
        } else {
            Button { model.again(job) } label: { icon("arrow.clockwise") }.accessibilityLabel("Try again")
            Button(action: remove) { icon("trash") }.accessibilityLabel("Delete")
        }
    }

    private func icon(_ n: String) -> some View { Image(systemName: n).font(.body.weight(.medium)).foregroundStyle(Color.quiet).frame(minWidth: 44, minHeight: 44).contentShape(.rect) }
    private var info: String {
        switch job.state {
        case .waiting:
            switch model.gate.hold(job) {
            case .later(let at) where !job.error.isEmpty: "\(job.error == busyText ? "The site is busy." : "Connection lost.")\(keptText) Tries again at \(at.formatted(date: .omitted, time: .shortened))."
            case .offline: "No connection.\(keptText) It goes on when the connection is back."
            case .later(let at): "Starts \(moment(at))"
            case .wifi: "Waiting for Wi-Fi"
            case .paused: job.plan?.start.flatMap { $0 > .now ? "Paused, starts \(moment($0))" : nil } ?? "Paused"
            default: "Waiting"
            }
        case .running: job.step.isEmpty ? "Getting ready" : job.step
        case .done where !job.step.isEmpty: job.step
        case .done where job.file == true && job.files.count == 1:
            // The badge already shows the ending, so say what kind of file it is.
            ([Safety.kind(job.files[0])] + (job.detail?.components(separatedBy: " · ").dropFirst().filter { !$0.hasPrefix(job.safety?.level.name ?? "\u{0}") } ?? [])).joined(separator: " · ")
        case .done: job.files.count > 1 ? "\(job.files.count) files saved" : job.detail.map { d in job.safety.map { d.replacing(" · \($0.short)", with: "") } ?? d } ?? "Saved\(job.files.first.map { ", " + ($0 as NSString).pathExtension.uppercased() } ?? "")"
        case .failed where held: job.error
        case .failed: job.error + ((job.kept ?? 0) > 0 ? "\(keptText) Try again goes on from there." : "")
        case .stopped: "Stopped"
        case .paused: job.share > 0 ? "Paused at \(Int(job.share * 100)) %.\(keptText)" : "Paused.\(keptText)"
        }
    }

    /// " 35 MB kept." when part of it has arrived.
    private var keptText: String {
        guard let n = job.kept, n > 0 else { return "" }
        return " \(ByteCountFormatter.string(fromByteCount: n, countStyle: .file)) kept."
    }
}

/// What the player inside the app plays; everything else opens in Quick Look.
func playable(_ file: URL) -> Bool { ["mp4", "mov", "m4v", "m4a", "mp3", "aac", "wav"].contains(file.pathExtension.lowercased()) }

/// The first picture of a video, as Files shows it.
struct Thumbnail: View {
    let file: URL?
    /// The site's own picture, until the file is there.
    var remote: URL?
    /// The kind of file, for one that has no picture of its own (ZIP, EXE).
    var badge: String? = nil
    let icon: String
    @State private var image: UIImage?
    @Environment(\.displayScale) private var scale

    var body: some View {
        ZStack {
            Color.tint
            if let image { Image(uiImage: image).resizable().scaledToFill() } else if let remote {
                AsyncImage(url: remote) { $0.resizable().scaledToFill() } placeholder: { Image(systemName: icon).foregroundStyle(Color.stored) }
            } else if let badge, !badge.isEmpty { Text(badge.prefix(4)).font(.subheadline.weight(.semibold)).foregroundStyle(Color.stored) } else { Image(systemName: icon).foregroundStyle(Color.stored) }
        }
        .frame(width: 84, height: 54).clipShape(.rect(cornerRadius: 11)).accessibilityHidden(true)
        .task(id: file) {
            guard let file, image == nil else { return }
            let ask = QLThumbnailGenerator.Request(fileAt: file, size: CGSize(width: 168, height: 108), scale: scale, representationTypes: .thumbnail)
            image = try? await QLThumbnailGenerator.shared.generateBestRepresentation(for: ask).uiImage
        }
    }
}

extension View {
    func card() -> some View { background(Color.card, in: .rect(cornerRadius: 16)).overlay { RoundedRectangle(cornerRadius: 16).strokeBorder(Color.line, lineWidth: 1) } }
}

/// Search appears once there is something to search.
private struct Search: ViewModifier {
    @Binding var query: String
    let shown: Bool
    func body(content: Content) -> some View {
        if shown { content.searchable(text: $query, placement: .navigationBarDrawer(displayMode: .automatic), prompt: "Search your downloads") } else { content }
    }
}
