import Foundation

/// Files that are not videos: zip, rar, games, installers, documents. The app downloads
/// them itself, with up to six connections at once, and goes on after a pause, a lost
/// connection or the app being closed, from what had arrived.
nonisolated enum Fetch {
    /// What the site says about a link, before anything is downloaded.
    struct Probe: Codable, Equatable, Sendable {
        /// Where it ends up after being sent on.
        var url: URL
        var name: String
        var size: Int64?
        var mime: String?
        /// Whether the site gives parts of it, which is what lets it go on and go faster.
        var ranges = false
        /// ETag or Last-Modified, to notice the file changing on the site.
        var validator: String?
        /// A web page, not a file.
        var page: Bool { mime.map { $0.hasPrefix("text/html") || $0.hasPrefix("application/xhtml") } ?? false }
    }

    struct Failure: Error, LocalizedError {
        var text: String
        var errorDescription: String? { text }
    }

    // MARK: is it a file?

    /// What these end with is a file of its own, whatever the site calls it.
    static let kinds: Set<String> = Safety.programs.union(Safety.macros).union(Safety.archives).union([
        "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "csv", "epub", "mobi", "azw3", "torrent",
        "ttf", "otf", "woff", "woff2", "psd", "ai", "sketch", "fig", "blend", "obj", "fbx", "stl", "ipsw", "obb", "pak", "wad",
        "rom", "nes", "gba", "nds", "3ds", "cia", "nsp", "xci", "cso", "chd", "jpg", "jpeg", "png", "gif", "webp", "heic", "bmp",
        "tif", "tiff", "svg", "raw", "dng",
    ])
    /// Sites whose links are videos or pages for the engine; asking them first only costs time.
    static let videoSites = ["youtube.com", "youtu.be", "tiktok.com", "instagram.com", "x.com", "twitter.com", "facebook.com", "fb.watch", "vimeo.com", "soundcloud.com", "dailymotion.com", "twitch.tv", "reddit.com", "bilibili.com", "threads.net"]

    static func worthAsking(_ url: URL) -> Bool {
        let host = url.host()?.lowercased() ?? ""
        return !videoSites.contains { host == $0 || host.hasSuffix("." + $0) }
    }

    /// Whether the name of the link alone says it is a file.
    static func named(_ url: URL) -> Bool { kinds.contains(url.pathExtension.lowercased()) }

    /// A file for this downloader, not a page or a video for the engine.
    static func isFile(_ p: Probe) -> Bool {
        if p.page { return false }
        let mime = p.mime?.lowercased() ?? "", e = Safety.ext(p.name)
        if mime.contains("mpegurl") || mime.contains("dash+xml") || ["m3u8", "mpd"].contains(e) { return false }
        if kinds.contains(e) { return true }
        if mime.hasPrefix("video/") || mime.hasPrefix("audio/") { return false }
        return mime.hasPrefix("application/") || mime.hasPrefix("image/") || mime.hasPrefix("font/") || mime.hasPrefix("model/")
    }

    // MARK: asking the site

    static let session: URLSession = {
        let c = URLSessionConfiguration.default
        c.httpMaximumConnectionsPerHost = 8
        c.timeoutIntervalForRequest = 30
        c.requestCachePolicy = .reloadIgnoringLocalCacheData
        c.urlCache = nil
        c.httpAdditionalHeaders = ["User-Agent": "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1"]
        return URLSession(configuration: c)
    }()

    static func probe(_ url: URL) async throws -> Probe {
        var r = URLRequest(url: url, timeoutInterval: 8)
        r.httpMethod = "HEAD"
        if let (_, res) = try? await session.data(for: r), let h = res as? HTTPURLResponse, h.statusCode < 400 {
            var p = read(h, asked: url)
            // Whether parts work is only sure when one is asked for.
            if p.page == false, let q = try? await part(url) { p.ranges = q.ranges; p.size = q.size ?? p.size; p.validator = p.validator ?? q.validator }
            return p
        }
        return try await part(url)
    }

    /// Asks for the first byte only.
    private static func part(_ url: URL) async throws -> Probe {
        var r = URLRequest(url: url, timeoutInterval: 8)
        r.setValue("bytes=0-0", forHTTPHeaderField: "Range")
        let (body, res) = try await session.bytes(for: r)
        body.task.cancel()
        guard let h = res as? HTTPURLResponse else { throw Failure(text: "No answer from the site") }
        guard h.statusCode < 400 else { throw Failure(text: "HTTP Error \(h.statusCode)") }
        var p = read(h, asked: url)
        if h.statusCode == 206 {
            p.ranges = true
            p.size = total(h.value(forHTTPHeaderField: "Content-Range"))
        }
        return p
    }

    private static func read(_ h: HTTPURLResponse, asked: URL) -> Probe {
        let final = h.url ?? asked
        let size = h.statusCode == 200 ? (h.value(forHTTPHeaderField: "Content-Length").flatMap { Int64($0) }).flatMap { $0 > 0 ? $0 : nil } : nil
        let mime = h.value(forHTTPHeaderField: "Content-Type")?.split(separator: ";").first.map { $0.trimmingCharacters(in: .whitespaces).lowercased() }
        return Probe(url: final, name: name(h.value(forHTTPHeaderField: "Content-Disposition"), url: final), size: size, mime: mime,
                     ranges: h.value(forHTTPHeaderField: "Accept-Ranges")?.lowercased() == "bytes", validator: validator(h))
    }

    /// A strong ETag, else Last-Modified. A weak ETag cannot promise the same bytes.
    static func validator(_ h: HTTPURLResponse) -> String? {
        if let e = h.value(forHTTPHeaderField: "ETag"), !e.hasPrefix("W/") { return e }
        return h.value(forHTTPHeaderField: "Last-Modified")
    }

    /// "bytes 0-0/12345" is 12345.
    static func total(_ range: String?) -> Int64? {
        guard let range, let slash = range.lastIndex(of: "/") else { return nil }
        return Int64(range[range.index(after: slash)...].trimmingCharacters(in: .whitespaces))
    }

    /// The name the site gives it, else the last part of the link.
    static func name(_ disposition: String?, url: URL) -> String {
        var found: String?
        if let d = disposition {
            if let m = d.firstMatch(of: /(?i)filename\*\s*=\s*[^']*'[^']*'([^;]+)/) { found = String(m.1).removingPercentEncoding }
            else if let m = d.firstMatch(of: /(?i)filename\s*=\s*"([^"]+)"/) { found = String(m.1) }
            else if let m = d.firstMatch(of: /(?i)filename\s*=\s*([^;]+)/) { found = String(m.1).trimmingCharacters(in: .whitespaces) }
        }
        let last = url.lastPathComponent.removingPercentEncoding ?? url.lastPathComponent
        let raw = found ?? (last == "/" || last.isEmpty ? (url.host() ?? "download") : last)
        // Folders, and what Files does not allow, go; what Safety must see stays.
        let safe = String(String.UnicodeScalarView(raw.unicodeScalars.filter { $0.value >= 32 && !"/\\:".unicodeScalars.contains($0) })).trimmingCharacters(in: .whitespaces)
        let tidy = safe.drop { $0 == "." }
        return tidy.isEmpty ? "download" : String(tidy.prefix(200))
    }

    // MARK: downloading

    /// What arrived so far, kept next to the file so it can go on.
    struct State: Codable, Equatable {
        struct Part: Codable, Equatable {
            var from: Int64
            /// The last byte; -1 when the size is not known.
            var to: Int64
            var done: Int64 = 0
            var left: Int64? { to < 0 ? nil : to - from + 1 - done }
        }
        var size: Int64?
        var validator: String?
        var parts: [Part]
        var arrived: Int64 { parts.reduce(0) { $0 + $1.done } }

        /// The same file as before, so what arrived of it still fits.
        func fits(_ p: Probe) -> Bool { p.ranges && size != nil && size == p.size && validator == p.validator }
    }

    /// Up to six equal parts of at least 4 MB; one part when the site does not give parts.
    static func plan(size: Int64?, ranges: Bool, most: Int = 6) -> [State.Part] {
        guard let size, size > 0 else { return [State.Part(from: 0, to: -1)] }
        guard ranges, size >= 4 << 20 else { return [State.Part(from: 0, to: size - 1)] }
        let n = Int64(min(most, max(1, Int(size / (4 << 20)))))
        let each = size / n
        return (0..<n).map { i in State.Part(from: i * each, to: i == n - 1 ? size - 1 : (i + 1) * each - 1) }
    }

    /// The file that arrived whole, waiting to be checked and saved.
    static func ready(in dir: URL) -> URL? {
        let folder = dir.appending(path: "ready")
        return (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil))?.first
    }

    /// Bytes that arrived, for the list.
    static func kept(in dir: URL) -> Int64? {
        if let f = ready(in: dir) { return (try? f.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init) }
        guard let data = try? Data(contentsOf: dir.appending(path: ".state.json")), let s = try? JSONDecoder().decode(State.self, from: data) else { return nil }
        return s.arrived > 0 ? s.arrived : nil
    }

    /// Downloads into `dir` and returns the whole file, in `dir/ready`. `report` gets the bytes so far and the size.
    static func run(_ p: Probe, in dir: URL, report: @escaping @Sendable (Int64, Int64?) -> Void) async throws -> URL {
        let fm = FileManager.default
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let statePath = dir.appending(path: ".state.json"), part = dir.appending(path: "file.part")
        for round in 0..<2 {
            var state = (try? Data(contentsOf: statePath)).flatMap { try? JSONDecoder().decode(State.self, from: $0) }
            if state.map({ !$0.fits(p) }) ?? true || !fm.fileExists(atPath: part.path(percentEncoded: false)) || round > 0 {
                try? fm.removeItem(at: part)
                state = State(size: p.size, validator: p.validator, parts: plan(size: p.size, ranges: p.ranges))
            }
            guard var s = state else { break }
            if !fm.fileExists(atPath: part.path(percentEncoded: false)) { fm.createFile(atPath: part.path(percentEncoded: false), contents: nil) }
            try JSONEncoder().encode(s).write(to: statePath, options: .atomic)
            let tally = Tally(s, path: statePath, report: report)
            report(s.arrived, s.size)
            do {
                try await withThrowingTaskGroup(of: Void.self) { group in
                    for (i, piece) in s.parts.enumerated() where piece.left.map({ $0 > 0 }) ?? true {
                        group.addTask { try await load(p, piece: piece, index: i, into: part, tally: tally) }
                    }
                    try await group.waitForAll()
                }
            } catch is Changed {
                // The file on the site is not the one that was half downloaded: from the start.
                continue
            } catch {
                tally.keep()
                throw error
            }
            s = tally.now
            if let size = s.size, s.arrived != size { tally.keep(); throw Failure(text: "Connection lost before the end") }
            let ready = dir.appending(path: "ready")
            try? fm.removeItem(at: ready)
            try fm.createDirectory(at: ready, withIntermediateDirectories: true)
            let target = ready.appending(path: p.name)
            try fm.moveItem(at: part, to: target)
            try? fm.removeItem(at: statePath)
            return target
        }
        throw Failure(text: "The file kept changing on the site")
    }

    private struct Changed: Error {}

    /// One part, written where it belongs in the file as it arrives.
    private static func load(_ p: Probe, piece: State.Part, index: Int, into file: URL, tally: Tally) async throws {
        let start = piece.from + piece.done
        var r = URLRequest(url: p.url, timeoutInterval: 30)
        if piece.to >= 0, p.ranges {
            r.setValue("bytes=\(start)-\(piece.to)", forHTTPHeaderField: "Range")
            if let v = p.validator { r.setValue(v, forHTTPHeaderField: "If-Range") }
        }
        let handle = try FileHandle(forWritingTo: file)
        defer { try? handle.close() }
        let writer = Writer(handle: handle, at: start, index: index, tally: tally, resumed: start > 0)
        let task = session.dataTask(with: r)
        task.delegate = writer
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
                writer.done = c
                task.resume()
            }
        } onCancel: { task.cancel() }
    }

    /// Takes what arrives for one part and writes it in place.
    private final class Writer: NSObject, URLSessionDataDelegate, @unchecked Sendable {
        let handle: FileHandle
        var at: Int64
        let index: Int
        let tally: Tally
        let resumed: Bool
        var done: CheckedContinuation<Void, Error>?
        private var buffer = Data()
        private var trouble: Error?

        init(handle: FileHandle, at: Int64, index: Int, tally: Tally, resumed: Bool) {
            self.handle = handle; self.at = at; self.index = index; self.tally = tally; self.resumed = resumed
        }

        func urlSession(_ s: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse) async -> URLSession.ResponseDisposition {
            guard let h = response as? HTTPURLResponse else { return .allow }
            if h.statusCode >= 400 { trouble = Failure(text: "HTTP Error \(h.statusCode)"); return .cancel }
            // A whole file when a part was asked for: it changed, or parts stopped working.
            if h.statusCode == 200, resumed || dataTask.originalRequest?.value(forHTTPHeaderField: "Range")?.hasPrefix("bytes=0-") == true && tally.parts > 1 {
                trouble = Changed(); return .cancel
            }
            return .allow
        }

        func urlSession(_ s: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
            buffer.append(data)
            if buffer.count >= 256 << 10 { flush() }
        }

        func urlSession(_ s: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
            flush()
            let c = done
            done = nil
            if let trouble { c?.resume(throwing: trouble) } else if let e = error as? URLError {
                c?.resume(throwing: e.code == .cancelled ? CancellationError() : Failure(text: e.code == .notConnectedToInternet || e.code == .networkConnectionLost || e.code == .timedOut || e.code == .cannotConnectToHost || e.code == .cannotFindHost || e.code == .dnsLookupFailed || e.code == .dataNotAllowed ? "connection lost" : e.localizedDescription))
            } else if let error { c?.resume(throwing: error) } else { c?.resume() }
        }

        private func flush() {
            guard !buffer.isEmpty, trouble == nil else { return }
            do {
                try handle.seek(toOffset: UInt64(at))
                try handle.write(contentsOf: buffer)
                at += Int64(buffer.count)
                tally.add(index, Int64(buffer.count))
            } catch { trouble = Failure(text: "no space left: \(error.localizedDescription)") }
            buffer.removeAll(keepingCapacity: true)
        }
    }

    /// The parts of one download, written down about once a second.
    private final class Tally: @unchecked Sendable {
        private let lock = NSLock()
        private var state: State
        private let path: URL
        private let report: @Sendable (Int64, Int64?) -> Void
        private var saved = Date.distantPast
        let parts: Int

        init(_ s: State, path: URL, report: @escaping @Sendable (Int64, Int64?) -> Void) { state = s; self.path = path; self.report = report; parts = s.parts.count }

        var now: State { lock.withLock { state } }

        func add(_ i: Int, _ n: Int64) {
            let (s, write) = lock.withLock { () -> (State, Bool) in
                state.parts[i].done += n
                let w = saved.timeIntervalSinceNow < -1
                if w { saved = .now }
                return (state, w)
            }
            report(s.arrived, s.size)
            if write { try? JSONEncoder().encode(s).write(to: path, options: .atomic) }
        }

        func keep() { try? JSONEncoder().encode(now).write(to: path, options: .atomic) }
    }
}

nonisolated extension Fetch {
    /// Plain http only where iOS allows it, at home. Elsewhere the same link with https.
    static func secured(_ url: URL) -> URL {
        guard url.scheme?.lowercased() == "http", let host = url.host()?.lowercased(), !local(host), var c = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return url }
        c.scheme = "https"
        if c.port == 80 { c.port = nil }
        return c.url ?? url
    }

    static func local(_ host: String) -> Bool {
        host == "localhost" || host.hasSuffix(".local") || host == "::1" || host.hasPrefix("127.") || host.hasPrefix("10.") || host.hasPrefix("192.168.")
            || host.firstMatch(of: /^172\.(1[6-9]|2\d|3[01])\./) != nil
    }

    /// At most a few times a second, for the progress shown.
    final class Meter: @unchecked Sendable {
        private let lock = NSLock()
        private var last = Date.distantPast
        func due() -> Bool {
            lock.withLock {
                guard last.timeIntervalSinceNow < -0.25 else { return false }
                last = .now
                return true
            }
        }
    }
}
