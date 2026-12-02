import SwiftUI

/// What comes up for a link: the video with every quality it really has and the size
/// each one comes to, or a playlist to tick videos in.
struct ChooseSheet: View {
    let url: URL
    let usual: Choice
    let done: ([Pending]) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var stage = Stage.looking
    @State private var draft = Draft()
    @State private var sound = false
    @State private var height: Int?
    @State private var format = Choice.mp3
    @State private var picked: Set<URL> = []
    @State private var listPick = ListPick.video(1080)

    enum Stage { case looking, video(Engine.Answer.Look), list(Engine.Answer.Look), file(Fetch.Probe, Safety.Report), failed(String) }

    var body: some View {
        NavigationStack {
            Group {
                switch stage {
                case .looking: looking
                case .video(let l): video(l)
                case .list(let l): list(l)
                case .file(let p, let r): file(p, r)
                case .failed(let why): failed(why)
                }
            }
            .background(Color.ground.ignoresSafeArea())
            .foregroundStyle(Color.ink)
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .tint(Color.stored)
        .presentationDetents([.large])
        .presentationBackground(Color.ground)
        .task { await look(list: isList(url)) }
    }

    private var title: String {
        switch stage {
        case .list: "Playlist"
        case .file: "File"
        case .failed: "Download"
        default: "Download"
        }
    }

    // MARK: looking

    private func look(list: Bool) async {
        stage = .looking
        // A zip, a game, an installer: asked of the site first, which takes a moment.
        if !list, Fetch.worthAsking(url) || Fetch.named(url), let p = try? await Fetch.probe(Fetch.secured(url)), Fetch.isFile(p) {
            return stage = .file(p, Safety.before(name: p.name, url: url))
        }
        let a = await Engine.shared.call("look", ["url": url.absoluteString, "list": list, "av1": Downloads.av1, "archive": Downloads.archive.path(percentEncoded: false)])
        guard let l = a.look else {
            log.error("look: \(a.error ?? "", privacy: .private)")
            return stage = .failed(explain(a.error ?? ""))
        }
        if l.list {
            let entries = l.entries ?? []
            picked = Set(entries.filter { $0.saved != true }.map(\.url))
            listPick = usual.isSound ? .sound(usual) : .video(usual == .p720 ? 720 : usual == .p480 ? 480 : 1080)
            stage = .list(l)
        } else {
            sound = usual.isSound
            format = usual.isSound ? usual : .mp3
            height = start(l.qualities ?? [])
            stage = .video(l)
        }
    }

    /// The usual quality, or the nearest the video has below it.
    private func start(_ q: [Engine.Answer.Quality]) -> Int? {
        let want = usual == .p720 ? 720 : usual == .p480 ? 480 : 1080
        let fits = q.filter { $0.height <= want }
        return (fits.first ?? q.last)?.height
    }

    private var looking: some View {
        VStack(spacing: 16) {
            ProgressView().controlSize(.large)
            Text("Looking at the link").font(.headline)
            Text(url.host() ?? url.absoluteString).font(.subheadline).foregroundStyle(Color.quiet)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityElement(children: .combine)
    }

    private func failed(_ why: String) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Label(why, systemImage: "exclamationmark.triangle.fill").font(.subheadline).foregroundStyle(Color.quiet)
                Text("You can still try one of these.").font(.headline)
                Choices(usual: usual) { c in finish([Pending(url: url, title: "", choice: c, plan: plan())]) }
                Button("Look again") { Task { await look(list: isList(url)) } }.frame(maxWidth: .infinity, minHeight: 44)
            }
            .padding(20)
        }
    }

    // MARK: one video

    private func video(_ l: Engine.Answer.Look) -> some View {
        let all = l.qualities ?? []
        return ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                Header(look: l)
                if mayBeList(url), !isList(url) {
                    Button { Task { await look(list: true) } } label: {
                        Label("Part of a playlist. Show all its videos", systemImage: "list.bullet.rectangle").font(.subheadline.weight(.semibold)).frame(maxWidth: .infinity, minHeight: 48)
                    }
                    .buttonStyle(.plain).background(Color.tint, in: .rect(cornerRadius: 12)).foregroundStyle(Color.stored)
                }
                Picker("Save as", selection: $sound) { Text("Video").tag(false); Text("Only sound").tag(true) }.pickerStyle(.segmented)
                if sound {
                    VStack(spacing: 8) {
                        Option(title: "MP3", note: "Plays everywhere", size: l.duration.map { Int($0 * 190 * 125) }, about: true, on: format == .mp3) { format = .mp3 }
                        Option(title: "M4A", note: "As the site has it, nothing lost again", size: l.audio, on: format == .m4a) { format = .m4a }
                    }
                } else if all.isEmpty {
                    Text("The site does not say which qualities it has. The best one up to 1080p is saved.").font(.subheadline).foregroundStyle(Color.quiet)
                } else {
                    VStack(spacing: 8) {
                        ForEach(all) { q in
                            Option(title: name(q.height), note: note(q), size: q.size, about: q.exact == false, on: height == q.height) { height = q.height }
                        }
                    }
                    if !Downloads.av1 { Text("Sharper than 1080p plays on iPhone 15 Pro and newer.").font(.footnote).foregroundStyle(Color.quiet) }
                }
                Timing(draft: $draft, list: false)
                if l.saved == true { Label("You saved this one before.", systemImage: "checkmark.circle").font(.footnote).foregroundStyle(Color.quiet) }
            }
            .padding(20)
        }
        .safeAreaInset(edge: .bottom) {
            let picked = all.first { $0.height == height }
            let size = sound ? (format == .m4a ? l.audio : l.duration.map { Int($0 * 190 * 125) }) : picked?.size
            let about = sound ? format == .mp3 : picked?.exact == false
            Bar(title: "Download", detail: size.map { (about ? "about " : "") + bytes($0) }) {
                let choice: Choice = sound ? format : .best
                finish([Pending(url: url, title: l.title, choice: choice, plan: plan(), height: sound ? nil : height, thumb: l.thumbnail)])
            }
        }
    }

    private func name(_ h: Int) -> String { h >= 2160 ? "4K" : h >= 1440 ? "2K" : "\(h)p" }
    private func note(_ q: Engine.Answer.Quality) -> String {
        let label = q.height >= 1440 ? "\(q.height)p" : q.height >= 720 ? "HD" : q.height >= 480 ? "SD" : "Small"
        return [label, q.fps > 30 ? "\(q.fps) fps" : nil, q.codec == "H.264" ? nil : q.codec].compactMap(\.self).joined(separator: " · ")
    }

    // MARK: a file

    private func file(_ p: Fetch.Probe, _ r: Safety.Report) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                HStack(spacing: 14) {
                    Image(systemName: fileIcon(p.name)).font(.title2).frame(width: 56, height: 56).background(Color.tint, in: .rect(cornerRadius: 14)).foregroundStyle(Color.stored)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(Safety.clean(p.name)).font(.headline).lineLimit(3)
                        Text([Safety.ext(p.name).uppercased(), p.size.map { bytes(Int($0)) }, p.url.host()].compactMap { $0?.isEmpty == false ? $0 : nil }.joined(separator: " · "))
                            .font(.subheadline).foregroundStyle(Color.quiet)
                    }
                }
                .accessibilityElement(children: .combine)
                Verdict(report: r, early: true)
                if !p.ranges { Text("This site sends the file only in one piece, so after a stop it starts again from the beginning.").font(.footnote).foregroundStyle(Color.quiet) }
                Text("It is saved in Files, under On My iPhone, One for All.").font(.footnote).foregroundStyle(Color.quiet)
                Timing(draft: $draft, list: false)
            }
            .padding(20)
        }
        .safeAreaInset(edge: .bottom) {
            Bar(title: "Download", detail: p.size.map { bytes(Int($0)) }) {
                finish([Pending(url: Fetch.secured(url), title: Safety.clean(p.name), choice: .best, plan: plan(), file: true)])
            }
        }
    }

    // MARK: a playlist

    enum ListPick: Hashable {
        case video(Int)
        case sound(Choice)
        var name: String {
            switch self {
            case .video(let h): h >= 2160 ? "Up to 4K" : "Up to \(h)p"
            case .sound(let c): "\(c.name) sound"
            }
        }
    }

    private func list(_ l: Engine.Answer.Look) -> some View {
        let entries = l.entries ?? []
        let chosen = entries.filter { picked.contains($0.url) }
        let all = picked.count == entries.count
        let options: [ListPick] = (Downloads.av1 ? [.video(2160)] : []) + [.video(1080), .video(720), .video(480), .sound(.mp3), .sound(.m4a)]
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 12) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(l.title.isEmpty ? "Playlist" : l.title).font(.title3.weight(.bold)).lineLimit(3)
                    Text([l.uploader, "\(entries.count) videos"].compactMap { $0?.isEmpty == false ? $0 : nil }.joined(separator: " · ")).font(.subheadline).foregroundStyle(Color.quiet)
                }
                HStack {
                    Text("\(picked.count) of \(entries.count) chosen").font(.subheadline.weight(.semibold)).monospacedDigit().contentTransition(.numericText())
                    Spacer()
                    Button(all ? "Choose none" : "Choose all") {
                        withAnimation(.snappy) { picked = all ? [] : Set(entries.map(\.url)) }
                    }
                    .font(.subheadline.weight(.semibold)).frame(minHeight: 44)
                }
                VStack(spacing: 0) {
                    HStack {
                        Text("Quality")
                        Spacer()
                        Picker("Quality", selection: $listPick) { ForEach(options, id: \.self) { Text($0.name).tag($0) } }.labelsHidden()
                    }
                    .frame(minHeight: 50)
                }
                .padding(.horizontal, 16).background(Color.card, in: .rect(cornerRadius: 12))
                Timing(draft: $draft, list: true)
                ForEach(Array(entries.enumerated()), id: \.element.id) { i, e in
                    EntryRow(entry: e, number: i + 1, on: picked.contains(e.url)) {
                        if picked.contains(e.url) { picked.remove(e.url) } else { picked.insert(e.url) }
                    }
                }
                if entries.count >= 500 { Text("Showing the first 500 videos.").font(.footnote).foregroundStyle(Color.quiet) }
            }
            .padding(20)
        }
        .sensoryFeedback(.selection, trigger: picked)
        .safeAreaInset(edge: .bottom) {
            Bar(title: chosen.count == 1 ? "Download 1 video" : "Download \(chosen.count) videos", detail: nil) {
                let times = draft.every.times(chosen.count, from: draft.plan().start ?? .now)
                let spread = draft.every != .none || draft.plan().start != nil
                finish(zip(chosen, times).map { e, at in
                    switch listPick {
                    case .video(let h): Pending(url: e.url, title: e.title, choice: .best, plan: spread ? Plan(start: at) : nil, height: h, thumb: e.thumbnail)
                    case .sound(let c): Pending(url: e.url, title: e.title, choice: c, plan: spread ? Plan(start: at) : nil, thumb: e.thumbnail)
                    }
                })
            }
            .disabled(chosen.isEmpty)
        }
    }

    // MARK: done

    private func plan() -> Plan? { draft.plan().start.map { Plan(start: $0) } }

    private func finish(_ p: [Pending]) {
        done(p)
        dismiss()
    }
}

