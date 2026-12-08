import AVFoundation
import BackgroundTasks
import Network
import os
import Photos
import SwiftUI
import UserNotifications
import VideoToolbox

struct Job: Identifiable, Codable, Equatable {
    /// Paused keeps what arrived; stopped throws it away.
    enum State: String, Codable { case waiting, running, done, failed, stopped, paused }
    /// A file to convert instead of a link to download.
    struct Change: Codable, Equatable {
        var edit: Convert.Edit
        /// In the inbox.
        var files: [String]
        var from: Double?
        var to: Double?
        var photos: Bool
    }
    var id = UUID().uuidString
    var url: URL
    var choice: Choice
    var list = false
    var title = ""
    var state = State.waiting
    var share = 0.0
    var step = ""
    var files: [String] = []
    var error = ""
    var created = Date.now
    // Lists written before these existed must still open.
    var plan: Plan?
    var front: Date?
    var change: Change?
    var height: Int?
    var thumb: URL?
    /// What was put into Photos, so that deleting removes it there too.
    var assets: [String]?
    /// "1080p · 85 MB", once saved.
    var detail: String?
    /// Tries after a lost connection, each a little later.
    var tries: Int?
    /// Bytes that arrived before it stopped, kept to go on from there.
    var kept: Int64?
    /// A file such as a zip or an installer, downloaded by the app itself.
    var file: Bool?
    /// What the check of that file found.
    var safety: Safety.Report?
    /// The person chose to save it although it looks dangerous.
    var risky: Bool?

    var active: Bool { state == .waiting || state == .running }
    /// A playlist whose videos come one by one. It is only read, so that can be done early.
    var drips: Bool { list && (plan?.every ?? .none) != .none }
}

/// What decides which job comes next.
struct Gate {
    enum Hold: Equatable { case paused, later(Date), wifi, screen, offline }
    var now = Date.now
    var paused = false
    /// The person wants Wi-Fi and there is none.
    var noWifi = false
    /// Apple's video engine only works while the app is on the screen.
    var screen = true
    /// There is no connection at all; downloads wait for it, converting does not.
    var offline = false

    func hold(_ job: Job) -> Hold? {
        if paused { return .paused }
        if let start = job.plan?.start, start > now, !job.drips { return .later(start) }
        if job.change != nil { return screen ? nil : .screen }
        if offline { return .offline }
        return noWifi ? .wifi : nil
    }

    func next(_ jobs: [Job]) -> Job? {
        let ready = jobs.filter { $0.state == .waiting && hold($0) == nil }
        if let first = ready.filter({ $0.front != nil }).max(by: { $0.front! < $1.front! }) { return first }
        return ready.min { ($0.plan?.start ?? $0.created) < ($1.plan?.start ?? $1.created) }
    }
}

/// Downloads one after the other, all on this iPhone.
@Observable
final class Downloads {
    static let shared = Downloads()
    private(set) var jobs: [Job] = []
    private(set) var version = ""
    private(set) var paused = false
    private(set) var wifi = false
    /// Whether the connection costs money, or there is none.
    private(set) var costly = false
    /// Whether there is any connection. Without one, downloads wait and keep what arrived.
    private(set) var online = true
    /// Videos that came from the share sheet, to be converted.
    var films: [URL] = []
    var notALink = false
    var shelf = Shelf()
    private var current: String?
    private var converting: Task<URL, Error>?
    private var wantsCopied = false
    private var onScreen = false
    private var resting = false
    /// A link was copied that the person was not asked about yet.
    var offer = false
    /// Links shared from other apps that the person wants to choose every quality for.
    var asking: [URL] = []
    /// Whether this iPhone plays AV1, which is all YouTube offers above 1080p.
    nonisolated static let av1 = VTIsHardwareDecodeSupported(CMVideoCodecType(0x6176_3031))
    private var arranged: [String] = ["-"]
    private var alarm: Task<Void, Never>?
    private let paths = NWPathMonitor()
    private var note = ""
    /// Photos items made by the job that runs.
    private var added: [String] = []
    private var grace = UIBackgroundTaskIdentifier.invalid
    private let file = URL.applicationSupportDirectory.appending(path: "jobs.json")
    static let home = URL.documentsDirectory
    static let archive = URL.applicationSupportDirectory.appending(path: "saved.txt")
    nonisolated static let inbox = Shelf.inbox ?? URL.applicationSupportDirectory.appending(path: "inbox")
    static let later = "dev.oneforall.app.later"

