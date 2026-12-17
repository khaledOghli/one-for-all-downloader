import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Opens when someone presses Share in a video app and picks One for All, or the action "Download with One for All".
final class ShareController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let model = ShareModel(close: { [weak self] in self?.extensionContext?.completeRequest(returningItems: nil) }, openApp: { [weak self] in self?.openApp($0) })
        let host = UIHostingController(rootView: ShareSheet(model: model))
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(host.view)
        host.didMove(toParent: self)
        let items = (extensionContext?.inputItems as? [NSExtensionItem]) ?? []
        Task { await model.read(items) }
    }

    /// The download needs more memory than a share sheet is given, so the app does it.
    private func openApp(_ url: URL) {
        var next: UIResponder? = self
        while let r = next {
            if let app = r as? UIApplication { return app.open(url) }
            next = r.next
        }
    }
}

@Observable
final class ShareModel {
    enum Step: Equatable { case reading, choosing, films, done, failed(String) }
    private(set) var step = Step.reading
    private(set) var url: URL?
    private(set) var title = ""
    let usual = Shelf().usual
    var draft = Draft()
    /// Next time, sharing starts at once in the quality picked now.
    var always = false
    private(set) var films: [String] = []
    private(set) var starts: Date?
    private(set) var asked = false
    let close: () -> Void
    private let openApp: (URL) -> Void
    /// "Download with One for All", in the list of actions: never asks, and has no shelf.
    private let atOnce = Bundle.main.object(forInfoDictionaryKey: "OFAStartAtOnce") as? Bool == true

    init(close: @escaping () -> Void, openApp: @escaping (URL) -> Void) {
        self.close = close
        self.openApp = openApp
    }

    func read(_ items: [NSExtensionItem]) async {
        title = items.compactMap { $0.attributedTitle?.string ?? $0.attributedContentText?.string }.first ?? ""
        let providers = items.flatMap { $0.attachments ?? [] }
        for p in providers where p.hasItemConformingToTypeIdentifier(UTType.url.identifier) {
            if let u = try? await p.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL, ["http", "https"].contains(u.scheme ?? "") { url = u; break }
        }
        if url == nil {
            for p in providers where p.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
                if let t = try? await p.loadItem(forTypeIdentifier: UTType.plainText.identifier) as? String, let u = link(in: t) { url = u; break }
            }
        }
        if url == nil { url = link(in: title) }
        if url == nil { await copy(providers.filter { $0.hasItemConformingToTypeIdentifier(UTType.movie.identifier) }) }
        draft = Draft(url)
        if let found = url { title = title.replacing(found.absoluteString, with: "").trimmingCharacters(in: .whitespacesAndNewlines) }
        step = !films.isEmpty ? .films : url == nil ? .failed("There is no link in what was shared.") : .choosing
        if step == .choosing, atOnce, let url, isWeb(url), let handover = Handover.url(for: url, title: title) { finish(handover) }
        else if step == .choosing, Shelf().direct { pick(usual) }
    }

    /// Videos themselves go to the converter in the app.
    private func copy(_ providers: [NSItemProvider]) async {
        guard let inbox = Shelf.inbox else { return }
        for p in providers {
            let name: String? = await withCheckedContinuation { c in
                // The system calls this on a thread of its own and deletes the file afterwards.
                _ = p.loadFileRepresentation(forTypeIdentifier: UTType.movie.identifier) { @Sendable file, _ in
                    guard let file else { return c.resume(returning: nil) }
                    let folder = UUID().uuidString
                    do {
                        try FileManager.default.createDirectory(at: inbox.appending(path: folder), withIntermediateDirectories: true)
                        try FileManager.default.copyItem(at: file, to: inbox.appending(path: folder).appending(path: file.lastPathComponent))
                        c.resume(returning: "\(folder)/\(file.lastPathComponent)")
                    } catch { c.resume(returning: nil) }
                }
            }
            if let name { films.append(name) }
        }
    }

    func convert() {
        guard step == .films else { return }
        Shelf().films += films
        finish()
    }

    func pick(_ choice: Choice) {
        guard let url, isWeb(url), step == .choosing, draft.fine else { return }
        if always { Shelf().usual = choice; Shelf().direct = true }
        let plan = draft.plan()
        starts = plan.start
        Shelf().pending.append(Pending(url: url, title: String(title.prefix(200)), choice: choice, list: draft.list, plan: plan))
        finish()
    }

    /// The app looks the link up and shows every quality, or the playlist's videos.
    func askInApp() {
        guard let url, isWeb(url), step == .choosing else { return }
        asked = true
        Shelf().pending.append(Pending(url: url, title: String(title.prefix(200)), choice: usual, ask: true))
        finish()
    }

    private func finish(_ opening: URL = URL(string: "oneforall://shared")!) {
        step = .done
        openApp(opening)
        Task {
            try? await Task.sleep(for: .seconds(1.5))
            close()
        }
    }
}

struct ShareSheet: View {
    @Bindable var model: ShareModel

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if let url = model.url { Text(model.title.isEmpty ? url.absoluteString : model.title).lineLimit(2).foregroundStyle(Color.quiet) }
                    switch model.step {
                    case .reading: ProgressView().frame(maxWidth: .infinity)
                    case .choosing:
                        Button(action: model.askInApp) {
                            Label(model.url.map(mayBeList) == true ? "Choose videos and quality" : "Every quality and size", systemImage: model.url.map(mayBeList) == true ? "checklist" : "list.bullet.rectangle")
                                .font(.headline).frame(maxWidth: .infinity, minHeight: 54)
                        }
                        .background(Color.tint, in: .rect(cornerRadius: 14)).foregroundStyle(Color.stored).buttonStyle(.plain)
                        Text("Or start at once").font(.footnote.weight(.semibold)).foregroundStyle(Color.quiet).padding(.top, 4)
                        Choices(usual: model.usual, pick: model.pick).disabled(!model.draft.fine).opacity(model.draft.fine ? 1 : 0.4)
                        Toggle(isOn: $model.always) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Always like this, without asking")
                                Text("Sharing then starts at once in the quality you tap. You can turn it off in Settings.").font(.footnote).foregroundStyle(Color.quiet)
                            }
                        }
                        .tint(Color.stored)
                        Options(draft: $model.draft, mayBeList: model.url.map(mayBeList) ?? false)
                    case .films:
                        Text(model.films.count == 1 ? "1 video" : "\(model.films.count) videos").foregroundStyle(Color.quiet)
                        Button(action: model.convert) { Text("Convert in One for All").font(.headline).frame(maxWidth: .infinity, minHeight: 54) }
                            .background(Color.signal, in: .rect(cornerRadius: 14)).foregroundStyle(Color.onSignal).buttonStyle(.plain)
                    case .done:
                        Label(model.asked ? "One for All opens with every choice. Open it if it does not open by itself." : model.starts.map { "One for All saves it. It starts \(moment($0))." } ?? "One for All takes it from here. Open the app if it does not open by itself.", systemImage: "checkmark.circle.fill").font(.headline)
                    case .failed(let text): Label(text, systemImage: "exclamationmark.triangle.fill").font(.headline)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(20)
                .foregroundStyle(Color.ink)
            }
            .background(Color.ground.ignoresSafeArea())
            .navigationTitle(model.films.isEmpty ? "Download" : "Convert")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Close", action: model.close) } }
        }
    }
}