/// The picture, title and who made it.
private struct Header: View {
    let look: Engine.Answer.Look

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picture(url: look.thumbnail, duration: look.duration)
                .aspectRatio(16 / 9, contentMode: .fit).frame(maxWidth: .infinity).clipShape(.rect(cornerRadius: 14))
            Text(look.title).font(.headline).lineLimit(3)
            if let who = look.uploader, !who.isEmpty { Text(who).font(.subheadline).foregroundStyle(Color.quiet) }
        }
    }
}

/// A picture from the site, with the length on it.
struct Picture: View {
    let url: URL?
    let duration: Double?

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            Color.tint
            AsyncImage(url: url) { $0.resizable().scaledToFill() } placeholder: { Image(systemName: "film").foregroundStyle(Color.stored.opacity(0.5)) }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            if let d = duration, d > 0 {
                Text(length(d)).font(.caption2.weight(.semibold)).monospacedDigit().padding(.horizontal, 5).padding(.vertical, 2)
                    .background(.black.opacity(0.7), in: .rect(cornerRadius: 4)).foregroundStyle(.white).padding(5)
            }
        }
        .clipped()
        .accessibilityHidden(true)
    }
}

private struct Option: View {
    let title: String
    let note: String
    let size: Int?
    var about = false
    let on: Bool
    let pick: () -> Void