    private init() {
        try? FileManager.default.createDirectory(at: .applicationSupportDirectory, withIntermediateDirectories: true)
        jobs = (try? JSONDecoder().decode([Job].self, from: Data(contentsOf: file))) ?? []
        for i in jobs.indices where jobs[i].state == .running { jobs[i].state = .waiting }
        Self.moveOldWork()
        for i in jobs.indices where [.waiting, .paused, .failed].contains(jobs[i].state) { jobs[i].kept = Self.kept(jobs[i]) }
        sweep()
        paused = shelf.paused
        wifi = shelf.wifi
        tidyInbox()
        Task { for await r in Engine.shared.reports { received(r) } }
        Task {
            version = await Engine.shared.call("version", [:]).version ?? ""
            await refresh()
        }
        #if DEBUG
        // So that a simulator can be without Wi-Fi for some seconds: -metered 20
        // And so that the connection goes away for 20 seconds, some seconds after starting: -offline 15
        let gone = UserDefaults.standard.double(forKey: "offline")
        if gone > 0 {
            Task {
                try? await Task.sleep(for: .seconds(gone))
                connection(costly: true, expensive: false, online: false)
                try? await Task.sleep(for: .seconds(20))
                connection(costly: false, expensive: false, online: true)
            }
            return
        }
        let seconds = UserDefaults.standard.double(forKey: "metered")
        if seconds > 0 {
            costly = true
            Task {
                try? await Task.sleep(for: .seconds(seconds))
                connection(costly: false, expensive: false, online: true)
            }
            return
        }
        #endif
        // This runs on a thread of its own.
        paths.pathUpdateHandler = { @Sendable path in
            let costly = path.status != .satisfied || path.isExpensive, expensive = path.isExpensive, online = path.status == .satisfied
            Task { @MainActor in Downloads.shared.connection(costly: costly, expensive: expensive, online: online) }
        }
        paths.start(queue: DispatchQueue(label: "paths"))
    }

    // MARK: the list

    func add(_ p: Pending) { add([p]) }

    /// In the order given: the first one starts first.
    func add(_ many: [Pending]) {
        let fresh = many.filter { isWeb($0.url) }.map { Job(url: $0.url, choice: $0.choice, list: $0.list, title: $0.title, plan: $0.plan, height: $0.height, thumb: $0.thumb, file: $0.file) }
        guard !fresh.isEmpty else { return }
        jobs.insert(contentsOf: fresh.reversed(), at: 0)
        save()
        next()
    }

    func convert(_ change: Job.Change, title: String) {
        jobs.insert(Job(url: Self.inbox, choice: .best, title: title, change: change), at: 0)
        save()
        next()
    }

    /// Links the share button left, and everything that had to wait for the app.
    func catchUp(visible: Bool = true) {
        onScreen = visible
        resting = false
        let waiting = shelf.pending, shared = shelf.films
        shelf.pending = []
        shelf.films = []
        asking += waiting.filter { $0.ask == true }.map(\.url)
        add(waiting.filter { $0.ask != true })
        films += shared.map { Self.inbox.appending(path: $0) }
        if visible, wantsCopied { wantsCopied = false; takeCopied() }
        next()
    }

    /// The app is no longer on the screen.
    func left() {
        onScreen = false
        arranged = ["-"]
        arrange()
    }

    /// Someone asked for what is on the pasteboard, from outside the app.
    func copied() { if onScreen { takeCopied() } else { wantsCopied = true } }
    private func takeCopied() {
        Task {
            // Right after it appears iOS does not yet ask whether the app may paste.
            try? await Task.sleep(for: .milliseconds(600))
            let board = UIPasteboard.general
            let found = try? await board.detectedPatterns(for: [\.probableWebURL])
            guard found?.contains(\.probableWebURL) == true || board.hasURLs else { notALink = true; return }
            shelf.offered = board.changeCount
            let text = board.string
            if let url = link(in: text ?? "") ?? board.url, isWeb(url) { offer = false; add(Pending(url: url, title: "", choice: shelf.usual)) } else if text != nil { notALink = true } else {
                // The person said no, or iOS did. Its own button is always allowed.
                offer = true
            }
        }
    }

    /// Only whether there is a link. What it is stays unread until the person asks for it.
    func lookAtPasteboard() async {
        let board = UIPasteboard.general, count = board.changeCount
        guard count != shelf.offered else { return }
        let found = try? await board.detectedPatterns(for: [\.probableWebURL])
        offer = found?.contains(\.probableWebURL) == true
        if offer { shelf.offered = count }
    }

    /// Halts it and keeps what arrived, to go on from there.
    func pause(_ job: Job) {
        change(job.id) { $0.state = .paused; $0.step = "" }
        interrupt(job.id)
    }

    func resume(_ job: Job) {
        change(job.id) { $0.state = .waiting; $0.error = ""; $0.tries = nil }
        if current == job.id { goOn() }
        next()
    }

    func stop(_ job: Job) {
        change(job.id) { $0.state = .stopped }
        interrupt(job.id)
    }

    func again(_ job: Job) {
        change(job.id) { $0.state = .waiting; $0.error = ""; $0.share = 0; $0.plan?.start = nil }
        if current == job.id { goOn() }
        next()
    }

    /// Saves a file the check called dangerous, from what already arrived.
    func saveAnyway(_ job: Job) {
        change(job.id) { $0.risky = true; $0.state = .waiting; $0.error = "" }
        next()
    }

    func startNow(_ job: Job) {
        change(job.id) { $0.plan?.start = nil; $0.front = .now }
        next()
    }

