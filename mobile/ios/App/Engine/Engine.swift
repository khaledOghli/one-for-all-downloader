import Foundation
import JavaScriptCore
import os

nonisolated let log = Logger(subsystem: "dev.oneforall.app", category: "engine")

/// The download engine: Python, on one thread of its own.
nonisolated final class Engine: Sendable {
    static let shared = Engine()

    struct Report: Decodable, Sendable {
        var id: String
        var title: String?
        var share: Double?
        var eta: Double?
        var sound: Bool?
        var step: String?
    }
    struct Answer: Decodable, Sendable {
        var title: String?
        var files: [String]?
        var error: String?
        var trace: String?
        var canceled: Bool?
        var version: String?
        var known: Int?
        /// File names and what the engine calls what is in them.
        var marks: [String: Mark]?
        var covers: [String]?
        var entries: [Entry]?
        var look: Look?
        struct Mark: Decodable, Sendable { var mark: String; var title: String; var artist: String }
        struct Entry: Decodable, Sendable, Identifiable, Hashable {
            var url: URL
            var title: String
            var duration: Double?
            var thumbnail: URL?
            var saved: Bool?
            var id: URL { url }
        }
        /// What a link holds, before anything is saved.
        struct Look: Decodable, Sendable {
            var title: String
            var list: Bool
            var thumbnail: URL?
            var duration: Double?
            var uploader: String?
            var qualities: [Quality]?
            /// Bytes of the sound alone.
            var audio: Int?
            var saved: Bool?
            var entries: [Entry]?
        }
        struct Quality: Decodable, Sendable, Hashable, Identifiable {
            var height: Int
            var fps: Int
            var size: Int?
            /// The site told the size; otherwise it is worked out from the bitrate.
            var exact: Bool?
            var codec: String
            var id: Int { height }
        }
    }

    static let home = URL.applicationSupportDirectory.appending(path: "engine")
    let reports: AsyncStream<Report>
    private let sink: AsyncStream<Report>.Continuation
    private let canceledIDs = OSAllocatedUnfairLock<Set<String>>(initialState: [])
    private let work: AsyncStream<@Sendable () -> Void>.Continuation
    private let failure = OSAllocatedUnfairLock<String?>(initialState: nil)

    private init() {
        (reports, sink) = AsyncStream.makeStream()
        let (jobs, work) = AsyncStream.makeStream(of: (@Sendable () -> Void).self)
        self.work = work
        let queue = Queue()
        Task.detached { for await j in jobs { queue.put(j) } }
        let thread = Thread { queue.run() }
        // Reading YouTube's player is deeply recursive.
        thread.stackSize = 64 << 20
        thread.name = "engine"
        thread.qualityOfService = .userInitiated
        thread.start()
        work.yield { [weak self] in self?.start() }
    }

    /// A queue whose items all run on the same thread, as Python needs it.
    private final class Queue: @unchecked Sendable {
        private let lock = NSCondition()
        private var items: [@Sendable () -> Void] = []
        func put(_ j: @escaping @Sendable () -> Void) { lock.withLock { items.append(j); lock.signal() } }
        func run() {
            while true {
                lock.lock()
                while items.isEmpty { lock.wait() }
                let j = items.removeFirst()
                lock.unlock()
                autoreleasepool { j() }
            }
        }
    }

    private func start() {
        let fm = FileManager.default
        try? fm.createDirectory(at: Self.home, withIntermediateDirectories: true)
        let cache = URL.cachesDirectory.appending(path: "python")
        setenv("OFA_DATA", Self.home.path(percentEncoded: false), 1)
        setenv("TMPDIR", URL.temporaryDirectory.path(percentEncoded: false), 1)
        let bundle = Bundle.main.bundleURL
        var paths = [bundle.appending(path: "python-app")]
        if let newer = try? String(contentsOf: Self.home.appending(path: "current"), encoding: .utf8).trimmingCharacters(in: .whitespacesAndNewlines) {
            let folder = Self.home.appending(path: newer)
            if fm.fileExists(atPath: folder.appending(path: "yt_dlp").path(percentEncoded: false)) { paths.append(folder) }
        }
        paths.append(bundle.appending(path: "app_packages"))
        let host = OFAHost(
            emit: { text in Engine.shared.received(String(cString: text!)) },
            javascript: { code in strdup(Engine.run(javascript: String(cString: code!))) },
            canceled: { id in Engine.shared.isCanceled(String(cString: id!)) })
        let list = paths.map { $0.path(percentEncoded: false) }.joined(separator: "\n")
        if let why = ofa_start(host, bundle.appending(path: "python").path(percentEncoded: false), list, cache.path(percentEncoded: false)) {
            let text = String(cString: why)
            log.error("Python did not start: \(text, privacy: .public)")
            failure.withLock { $0 = text }
        }
    }

    private func received(_ json: String) {
        if let r = try? JSONDecoder().decode(Report.self, from: Data(json.utf8)) { sink.yield(r) }
    }

    func cancel(_ id: String) { _ = canceledIDs.withLock { $0.insert(id) } }
    func allow(_ id: String) { _ = canceledIDs.withLock { $0.remove(id) } }
    private func isCanceled(_ id: String) -> Bool { canceledIDs.withLock { $0.contains(id) } }

    func call(_ name: String, _ spec: [String: any Sendable]) async -> Answer {
        let json = (try? JSONSerialization.data(withJSONObject: spec)).map { String(decoding: $0, as: UTF8.self) } ?? "{}"
        return await withCheckedContinuation { c in
            work.yield {
                if let why = self.failure.withLock({ $0 }) { return c.resume(returning: Answer(error: "The engine could not start (\(why))")) }
                guard let out = ofa_call(name, json) else { return c.resume(returning: Answer(error: "The engine did not answer")) }
                defer { free(out) }
                let answer = (try? JSONDecoder().decode(Answer.self, from: Data(String(cString: out).utf8))) ?? Answer(error: "The engine gave an answer that makes no sense")
                if let t = answer.trace { log.error("\(t, privacy: .private)") }
                c.resume(returning: answer)
            }
        }
    }

    /// Runs the player code YouTube asks for and returns what it printed.
    static func run(javascript code: String) -> String {
        let started = ContinuousClock.now
        var printed: [String] = []
        var error: String?
        let context = JSContext()!
        context.exceptionHandler = { _, e in error = e?.toString() ?? "unknown" }
        let say: @convention(block) (JSValue) -> Void = { printed.append($0.toString()) }
        context.evaluateScript("var console = {}; var globalThis = this;")
        context.objectForKeyedSubscript("console")?.setObject(say, forKeyedSubscript: "log" as NSString)
        context.evaluateScript("console.error = console.warn = console.info = function () {};")
        context.evaluateScript(code)
        log.info("player code took \(started.duration(to: .now).description, privacy: .public)")
        let out: [String: Any] = error.map { ["error": $0] } ?? ["text": printed.joined(separator: "\n")]
        return (try? JSONSerialization.data(withJSONObject: out)).map { String(decoding: $0, as: UTF8.self) } ?? "{\"error\":\"unreadable\"}"
    }
}