    var body: some View {
        Button(action: pick) {
            HStack(spacing: 12) {
                Image(systemName: on ? "largecircle.fill.circle" : "circle").font(.title3).foregroundStyle(on ? Color.stored : Color.quiet)
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).font(.headline)
                    if !note.isEmpty { Text(note).font(.footnote).foregroundStyle(Color.quiet) }
                }
                Spacer()
                if let size { Text((about ? "about " : "") + bytes(size)).font(.subheadline.weight(.medium)).monospacedDigit().foregroundStyle(on ? Color.ink : Color.quiet) }
            }
            .padding(.horizontal, 14).frame(minHeight: 58)
            .background(on ? Color.tint : Color.card, in: .rect(cornerRadius: 14))
            .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(on ? Color.stored : Color.line, lineWidth: on ? 1.5 : 1) }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
        .sensoryFeedback(.selection, trigger: on)
    }
}

private struct EntryRow: View {
    let entry: Engine.Answer.Entry
    let number: Int
    let on: Bool
    let toggle: () -> Void

    var body: some View {
        Button(action: toggle) {
            HStack(spacing: 12) {
                Image(systemName: on ? "checkmark.circle.fill" : "circle").font(.title2).foregroundStyle(on ? Color.stored : Color.line).frame(width: 28)
                Picture(url: entry.thumbnail, duration: entry.duration).frame(width: 112, height: 63).clipShape(.rect(cornerRadius: 9))
                VStack(alignment: .leading, spacing: 3) {
                    Text(entry.title.isEmpty ? entry.url.absoluteString : entry.title).font(.subheadline.weight(.medium)).lineLimit(2).multilineTextAlignment(.leading)
                    HStack(spacing: 6) {
                        Text("\(number)").monospacedDigit()
                        if entry.saved == true { Text("Saved before").padding(.horizontal, 6).padding(.vertical, 1).background(Color.tint, in: .capsule).foregroundStyle(Color.stored) }
                    }
                    .font(.caption).foregroundStyle(Color.quiet)
                }
                Spacer(minLength: 0)
            }
            .padding(8).background(Color.card, in: .rect(cornerRadius: 14))
            .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(on ? Color.stored.opacity(0.6) : Color.line, lineWidth: 1) }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

/// When to start; for a playlist also how far apart.
private struct Timing: View {
    @Binding var draft: Draft
    let list: Bool

    var body: some View {
        VStack(spacing: 0) {
            HStack { Text("When"); Spacer(); Picker("When", selection: $draft.when) { ForEach(When.allCases) { Text($0.name).tag($0) } }.labelsHidden() }.frame(minHeight: 50)
            if draft.when == .date { HStack { Text("Start"); Spacer(); DatePicker("Start", selection: $draft.date, in: Date.now...).labelsHidden() }.frame(minHeight: 50) }
            if list {
                Divider()
                HStack { Text("One every"); Spacer(); Picker("One every", selection: $draft.every) { ForEach(Every.allCases) { Text($0.name).tag($0) } }.labelsHidden() }.frame(minHeight: 50)
            }
        }
        .padding(.horizontal, 16).background(Color.card, in: .rect(cornerRadius: 12))
    }
}

/// The one button that matters, always in reach of the thumb.
private struct Bar: View {
    let title: String
    let detail: String?
    let action: () -> Void
    @Environment(\.isEnabled) private var enabled

    var body: some View {
        Button(action: action) {
            HStack {
                Image(systemName: "arrow.down.circle.fill")
                Text(title).font(.headline)
                if let detail { Text(detail).font(.subheadline).monospacedDigit().opacity(0.75) }
            }
            .frame(maxWidth: .infinity, minHeight: 56)
            .background(enabled ? Color.signal : Color.line, in: .rect(cornerRadius: 16))
            .foregroundStyle(Color.onSignal)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .padding(.horizontal, 20).padding(.top, 10).padding(.bottom, 6)
        .background(.bar)
        .accessibilityIdentifier("download")
    }
}

nonisolated func bytes(_ n: Int) -> String { ByteCountFormatter.string(fromByteCount: Int64(n), countStyle: .file) }
nonisolated func length(_ seconds: Double) -> String {
    let s = Int(seconds.rounded())
    return s >= 3600 ? String(format: "%d:%02d:%02d", s / 3600, s / 60 % 60, s % 60) : String(format: "%d:%02d", s / 60, s % 60)
}