    /// Whether something else would start before it.
    func canMove(_ job: Job) -> Bool {
        let g = gate
        return g.hold(job) == nil && g.next(jobs)?.id != job.id
    }

    func moveToFront(_ job: Job) {
        change(job.id) { $0.front = .now }
        next()
    }

    func pauseAll() {
        paused = true
        shelf.paused = true
        putBack()
        save()
    }

    func continueAll() {
        paused = false
        shelf.paused = false
        goOn()
        save()
        next()
    }

    func only(wifi on: Bool) {
        wifi = on
        shelf.wifi = on
        if on, costly { putBack() }
        next()
    }

    private func connection(costly now: Bool, expensive: Bool, online up: Bool) {
        costly = now
        online = up
        let downloading = jobs.first(where: { $0.id == current })?.change == nil && current != nil
        // Gone: what runs stops at once and keeps what arrived, instead of trying for minutes.
        if downloading, !up || (wifi && expensive) { putBack() }
        goOn()
        next()
    }

    var gate: Gate { Gate(paused: paused, noWifi: wifi && costly, screen: onScreen, offline: !online) }

    /// What runs waits again. What has arrived of it is kept.
    func putBack() {
        guard let id = current, let job = jobs.first(where: { $0.id == id }), job.state == .running else { return }
        change(id) { $0.state = .waiting; $0.step = "" }
        interrupt(id)
    }

    /// What was put back may not have stopped yet.
    private func goOn() {
        guard let id = current, let job = jobs.first(where: { $0.id == id }), job.state == .waiting, job.change == nil, gate.hold(job) == nil else { return }
        Engine.shared.allow(id)
        change(id) { $0.state = .running }
    }

    private func interrupt(_ id: String) {
        Engine.shared.cancel(id)
        if current == id { converting?.cancel() }
    }

    func remove(_ job: Job, files: Bool) {
        if files {
            job.files.forEach { try? FileManager.default.removeItem(at: Self.home.appending(path: $0)) }
            Task { await unsave(job) }
        }
        jobs.removeAll { $0.id == job.id }
        clean(job)
        save()
    }

    /// Whether deleting the files also takes something out of Photos.
    func inPhotos(_ job: Job) -> Bool { !(job.assets ?? []).isEmpty || (shelf.photos && job.files.contains { ["mp4", "mov", "gif"].contains(($0 as NSString).pathExtension.lowercased()) }) }

    /// Takes the copies out of Photos. iOS asks the person once more, as it always does.
    private func unsave(_ job: Job) async {
        guard inPhotos(job) else { return }
        let may = await PHPhotoLibrary.requestAuthorization(for: .readWrite)
        guard may == .authorized || may == .limited else { return }
        // Saved before the app noted what it put there: found by file name.
        let ids = (job.assets ?? []).isEmpty ? Self.found(job) : job.assets ?? []
        guard !ids.isEmpty else { return }
        // Photos runs this on a thread of its own, so it must not belong to the main one.
        let drop: @Sendable () -> Void = { PHAssetChangeRequest.deleteAssets(PHAsset.fetchAssets(withLocalIdentifiers: ids, options: nil)) }
        do { try await PHPhotoLibrary.shared().performChanges(drop) } catch { log.info("photos kept: \(error.localizedDescription, privacy: .public)") }
    }

    nonisolated private static func found(_ job: Job) -> [String] {
        let names = Set(job.files)
        let o = PHFetchOptions()
        o.predicate = NSPredicate(format: "modificationDate >= %@", job.created.addingTimeInterval(-60) as NSDate)
        o.sortDescriptors = [NSSortDescriptor(key: "modificationDate", ascending: false)]
        o.fetchLimit = 500
        var ids: [String] = []
        PHAsset.fetchAssets(with: o).enumerateObjects { a, _, _ in
            if PHAssetResource.assetResources(for: a).contains(where: { names.contains($0.originalFilename) }) { ids.append(a.localIdentifier) }
        }
        return ids
    }

    private func clean(_ job: Job) {
        try? FileManager.default.removeItem(at: Self.work(job))
        job.change?.files.forEach { try? FileManager.default.removeItem(at: Self.inbox.appending(path: $0).deletingLastPathComponent()) }
    }

    /// What was chosen for converting and then left there.
    private func tidyInbox() {
        let used = Set((jobs.filter { $0.state != .done }.flatMap { $0.change?.files ?? [] } + shelf.films).compactMap { $0.split(separator: "/").first.map(String.init) })
        for name in (try? FileManager.default.contentsOfDirectory(atPath: Self.inbox.path(percentEncoded: false))) ?? [] where !used.contains(name) { try? FileManager.default.removeItem(at: Self.inbox.appending(path: name)) }
    }

    func urls(_ job: Job) -> [URL] { job.files.map { Self.home.appending(path: $0) }.filter { FileManager.default.fileExists(atPath: $0.path(percentEncoded: false)) } }

    private func change(_ id: String, keep: Bool = true, _ body: (inout Job) -> Void) {
        guard let i = jobs.firstIndex(where: { $0.id == id }) else { return }
        body(&jobs[i])
        if keep { save() }
    }

