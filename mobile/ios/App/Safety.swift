import CryptoKit
import Foundation

/// Whether a downloaded file looks harmless, by the rules in docs/SAFETY.md. Everything is
/// looked at on this iPhone; nothing is sent anywhere.
nonisolated enum Safety {
    enum Level: Int, Codable, Comparable, Sendable {
        case safe, careful, danger
        static func < (a: Level, b: Level) -> Bool { a.rawValue < b.rawValue }
        var name: String {
            switch self {
            case .safe: "Looks safe"
            case .careful: "Be careful"
            case .danger: "Dangerous"
            }
        }
    }

    struct Report: Codable, Equatable, Sendable {
        var level = Level.safe
        /// Why, in words for people; the worst first.
        var reasons: [String] = []
        /// Notes that change nothing, such as what could not be looked at.
        var notes: [String] = []
        /// "ZIP", "Windows program", from the content when it is known.
        var kind = ""
        var sha256: String?
        /// A web page came instead of the file.
        var page = false

        mutating func add(_ l: Level, _ why: String) {
            // A reason worse than all before it goes first, so the first one is always the worst.
            if !reasons.contains(why) { if l > level { reasons.insert(why, at: 0) } else { reasons.append(why) } }
            level = max(level, l)
        }
        /// "Be careful: holds programs (setup.exe)", or "Looks safe".
        var short: String {
            guard level != .safe, let first = reasons.first else { return level.name }
            return "\(level.name): \(first.prefix(1).lowercased() + first.dropFirst())".replacing(/\.$/, with: "")
        }
        /// The VirusTotal page for this fingerprint. Opened only when the person asks.
        var lookUp: URL? { sha256.flatMap { URL(string: "https://www.virustotal.com/gui/file/\($0)") } }
    }

    // MARK: kinds of names

    static let programs: Set<String> = ["exe", "msi", "msix", "appx", "bat", "cmd", "com", "scr", "pif", "cpl", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta", "ps1", "psm1", "reg", "lnk", "jar", "dll", "sys", "dmg", "pkg", "mpkg", "app", "command", "sh", "run", "apk", "xapk", "apks", "aab", "ipa", "deb", "rpm", "appimage", "iso", "img", "vhd", "vhdx"]
    static let macros: Set<String> = ["docm", "xlsm", "pptm", "dotm", "xltm"]
    static let archives: Set<String> = ["zip", "rar", "7z", "tar", "gz", "tgz", "bz2", "xz", "zst", "cab"]
    /// Names that promise something harmless to look at or listen to.
    static let harmless: Set<String> = ["jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "tif", "tiff", "svg", "mp4", "mov", "m4v", "mkv", "webm", "avi", "wmv", "flv", "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "wma", "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "rtf", "txt", "csv", "epub"]
    /// Of those, the ones that can never start with "#!" by right.
    static let binary: Set<String> = harmless.subtracting(["txt", "csv", "svg", "rtf"]).union(archives)
    /// Characters that turn text around or hide it, so "photo\u{202E}gpj.exe" shows as "photoexe.jpg".
    static let hiding: Set<Unicode.Scalar> = Set((0x202A...0x202E).compactMap(Unicode.Scalar.init) + (0x2066...0x2069).compactMap(Unicode.Scalar.init) + [Unicode.Scalar(0x200E)!, Unicode.Scalar(0x200F)!])

    static func ext(_ name: String) -> String { (name as NSString).pathExtension.lowercased() }

    /// What kind of file this is, in words people use: "report.pdf" → "PDF document".
    static func kind(_ name: String) -> String {
        let groups: [(String, Set<String>)] = [
            ("PDF document", ["pdf"]),
            ("Archive", ["zip", "rar", "7z", "tar", "gz", "tgz", "xz", "bz2", "zst"]),
            ("Program", ["exe", "msi", "dmg", "pkg", "apk", "aab", "ipa", "deb", "rpm", "appimage", "jar"]),
            ("Disk image", ["iso", "img"]),
            ("Document", ["doc", "docx", "odt", "rtf", "pages"]),
            ("Spreadsheet", ["xls", "xlsx", "ods", "csv", "numbers"]),
            ("Presentation", ["ppt", "pptx", "odp", "key"]),
            ("Book", ["epub", "mobi", "azw3"]),
            ("Picture", ["jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "svg", "bmp", "tif", "tiff"]),
            ("Video", ["mp4", "mov", "mkv", "webm", "avi", "m4v"]),
            ("Sound", ["mp3", "m4a", "aac", "flac", "wav", "ogg", "opus"]),
            ("Text", ["txt", "md", "json", "xml", "log"]),
            ("Font", ["ttf", "otf", "woff", "woff2"]),
        ]
        let e = ext(name)
        return groups.first { $0.1.contains(e) }?.0 ?? "File"
    }

    // MARK: before downloading (rules 1 to 5)

    static func before(name: String, url: URL?) -> Report {
        var r = Report()
        byName(name, into: &r)
        let e = ext(name)
        if programs.contains(e) || archives.contains(e), url?.scheme?.lowercased() == "http" {
            r.add(.careful, "It comes without encryption (http), so it could have been changed on the way.")
        }
        r.kind = e.uppercased()
        return r
    }

    /// Rules 1 to 4, also used for the names inside an archive.
    private static func byName(_ name: String, inside: Bool = false, into r: inout Report) {
        let base = (name as NSString).lastPathComponent
        let where_ = inside ? "Inside: \"\(clean(base))\" " : "The name "
        if base.unicodeScalars.contains(where: hiding.contains) {
            r.add(.danger, inside ? "\(where_)hides its real type with invisible characters." : "The name hides its real type with invisible characters.")
        }
        let parts = base.lowercased().split(separator: ".").map(String.init)
        if parts.count >= 3, programs.contains(parts[parts.count - 1]) || macros.contains(parts[parts.count - 1]), harmless.contains(parts[parts.count - 2]) {
            r.add(.danger, inside ? "\(where_)looks like .\(parts[parts.count - 2]) but is a program (.\(parts[parts.count - 1]))." : "It looks like a .\(parts[parts.count - 2]) file but is a program (.\(parts[parts.count - 1])).")
        }
        if inside { return }
        let e = ext(base)
        if programs.contains(e) { r.add(.careful, "It is a program or installer (.\(e)), which can harm a device. Only open it if you trust where it came from.") }
        if macros.contains(e) { r.add(.careful, "Office files of this kind (.\(e)) can hold macros that run programs.") }
    }

    /// Without the invisible characters, for showing.
    static func clean(_ s: String) -> String { String(String.UnicodeScalarView(s.unicodeScalars.filter { !hiding.contains($0) })) }

    // MARK: after downloading (rules 6 to 9, the iPhone note and the fingerprint)

    static func after(_ file: URL, name: String, url: URL?) -> Report {
        let early = before(name: name, url: url)
        guard let h = try? FileHandle(forReadingFrom: file) else { return early }
        var r = Report()
        r.kind = early.kind
        defer { try? h.close() }
        let size = (try? h.seekToEnd()) ?? 0
        try? h.seek(toOffset: 0)
        let head = (try? h.read(upToCount: 4096)) ?? Data()
        var iso = Data()
        if size > 0x8006 { try? h.seek(toOffset: 0x8001); iso = (try? h.read(upToCount: 5)) ?? Data() }
        let real = kind(of: head, iso: iso)
        if let real { r.kind = real.name }
        let e = ext(name)
        if real == .page, !["html", "htm", "xhtml", "mhtml"].contains(e) { r.page = true }
        if let real, real.runs, harmless.contains(e) || archives.contains(e), real != .script || binary.contains(e) {
            r.add(.danger, "It says .\(e) but it is \(real.article). Such disguises are made to fool people.")
        }
        // A name that says nothing (.bin, .dat, none) hides nothing: the contents decide.
        if let real, real.runs, real != .script, !programs.contains(e), !harmless.contains(e), !archives.contains(e) {
            r.add(.careful, "It is \(real.article). Only open it if you trust where it came from.")
        }
        if real == .zip { zip(h, size: size, into: &r) }
        if real == .rar || real == .sevenZip { r.notes.append("Its contents are not checked here (\(real!.name)).") }
        if real?.runs == true || programs.contains(e) { r.notes.append("iPhone cannot run programs from files, but a computer it is copied to can.") }
        r.sha256 = sha256(file)
        // What the content showed is told before what the name and link said, unless those were worse.
        let mine = r.reasons, theirs = early.reasons.filter { !mine.contains($0) }
        r.reasons = early.level > r.level ? theirs + mine : mine + theirs
        r.level = max(r.level, early.level)
        return r
    }

    enum Real: Equatable {
        case windows, linux, mac, script, zip, rar, sevenZip, gzip, xz, bzip2, pdf, png, jpeg, gif, webp, mp4, matroska, mp3, ogg, flac, page, iso, xar, office
        var runs: Bool { [.windows, .linux, .mac, .script].contains(self) }
        var name: String {
            switch self {
            case .windows: "Windows program"
            case .linux: "Linux program"
            case .mac: "Mac program"
            case .script: "Script"
            case .zip: "ZIP"
            case .rar: "RAR"
            case .sevenZip: "7Z"
            case .gzip: "GZIP"
            case .xz: "XZ"
            case .bzip2: "BZIP2"
            case .pdf: "PDF"
            case .png: "PNG"
            case .jpeg: "JPEG"
            case .gif: "GIF"
            case .webp: "WEBP"
            case .mp4: "MP4"
            case .matroska: "MKV"
            case .mp3: "MP3"
            case .ogg: "OGG"
            case .flac: "FLAC"
            case .page: "Web page"
            case .iso: "Disk image"
            case .xar: "Mac installer"
            case .office: "Office file"
            }
        }
        var article: String {
            switch self {
            case .windows: "a Windows program"
            case .linux: "a Linux program"
            case .mac: "a Mac program"
            default: "a script"
            }
        }
    }

    /// What the first bytes say a file really is.
    static func kind(of b: Data, iso: Data = Data()) -> Real? {
        let a = [UInt8](b.prefix(64))
        func at(_ i: Int, _ s: [UInt8]) -> Bool { a.count >= i + s.count && Array(a[i..<(i + s.count)]) == s }
        func text(_ i: Int, _ s: String) -> Bool { at(i, Array(s.utf8)) }
        if text(0, "MZ") { return .windows }
        if at(0, [0x7F, 0x45, 0x4C, 0x46]) { return .linux }
        if [[0xFE, 0xED, 0xFA, 0xCE], [0xFE, 0xED, 0xFA, 0xCF], [0xCE, 0xFA, 0xED, 0xFE], [0xCF, 0xFA, 0xED, 0xFE], [0xCA, 0xFE, 0xBA, 0xBE]].contains(where: { at(0, $0) }) { return .mac }
        if text(0, "#!") { return .script }
        if at(0, [0x50, 0x4B, 0x03, 0x04]) || at(0, [0x50, 0x4B, 0x05, 0x06]) || at(0, [0x50, 0x4B, 0x07, 0x08]) { return .zip }
        if text(0, "Rar!\u{1A}\u{07}") { return .rar }
        if at(0, [0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) { return .sevenZip }
        if at(0, [0x1F, 0x8B]) { return .gzip }
        if at(0, [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00]) { return .xz }
        if text(0, "BZh") { return .bzip2 }
        if text(0, "%PDF") { return .pdf }
        if at(0, [0x89, 0x50, 0x4E, 0x47]) { return .png }
        if at(0, [0xFF, 0xD8, 0xFF]) { return .jpeg }
        if text(0, "GIF8") { return .gif }
        if text(0, "RIFF"), text(8, "WEBP") { return .webp }
        if text(4, "ftyp") { return .mp4 }
        if at(0, [0x1A, 0x45, 0xDF, 0xA3]) { return .matroska }
        if text(0, "ID3") || at(0, [0xFF, 0xFB]) || at(0, [0xFF, 0xF3]) || at(0, [0xFF, 0xF2]) { return .mp3 }
        if text(0, "OggS") { return .ogg }
        if text(0, "fLaC") { return .flac }
        if text(0, "xar!") { return .xar }
        if at(0, [0xD0, 0xCF, 0x11, 0xE0]) { return .office }
        if iso == Data("CD001".utf8) { return .iso }
        // Pages start with a tag, perhaps after a byte order mark and spaces.
        let start = String(decoding: b.prefix(512), as: UTF8.self).trimmingCharacters(in: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: "\u{FEFF}"))).lowercased()
        if start.hasPrefix("<!doctype html") || start.hasPrefix("<html") || start.hasPrefix("<head") || start.hasPrefix("<!--") && start.contains("<html") { return .page }
        return nil
    }

    // MARK: zip

    struct Entry: Equatable { var name: String; var packed: UInt64; var size: UInt64; var locked: Bool }

    /// The list of files in a zip, read from its end without unpacking anything.
    static func entries(_ h: FileHandle, size: UInt64, limit: Int = 10_000) -> [Entry]? {
        let tail = min(size, 65_557)
        guard tail >= 22, (try? h.seek(toOffset: size - tail)) != nil, let end = try? h.read(upToCount: Int(tail)) else { return nil }
        let e = [UInt8](end)
        func u16(_ d: [UInt8], _ i: Int) -> UInt64 { i + 2 <= d.count ? UInt64(d[i]) | UInt64(d[i + 1]) << 8 : 0 }
        func u32(_ d: [UInt8], _ i: Int) -> UInt64 { u16(d, i) | u16(d, i + 2) << 16 }
        func u64(_ d: [UInt8], _ i: Int) -> UInt64 { u32(d, i) | u32(d, i + 4) << 32 }
        guard let eocd = stride(from: e.count - 22, through: 0, by: -1).first(where: { u32(e, $0) == 0x0605_4B50 }) else { return nil }
        var count = u16(e, eocd + 10), length = u32(e, eocd + 12), offset = u32(e, eocd + 16)
        // Zip64: the real numbers are in a record of their own.
        if eocd >= 20, u32(e, eocd - 20) == 0x0706_4B50 {
            let where64 = u64(e, eocd - 12)
            if (try? h.seek(toOffset: where64)) != nil, let r = try? h.read(upToCount: 56), u32([UInt8](r), 0) == 0x0606_4B50 {
                let d = [UInt8](r)
                count = u64(d, 32); length = u64(d, 40); offset = u64(d, 48)
            }
        }
        guard offset < size, length <= size, length < 64 << 20, (try? h.seek(toOffset: offset)) != nil, let dir = try? h.read(upToCount: Int(length)) else { return nil }
        let d = [UInt8](dir)
        var out: [Entry] = [], i = 0
        while out.count < min(Int(count), limit), i + 46 <= d.count, u32(d, i) == 0x0201_4B50 {
            let flags = u16(d, i + 8), n = Int(u16(d, i + 28)), x = Int(u16(d, i + 30)), c = Int(u16(d, i + 32))
            var packed = u32(d, i + 20), unpacked = u32(d, i + 24)
            guard i + 46 + n + x <= d.count else { break }
            let name = String(decoding: d[(i + 46)..<(i + 46 + n)], as: UTF8.self)
            // Zip64 sizes are in the extra field when the plain ones are full.
            var j = i + 46 + n
            while j + 4 <= i + 46 + n + x {
                let tag = u16(d, j), len = Int(u16(d, j + 2))
                if tag == 1 {
                    var k = j + 4
                    if unpacked == 0xFFFF_FFFF, k + 8 <= j + 4 + len { unpacked = u64(d, k); k += 8 }
                    if packed == 0xFFFF_FFFF, k + 8 <= j + 4 + len { packed = u64(d, k) }
                }
                j += 4 + len
            }
            out.append(Entry(name: name, packed: packed, size: unpacked, locked: flags & 1 == 1))
            i += 46 + n + x + c
        }
        return out
    }

    private static func zip(_ h: FileHandle, size: UInt64, into r: inout Report) {
        guard let all = entries(h, size: size) else { return r.notes.append("Its list of files could not be read.") }
        judge(all, size: size, into: &r)
    }

    /// Rule 8, on a list of files in a zip.
    static func judge(_ all: [Entry], size: UInt64, into r: inout Report) {
        if all.contains(where: { e in e.name.contains("../") || e.name.contains("..\\") || e.name.hasPrefix("/") || e.name.hasPrefix("\\") || e.name.wholeMatch(of: /[A-Za-z]:[\\\/].*/) != nil }) {
            r.add(.danger, "Some of its files would be written outside their folder when unpacked.")
        }
        let unpacked = all.reduce(UInt64(0)) { $0 &+ $1.size }
        if unpacked > 1 << 30, unpacked / max(size, 1) > 100 {
            r.add(.danger, "It unpacks to \(ByteCountFormatter.string(fromByteCount: Int64(clamping: unpacked), countStyle: .file)), over 100 times its size: a \"zip bomb\" that fills a device.")
        }
        for e in all { byName(e.name, inside: true, into: &r) }
        if all.contains(where: \.locked) { r.add(.careful, "It is locked with a password, so its contents cannot be checked.") }
        let runs = all.filter { !$0.name.hasSuffix("/") && (programs.contains(ext($0.name)) || macros.contains(ext($0.name))) }.map { clean(($0.name as NSString).lastPathComponent) }
        if !runs.isEmpty { r.add(.careful, "Holds programs (\(runs.prefix(3).joined(separator: ", "))\(runs.count > 3 ? " and \(runs.count - 3) more" : "")).") }
    }

    static func sha256(_ file: URL) -> String? {
        guard let h = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? h.close() }
        var hash = SHA256()
        while let d = try? h.read(upToCount: 1 << 20), !d.isEmpty { hash.update(data: d) }
        return hash.finalize().map { String(format: "%02x", $0) }.joined()
    }
}
