import Foundation

nonisolated enum Choice: String, CaseIterable, Identifiable, Codable, Sendable {
    case best, p720, p480, m4a, mp3
    var id: Self { self }
    var name: String {
        switch self {
        case .best: "Best"
        case .p720: "720p"
        case .p480: "480p"
        case .m4a: "M4A"
        case .mp3: "MP3"
        }
    }
    var note: String {
        switch self {
        case .best: "up to 1080p"
        case .p720: "smaller"
        case .p480: "smallest"
        case .m4a, .mp3: "only sound"
        }
    }
    var isSound: Bool { self == .m4a || self == .mp3 }
}

/// A link handed over by the share button.
nonisolated struct Pending: Codable, Equatable, Sendable {
    var url: URL
    var title: String
    var choice: Choice
    var list = false
    var plan: Plan?
    /// A height the person picked from what the video really has.
    var height: Int?
    var thumb: URL?
    /// Show every quality in the app instead of starting at once.
    var ask: Bool?
    /// A file such as a zip or an installer, not a video.
    var file: Bool?
}

/// What the app and its share button have in common.
nonisolated struct Shelf {
    private let defaults: UserDefaults
    init(_ defaults: UserDefaults = UserDefaults(suiteName: Shelf.group) ?? .standard) { self.defaults = defaults }

    /// The folder the app and its share button share. The app is installed from the website
    /// with a tool that signs it for the person's own Apple Account; such tools rename the
    /// group and write the new name into the app's Info.plist.
    static let group: String = {
        let here = Bundle.main
        let app = here.bundleURL.pathExtension == "appex" ? Bundle(url: here.bundleURL.deletingLastPathComponent().deletingLastPathComponent()) : nil
        for bundle in [here, app].compactMap(\.self) {
            if let renamed = (bundle.object(forInfoDictionaryKey: "ALTAppGroups") as? [String])?.first { return renamed }
        }
        return "group.dev.oneforall.app"
    }()

    var pending: [Pending] {
        get { read("pending") ?? [] }
        nonmutating set { write("pending", newValue) }
    }
    var usual: Choice {
        get { read("usual") ?? .best }
        nonmutating set { write("usual", newValue) }
    }
    /// Sharing a link starts it in the usual quality, without the choices.
    var direct: Bool {
        get { read("direct") ?? false }
        nonmutating set { write("direct", newValue) }
    }
    var photos: Bool {
        get { read("photos") ?? true }
        nonmutating set { write("photos", newValue) }
    }
    var wifi: Bool {
        get { read("wifi") ?? false }
        nonmutating set { write("wifi", newValue) }
    }
    /// Kilobits a second for MP3. 0 lets them vary.
    var mp3: Int {
        get { read("mp3") ?? 0 }
        nonmutating set { write("mp3", newValue) }
    }
    var paused: Bool {
        get { read("paused") ?? false }
        nonmutating set { write("paused", newValue) }
    }
    /// The copied thing the person was last asked about.
    var offered: Int {
        get { read("offered") ?? -1 }
        nonmutating set { write("offered", newValue) }
    }
    /// Names of videos the share button put into `inbox`, for the converter.
    var films: [String] {
        get { read("films") ?? [] }
        nonmutating set { write("films", newValue) }
    }
    static var inbox: URL? { FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?.appending(path: "inbox") }
    /// A folder the person chose in Files.
    var folder: Data? {
        get { read("folder") }
        nonmutating set { write("folder", newValue) }
    }

    private func read<T: Decodable>(_ key: String) -> T? { defaults.data(forKey: key).flatMap { try? JSONDecoder().decode(T.self, from: $0) } }
    private func write(_ key: String, _ value: (some Encodable)?) {
        if let value, let data = try? JSONEncoder().encode(value) { defaults.set(data, forKey: key) } else { defaults.removeObject(forKey: key) }
    }
}

/// "Download with One for All" has no folder shared with the app: the link rides along in
/// the link that opens the app, oneforall://now?link=…
nonisolated enum Handover {
    static func url(for link: URL, title: String) -> URL? {
        var c = URLComponents()
        c.scheme = "oneforall"
        c.host = "now"
        c.queryItems = [URLQueryItem(name: "link", value: link.absoluteString), URLQueryItem(name: "title", value: String(title.prefix(200)))]
        return c.url
    }

    static func read(_ url: URL) -> (link: URL, title: String)? {
        guard url.scheme?.lowercased() == "oneforall", url.host() == "now", let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems,
              let link = items.first(where: { $0.name == "link" })?.value.flatMap(URL.init(string:)), isWeb(link) else { return nil }
        return (link, String((items.first { $0.name == "title" }?.value ?? "").prefix(200)))
    }
}

/// Links come from other apps, so only those of the web are taken.
nonisolated func isWeb(_ url: URL) -> Bool { ["http", "https"].contains(url.scheme?.lowercased() ?? "") && url.host()?.isEmpty == false }

/// Text people share holds a link somewhere in it, often after a title.
nonisolated func link(in text: String) -> URL? {
    guard let m = text.firstMatch(of: /https?:\/\/[^\s<>"']+/) else { return nil }
    return URL(string: String(m.output).trimmingCharacters(in: CharacterSet(charactersIn: ".,)]!;")))
}

nonisolated func mayBeList(_ url: URL) -> Bool { ["list=", "/playlist", "/sets/", "/album"].contains { url.absoluteString.contains($0) } }

/// A page that is a playlist and nothing else. Elsewhere a video comes with one.
nonisolated func isList(_ url: URL) -> Bool { mayBeList(url) && !url.absoluteString.contains("/watch") && !url.absoluteString.contains("youtu.be/") }

/// The last line of the engine's report, in words for people.
/// A site that asks to slow down (429) or is down for a moment (503): waited for, not given up on.
nonisolated let busyText = "The site is busy right now. It tries again by itself."

nonisolated func explain(_ raw: String) -> String {
    let line = raw.split(separator: "\n").last { $0.contains("ERROR") }.map(String.init) ?? raw
    let t = (line.components(separatedBy: "please report this").first ?? line).lowercased()
    func has(_ words: String...) -> Bool { words.contains { t.contains($0) } }
    if has("drm") { return "The site encrypts this one, so it cannot be saved." }
    if has("not a bot", "captcha", "ip address is blocked") { return "The site is blocking downloads right now. Try again later." }
    if has("private", "log in", "login", "sign in", "logged", "cookies") { return "The site only shows this after signing in." }
    if has("country", "geo") { return "It is not available in your country." }
    if has("unsupported url", "no video") { return "No video was found at that link." }
    if has("requested format") { return "The site offers nothing this iPhone can play." }
    if has("site is busy", "429", "too many requests", "503") { return busyText }
    if has("unavailable", "removed", "404", "not exist") { return "It is no longer there." }
    if has("resolve", "network", "timed out", "connection", "nodename", "errno 8", "getaddrinfo", "name resolution", "unreachable", "unable to download webpage", "read operation timed out", "incomplete read") { return "The connection was lost. Try again." }
    if has("no space") { return "There is no space left on this iPhone." }
    // What goes on inside the app is not for people to sort out.
    if has("engine", "python", "yt-dlp", "yt_dlp", "traceback") { return "Something inside the app went wrong. Try again, or close and open the app." }
    let short = line.replacing(/^.*ERROR:\s*/, with: "").replacing(/^\[[^\]]+\]\s*\S+:\s*/, with: "").components(separatedBy: "; please report").first ?? ""
    return short.isEmpty ? "It did not work. Try again." : String(short.prefix(160))
}