    private func save() {
        try? JSONEncoder().encode(Array(jobs.prefix(2_000))).write(to: file, options: .atomic)
        arrange()
    }

    private func received(_ r: Engine.Report) {
        change(r.id, keep: false) {
            guard $0.state == .running else { return }
            if let t = r.title, !t.isEmpty { $0.title = t }
            if let s = r.share { $0.share = s }
            let left = r.eta.map { $0 <= 0 ? "" : $0 < 60 ? ", \(Int($0)) s left" : ", \(Int($0 / 60)) min left" } ?? ""
            if let s = r.step { $0.step = s } else if let s = r.share { $0.step = "\(r.sound == true && !$0.choice.isSound ? "Sound, " : "")\(Int(s * 100)) %\(left)" }
        }
    }

    // MARK: the work

    var working: Bool { current != nil }

    private func next() {
        guard current == nil, !resting, let job = gate.next(jobs) else { return }
        current = job.id
        added = []
        Engine.shared.allow(job.id)
        change(job.id) { $0.state = .running; $0.step = ($0.kept ?? 0) > 0 ? "Going on from what arrived" : "Getting ready"; if ($0.kept ?? 0) == 0 { $0.share = 0 } }
        keepGoing()
        Task {
            let result = job.change != nil ? await convert(job) : job.drips ? await read(job) : job.file == true ? await fetch(job) : await perform(job)
            current = nil
            let now = jobs.first { $0.id == job.id }
            // What was put back goes on later with what has arrived.
            var left = false
            if case .failure(let t) = result { left = t.held || now?.state == .waiting || now?.state == .paused || (now?.state == .running && (t.again || t.network)) }
            if !left { try? FileManager.default.removeItem(at: Self.work(job)) }
            speeds[job.id] = nil
            let kept = left ? Self.kept(job) : nil
            change(job.id, keep: false) { $0.kept = kept }
            if let now, now.active {
                switch result {
                case .success(let files):
                    change(job.id, keep: false) { $0.tries = nil; $0.error = "" }
                    let assets = added
                    var detail: String?
                    if let f = files.first { detail = await Self.describe(Self.home.appending(path: f)) }
                    change(job.id) { $0.state = .done; $0.files = files; $0.share = 1; $0.step = note; $0.assets = assets; $0.detail = detail; if let f = files.first { $0.title = (f as NSString).deletingPathExtension } }
                    if job.change != nil { clean(job) }
                    tell("Saved", jobs.first { $0.id == job.id }?.title ?? "")
                case .failure(let e) where now.state == .running:
                    let tries = now.tries ?? 0
                    if e.held {
                        // Dangerous: what arrived stays in the app's own folder, for "Save anyway".
                        change(job.id) { $0.state = .failed; $0.error = e.text; $0.step = "" }
                        tell("Not saved", e.text)
                    } else if e.again { change(job.id) { $0.state = .waiting; $0.step = "" } } else if e.network, !online {
                        // No connection at all: it waits for one, and that costs no try.
                        change(job.id) { $0.state = .waiting; $0.step = ""; $0.error = e.text }
                    } else if e.network, tries < Self.retries.count {
                        // A slow or patchy network: what arrived stays, and it goes on by itself.
                        let at = Date.now.addingTimeInterval(Self.retries[tries])
                        change(job.id) { $0.state = .waiting; $0.step = ""; $0.error = e.text; $0.tries = tries + 1; var p = $0.plan ?? Plan(); p.start = at; $0.plan = p }
                    } else {
                        change(job.id) { $0.state = .failed; $0.error = e.text; $0.step = "" }
                        tell("Could not be saved", e.text)
                    }
                case .failure: break
                }
            }
            next()
            if current == nil { rest() }
        }
    }

    private struct Trouble: Error {
        var text: String
        /// It was interrupted, so it is to be tried again.
        var again = false
        /// It arrived but looks dangerous, so it waits for the person.
        var held = false
        /// The connection failed; what arrived is worth keeping.
        var network: Bool { text == explain("connection") || text == busyText }
    }
    /// Seconds before each new try after a lost connection.
    /// About an hour in all; time without any connection does not count.
    private static let retries: [Double] = [15, 45, 120, 300, 600, 1200, 1800]
    /// Not in Caches, which iOS empties when space runs low: a paused download must stay.
    private static let workRoot = URL.applicationSupportDirectory.appending(path: "work")
    private static func work(_ job: Job) -> URL { workRoot.appending(path: job.id) }

    /// What arrived of a job: for a file what its parts say, for a video its part files.
    private static func kept(_ job: Job) -> Int64? { Fetch.kept(in: work(job)) ?? bytes(in: work(job)) }

    /// Everything in a job's folder: the parts of what is being downloaded.
    nonisolated static func bytes(in folder: URL) -> Int64? {
        let all = FileManager.default.enumerator(at: folder, includingPropertiesForKeys: [.fileSizeKey])?.compactMap { try? ($0 as? URL)?.resourceValues(forKeys: [.fileSizeKey]).fileSize } ?? []
        let n = all.reduce(0, +)
        return n > 0 ? Int64(n) : nil
    }

    /// Earlier versions kept the parts in Caches.
    private static func moveOldWork() {
        let fm = FileManager.default, old = URL.cachesDirectory.appending(path: "work")
        try? fm.createDirectory(at: workRoot, withIntermediateDirectories: true)
        var root = workRoot, values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? root.setResourceValues(values)
        for name in (try? fm.contentsOfDirectory(atPath: old.path(percentEncoded: false))) ?? [] {
            try? fm.moveItem(at: old.appending(path: name), to: workRoot.appending(path: name))
        }
        try? fm.removeItem(at: old)
    }

    /// Parts are kept while their download can go on: waiting, paused, or failed for less
    /// than two weeks. Anything else is left over and goes.
    private func sweep() {
        let keep = Set(jobs.filter { [.waiting, .running, .paused].contains($0.state) }.map(\.id))
        let failed = Set(jobs.filter { $0.state == .failed }.map(\.id)), root = Self.workRoot
        Task.detached(priority: .background) {
            let fm = FileManager.default
            for folder in (try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: [.contentModificationDateKey])) ?? [] {
                let id = folder.lastPathComponent
                if keep.contains(id) { continue }
                let changed = (try? folder.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
                if failed.contains(id), changed.timeIntervalSinceNow > -14 * 86_400 { continue }
                try? fm.removeItem(at: folder)
            }
        }
    }

    private func spec(_ job: Job) -> [String: any Sendable] {
        ["id": job.id, "url": job.url.absoluteString, "kind": job.choice.rawValue, "list": job.list, "items": job.plan?.items ?? "", "skip": job.plan?.skip ?? false, "archive": Self.archive.path(percentEncoded: false), "height": job.height ?? 0, "av1": Self.av1]
    }

    /// Puts each video of a playlist on the list, with its own time.
    private func read(_ job: Job) async -> Result<[String], Trouble> {
        note = ""
        change(job.id, keep: false) { $0.step = "Reading the playlist" }
        let answer = await Engine.shared.call("entries", spec(job))
        guard let all = answer.entries?.filter({ isWeb($0.url) }), let at = jobs.firstIndex(where: { $0.id == job.id }) else { return .failure(Trouble(text: explain(answer.error ?? ""))) }
        guard jobs[at].state == .running else { return .failure(Trouble(text: "", again: true)) }
        if all.isEmpty { note = "Nothing new in this playlist"; return .success([]) }
        let times = (job.plan?.every ?? .none).times(all.count, from: job.plan?.start ?? .now)
        jobs.replaceSubrange(at...at, with: zip(all, times).map { Job(url: $0.url, choice: job.choice, title: $0.title, plan: Plan(start: $1)) })
        save()
        return .success([])
    }

    private func convert(_ job: Job) async -> Result<[String], Trouble> {
        guard let c = job.change else { return .failure(Trouble(text: "")) }
        note = ""
        let work = Self.work(job), id = job.id, kbps = shelf.mp3
        try? FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        let task = Task {
            try await Convert.run(c.edit, c.files.map { Self.inbox.appending(path: $0) }, from: c.from, to: c.to, kbps: kbps, in: work) { share in
                Task { @MainActor in Downloads.shared.progressed(id, share) }
            }
        }
        converting = task
        defer { converting = nil }
        do { return .success([try await keep(try await task.value, title: job.title, photos: c.photos)]) } catch {
            log.error("converting: \(String(describing: error), privacy: .private)")
            // iOS takes the video engine away when another app comes to the front.
            return .failure(Trouble(text: (error as? Convert.Failure)?.localizedDescription ?? "It could not be converted. \(error.localizedDescription)", again: !onScreen || error is CancellationError))
        }
    }

    private func progressed(_ id: String, _ share: Double, _ what: String = "Converting") {
        change(id, keep: false) { if $0.state == .running { $0.share = share; $0.step = "\(what), \(Int(share * 100)) %" } }
    }

    private func perform(_ job: Job) async -> Result<[String], Trouble> {
        if Fetch.named(job.url) { return await instead(job) }
        let first = await performOnce(job)
        // Shared straight from another app: perhaps a file and not a video at all.
        if case .failure(let t) = first, !t.again, t.text == explain("unsupported url"), Fetch.worthAsking(job.url),
           let p = try? await Fetch.probe(Fetch.secured(job.url)), Fetch.isFile(p) { return await instead(job) }
        // Some iPhones cannot write AV1, the only kind YouTube has above 1080p.
        guard case .failure(let t) = first, !t.again, (job.height ?? 0) > 1080, !job.choice.isSound else { return first }
        try? FileManager.default.removeItem(at: Self.work(job))
        var lower = job
        lower.height = 1080
        let second = await performOnce(lower)
        if case .success = second { note = "This iPhone could not save \(job.height ?? 0)p, so it saved 1080p." }
        return second
    }

    /// A link that is a file after all goes to the file downloader.
    private func instead(_ job: Job) async -> Result<[String], Trouble> {
        change(job.id) { $0.file = true }
        return await fetch(jobs.first { $0.id == job.id } ?? job)
    }

    private var speeds: [String: (at: Date, bytes: Int64, rate: Double)] = [:]

    /// A file: downloaded by the app itself, checked, and saved unless it looks dangerous.
    private func fetch(_ job: Job) async -> Result<[String], Trouble> {
        note = ""
        let work = Self.work(job), id = job.id, url = Fetch.secured(job.url)
        var file = Fetch.ready(in: work)
        if file == nil {
            change(id, keep: false) { $0.step = ($0.kept ?? 0) > 0 ? "Going on from what arrived" : "Asking the site" }
            let meter = Fetch.Meter()
            let task = Task<URL, Error> {
                let p = try await Fetch.probe(url)
                if p.page { throw Fetch.Failure(text: "page") }
                await MainActor.run { Downloads.shared.named(id, p) }
                return try await Fetch.run(p, in: work) { got, size in
                    if meter.due() { Task { @MainActor in Downloads.shared.fetched(id, got, size) } }
                }
            }
            converting = task
            defer { converting = nil }
            do { file = try await task.value } catch {
                if error is CancellationError || (error as? URLError)?.code == .cancelled { return .failure(Trouble(text: "", again: true)) }
                return .failure(Trouble(text: Self.say(error)))
            }
        }
        guard let file else { return .failure(Trouble(text: "There was nothing to save.")) }
        change(id, keep: false) { $0.step = "Checking the file"; $0.share = 1 }
        let name = file.lastPathComponent, asked = job.url
        let report = await Task.detached(priority: .userInitiated) { Safety.after(file, name: name, url: asked) }.value
        change(id) { $0.safety = report }
        if report.page { return .failure(Trouble(text: "The site sent a page instead of the file.")) }
        if report.level == .danger, jobs.first(where: { $0.id == id })?.risky != true {
            return .failure(Trouble(text: "Not saved: \(report.reasons.first ?? "it looks dangerous.")", held: true))
        }
        change(id, keep: false) { $0.step = "Saving" }
        do {
            let stem = (Safety.clean(name) as NSString).deletingPathExtension
            return .success([try await keep(file, title: stem.isEmpty ? "download" : stem, photos: false)])
        } catch { return .failure(Trouble(text: error.localizedDescription)) }
    }

    /// The name the site gives, until the file is there.
    private func named(_ id: String, _ p: Fetch.Probe) {
        change(id) { if $0.title.isEmpty || $0.title == $0.url.absoluteString { $0.title = Safety.clean(p.name) } }
    }

    /// "45 %, 3.2 MB/s, 1 min left".
    private func fetched(_ id: String, _ got: Int64, _ size: Int64?) {
        let now = Date.now
        var rate = 0.0
        if let s = speeds[id] {
            let t = now.timeIntervalSince(s.at)
            if t > 0.2 { rate = s.rate == 0 ? Double(got - s.bytes) / t : s.rate * 0.7 + Double(got - s.bytes) / t * 0.3; speeds[id] = (now, got, rate) } else { rate = s.rate }
        } else { speeds[id] = (now, got, 0) }
        change(id, keep: false) {
            guard $0.state == .running else { return }
            let speed = rate > 0 ? ", \(ByteCountFormatter.string(fromByteCount: Int64(rate), countStyle: .file))/s" : ""
            if let size, size > 0 {
                $0.share = Double(got) / Double(size)
                let left = rate > 0 ? Double(size - got) / rate : 0
                let eta = left <= 0 ? "" : left < 60 ? ", \(Int(left)) s left" : left < 3600 ? ", \(Int(left / 60)) min left" : ", \(Int(left / 3600)) h left"
                $0.step = "\(Int($0.share * 100)) %\(speed)\(eta)"
            } else {
                $0.step = "\(ByteCountFormatter.string(fromByteCount: got, countStyle: .file))\(speed)"
            }
        }
    }

    /// In words for people.
    nonisolated private static func say(_ error: Error) -> String {
        if let f = error as? Fetch.Failure { return f.text == "page" ? "The site sent a page instead of the file." : explain(f.text) }
        if let u = error as? URLError, [.notConnectedToInternet, .networkConnectionLost, .timedOut, .cannotConnectToHost, .cannotFindHost, .dnsLookupFailed, .dataNotAllowed].contains(u.code) { return explain("connection") }
        if (error as? URLError)?.code == .appTransportSecurityRequiresSecureConnection { return "This site offers it only without encryption (http), which iPhone apps may not download." }
        return explain(error.localizedDescription)
    }

    private func performOnce(_ job: Job) async -> Result<[String], Trouble> {
        note = ""
        let work = Self.work(job)
        var spec = spec(job)
        spec["dir"] = work.path(percentEncoded: false)
        spec["resume"] = FileManager.default.fileExists(atPath: work.path(percentEncoded: false))
        try? FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        let answer = await Engine.shared.call("download", spec)
        if answer.canceled == true { return .failure(Trouble(text: "", again: true)) }
        if answer.files?.isEmpty == true, (answer.known ?? 0) > 0 { note = "Nothing new in this playlist"; return .success([]) }
        guard let names = answer.files, !names.isEmpty else { return .failure(Trouble(text: explain(answer.error ?? ""))) }
        change(job.id, keep: false) { $0.step = "Finishing"; $0.share = 1 }
        // "Title~ofa~id.f137.mp4" and "Title~ofa~id.f140.m4a" belong together.
        let key = { (n: String) in n.firstRange(of: "~ofa~").map { String(n[..<$0.lowerBound]) + "|" + (n[$0.upperBound...].split(separator: ".").first.map(String.init) ?? "") } ?? n }
        let groups = Dictionary(grouping: names, by: key), covers = Dictionary((answer.covers ?? []).map { (key($0), $0) }) { a, _ in a }, id = job.id, kbps = shelf.mp3
        var saved: [String] = [], trouble = Trouble(text: "There was nothing to save.")
        for (key, parts) in groups.sorted(by: { $0.key < $1.key }) {
            let title = key.split(separator: "|").first.map(String.init) ?? "Video"
            do {
                let about = parts.lazy.compactMap { answer.marks?[$0] }.first
                var made = try await Media.finish(parts.map { work.appending(path: $0) }, sound: job.choice.isSound, stem: work.appending(path: "done-\(UUID().uuidString)"))
                if job.choice == .mp3, made.pathExtension != "mp3" {
                    let tags = MP3.Tags(title: about?.title ?? title, artist: about?.artist ?? "", cover: covers[key].map { work.appending(path: $0) }), m4a = made
                    let task = Task { try await MP3.make(m4a, kbps: kbps, tags: tags) { share in Task { @MainActor in Downloads.shared.progressed(id, share, "Making the MP3") } } }
                    converting = task
                    defer { converting = nil }
                    made = try await task.value
                }
                saved.append(try await keep(made, title: title, photos: shelf.photos))
                if let about { remember(about.mark) }
            } catch is CancellationError {
                return .failure(Trouble(text: "", again: true))
            } catch {
                log.error("finishing: \(error.localizedDescription, privacy: .private)")
                trouble = Trouble(text: error.localizedDescription)
            }
        }
        return saved.isEmpty ? .failure(trouble) : .success(saved)
    }

    /// For "Skip what I already saved". Written only when the file is in its place.
    private func remember(_ mark: String) {
        guard !mark.contains("\n") else { return }
        if let h = try? FileHandle(forWritingTo: Self.archive) {
            defer { try? h.close() }
            _ = try? h.seekToEnd()
            try? h.write(contentsOf: Data((mark + "\n").utf8))
        } else { try? Data((mark + "\n").utf8).write(to: Self.archive) }
    }

    /// Into this app's folder in Files, and wherever else the person wants it.
    private func keep(_ file: URL, title: String, photos: Bool) async throws -> String {
        let name = Self.free(title, file.pathExtension, in: Self.home)
        let target = Self.home.appending(path: name)
        try FileManager.default.moveItem(at: file, to: target)
        if photos, ["mp4", "mov", "gif"].contains(file.pathExtension) {
            let may = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
            if may == .authorized || may == .limited {
                // Photos runs this on a thread of its own, so it must not belong to the main one.
                let made = OSAllocatedUnfairLock<String?>(initialState: nil)
                let add: @Sendable () -> Void = {
                    let r = PHAssetCreationRequest.forAsset()
                    r.addResource(with: target.pathExtension == "gif" ? .photo : .video, fileURL: target, options: nil)
                    let id = r.placeholderForCreatedAsset?.localIdentifier
                    made.withLock { $0 = id }
                }
                do {
                    try await PHPhotoLibrary.shared().performChanges(add)
                    if let id = made.withLock({ $0 }) { added.append(id) }
                } catch { log.error("photos: \(error.localizedDescription, privacy: .public)") }
            }
        }
        if let data = shelf.folder { do { try copy(target, into: data) } catch { log.error("folder: \(error.localizedDescription, privacy: .private)"); note = "Saved in One for All. The folder you chose could not be reached." } }
        return name
    }

    private func copy(_ file: URL, into bookmark: Data) throws {
        var stale = false
        let folder = try URL(resolvingBookmarkData: bookmark, bookmarkDataIsStale: &stale)
        let may = folder.startAccessingSecurityScopedResource()
        defer { if may { folder.stopAccessingSecurityScopedResource() } }
        if stale { shelf.folder = try folder.bookmarkData() }
        try FileManager.default.copyItem(at: file, to: folder.appending(path: Self.free(file.deletingPathExtension().lastPathComponent, file.pathExtension, in: folder)))
    }

    /// "1080p · 85 MB" for a saved file.
    nonisolated private static func describe(_ file: URL) async -> String {
        let bytes = (try? FileManager.default.attributesOfItem(atPath: file.path(percentEncoded: false))[.size] as? Int) ?? 0
        let size = ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
        let kind = file.pathExtension.uppercased()
        guard let track = try? await AVURLAsset(url: file).loadTracks(withMediaType: .video).first,
              let (natural, turn) = try? await track.load(.naturalSize, .preferredTransform) else { return "\(kind) · \(size)" }
        let s = natural.applying(turn)
        return "\(kind) · \(Int(min(abs(s.width), abs(s.height))))p · \(size)"
    }

    /// A name nothing in the folder has yet.
    private static func free(_ title: String, _ kind: String, in folder: URL) -> String {
        let dot = kind.isEmpty ? "" : ".\(kind)"
        var name = "\(title)\(dot)", n = 1
        while FileManager.default.fileExists(atPath: folder.appending(path: name).path(percentEncoded: false)) { n += 1; name = "\(title) (\(n))\(dot)" }
        return name
    }

    // MARK: while the person is in another app

    private func keepGoing() {
        UIApplication.shared.isIdleTimerDisabled = true
        if grace == .invalid { grace = UIApplication.shared.beginBackgroundTask { [weak self] in self?.endGrace() } }
        Task { _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) }
    }
    private func rest() {
        UIApplication.shared.isIdleTimerDisabled = false
        endGrace()
    }
    private func endGrace() {
        if grace != .invalid { UIApplication.shared.endBackgroundTask(grace) }
        grace = .invalid
    }

    private func tell(_ title: String, _ text: String) {
        guard UIApplication.shared.applicationState != .active else { return }
        let c = UNMutableNotificationContent()
        c.title = title
        c.body = text
        c.sound = .default
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: UUID().uuidString, content: c, trigger: nil))
    }

    // MARK: later

    /// Everything that is to start at some time gets an alarm inside the app, a
    /// notification, and a wish to iOS for time in the background.
    private func arrange() {
        let waiting = jobs.filter { $0.state == .waiting && !$0.drips }
        let coming = paused ? [] : waiting.filter { ($0.plan?.start ?? .distantPast) > .now }.sorted { $0.plan!.start! < $1.plan!.start! }
        let key = coming.map { "\($0.id) \($0.plan!.start!)" } + ["\(waiting.count)"]
        guard key != arranged else { return }
        arranged = key
        alarm?.cancel()
        alarm = coming.first.map { job in
            Task {
                try? await Task.sleep(for: .seconds(max(0, job.plan!.start!.timeIntervalSinceNow) + 0.5))
                guard !Task.isCancelled else { return }
                next()
                arrange()
            }
        }
        wish(waiting.isEmpty || paused ? nil : coming.count < waiting.count ? .now : coming.first?.plan?.start)
        // iOS keeps 64 of them.
        let soon = coming.prefix(40).map { (id: "later-\($0.id)", title: $0.title.isEmpty ? $0.url.host() ?? "" : $0.title, at: $0.plan!.start!) }
        Task { await remind(soon) }
    }

    private func remind(_ soon: [(id: String, title: String, at: Date)]) async {
        let center = UNUserNotificationCenter.current()
        if !soon.isEmpty { _ = try? await center.requestAuthorization(options: [.alert, .sound]) }
        let old = await center.pendingNotificationRequests().map(\.identifier).filter { $0.hasPrefix("later-") }
        center.removePendingNotificationRequests(withIdentifiers: old.filter { o in !soon.contains { $0.id == o } })
        let shown = await center.deliveredNotifications().map(\.request.identifier).filter { $0.hasPrefix("later-") }
        center.removeDeliveredNotifications(withIdentifiers: shown.filter { o in !soon.contains { $0.id == o } })
        for s in soon {
            let c = UNMutableNotificationContent()
            c.title = "Ready to download"
            c.body = s.title
            c.sound = .default
            let when = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute, .second], from: s.at)
            try? await center.add(UNNotificationRequest(identifier: s.id, content: c, trigger: UNCalendarNotificationTrigger(dateMatching: when, repeats: false)))
        }
    }

    private func wish(_ at: Date?) {
        guard let at else { return BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: Self.later) }
        let r = BGProcessingTaskRequest(identifier: Self.later)
        r.requiresNetworkConnectivity = true
        r.earliestBeginDate = at
        do { try BGTaskScheduler.shared.submit(r) } catch { log.info("no time in the background: \(error.localizedDescription, privacy: .public)") }
    }

    /// iOS gave the app time in the background. Returns when nothing is due any more.
    func workThrough() async {
        catchUp(visible: onScreen)
        while working, !Task.isCancelled { try? await Task.sleep(for: .seconds(1)) }
        if Task.isCancelled, !onScreen {
            resting = true
            putBack()
        }
        arranged = ["-"]
        arrange()
    }

    /// Sites change every week, so once a day a newer engine is looked for.
    private func refresh() async {
        let last = UserDefaults.standard.double(forKey: "checked")
        guard Date.now.timeIntervalSince1970 - last > 86_400 else { return }
        let a = await Engine.shared.call("refresh", ["dir": Engine.home.path(percentEncoded: false)])
        if a.error == nil { UserDefaults.standard.set(Date.now.timeIntervalSince1970, forKey: "checked") } else { log.info("no update: \(a.error ?? "", privacy: .public)") }
    }
}
