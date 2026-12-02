import Foundation
import Testing

@testable import OneForAll

/// A zip made of its list of files only, which is all the check reads.
private func zip(_ entries: [(name: String, packed: UInt32, size: UInt32, locked: Bool)]) -> Data {
    var d = Data([0x50, 0x4B, 0x03, 0x04]) + Data(repeating: 0, count: 60)
    func u16(_ v: Int) -> Data { Data([UInt8(v & 255), UInt8(v >> 8 & 255)]) }
    func u32(_ v: UInt32) -> Data { Data([UInt8(v & 255), UInt8(v >> 8 & 255), UInt8(v >> 16 & 255), UInt8(v >> 24 & 255)]) }
    let start = d.count
    for e in entries {
        let n = Data(e.name.utf8)
        d += u32(0x0201_4B50) + u16(20) + u16(20) + u16(e.locked ? 1 : 0) + u16(8) + u32(0) + u32(0) + u32(e.packed) + u32(e.size)
        d += u16(n.count) + u16(0) + u16(0) + u16(0) + u16(0) + u32(0) + u32(0) + n
    }
    let length = d.count - start
    d += u32(0x0605_4B50) + u16(0) + u16(0) + u16(entries.count) + u16(entries.count) + u32(UInt32(length)) + u32(UInt32(start)) + u16(0)
    return d
}

private func check(_ name: String, _ content: Data, url: String = "https://example.com/x") throws -> Safety.Report {
    let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: dir) }
    let file = dir.appending(path: "f")
    try content.write(to: file)
    return Safety.after(file, name: name, url: URL(string: url))
}

private let mz = Data("MZ".utf8) + Data(repeating: 0x90, count: 200)

struct SafetyTests {
    @Test func `hidden characters in a name are dangerous`() {
        let r = Safety.before(name: "photo\u{202E}gpj.exe", url: nil)
        #expect(r.level == .danger)
        #expect(Safety.clean("photo\u{202E}gpj.exe") == "photogpj.exe")
    }

    @Test(arguments: ["invoice.pdf.exe", "song.mp3.scr", "clip.mp4.bat"])
    func `a harmless extension before a program one is dangerous`(name: String) { #expect(Safety.before(name: name, url: nil).level == .danger) }

    @Test(arguments: ["setup.exe", "game.apk", "tool.dmg", "run.sh", "x.ps1", "disk.iso"])
    func `programs and installers ask for care`(name: String) { #expect(Safety.before(name: name, url: nil).level == .careful) }

    @Test func `a bin file is judged by what is in it`() throws {
        #expect(try check("100MB.bin", Data(count: 64)).level == .safe)
        #expect(try check("tool.bin", Data([0x7F, 0x45, 0x4C, 0x46, 2, 1, 0, 0])).level == .careful)
    }

    @Test func `office files with macros ask for care`() { #expect(Safety.before(name: "budget.xlsm", url: nil).level == .careful) }

    @Test func `ordinary files look safe`() {
        #expect(Safety.before(name: "photo.jpg", url: nil).level == .safe)
        #expect(Safety.before(name: "my.holiday.photos.zip", url: URL(string: "https://a.com")).level == .safe)
    }

    @Test func `an archive or program over plain http asks for care`() {
        #expect(Safety.before(name: "a.zip", url: URL(string: "http://a.com/a.zip")).level == .careful)
        #expect(Safety.before(name: "a.pdf", url: URL(string: "http://a.com/a.pdf")).level == .safe)
    }

    @Test func `a program named as a picture is dangerous`() throws {
        let r = try check("photo.jpg", mz)
        #expect(r.level == .danger && r.kind == "Windows program")
        #expect(r.reasons.first?.contains("Windows program") == true)
    }

    @Test func `other disguised programs are dangerous`() throws {
        #expect(try check("song.mp3", Data("#!/bin/sh\nrm -rf ~".utf8)).level == .danger)
        #expect(try check("pack.zip", Data([0x7F, 0x45, 0x4C, 0x46]) + Data(count: 60)).level == .danger)
        #expect(try check("movie.mp4", Data([0xCF, 0xFA, 0xED, 0xFE]) + Data(count: 60)).level == .danger)
        // A text file may well start with "#!".
        #expect(try check("notes.txt", Data("#!/bin/sh\necho hi".utf8)).level == .safe)
    }

    @Test func `a page instead of the file is noticed`() throws {
        #expect(try check("file.zip", Data("\u{FEFF}  <!DOCTYPE html><html><body>Sign in</body></html>".utf8)).page)
        #expect(try check("page.html", Data("<html></html>".utf8)).page == false)
    }

    @Test func `real kinds are told by their first bytes`() {
        #expect(Safety.kind(of: Data("%PDF-1.7".utf8)) == .pdf)
        #expect(Safety.kind(of: Data([0x89, 0x50, 0x4E, 0x47])) == .png)
        #expect(Safety.kind(of: Data(count: 4) + Data("ftypisom".utf8)) == .mp4)
        #expect(Safety.kind(of: Data("Rar!\u{1A}\u{07}\u{01}".utf8)) == .rar)
        #expect(Safety.kind(of: Data([0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C])) == .sevenZip)
        #expect(Safety.kind(of: Data("hello".utf8)) == nil)
    }

    @Test func `a zip that writes outside its folder is dangerous`() throws {
        for bad in ["../../evil.sh", "/etc/passwd", "C:\\Windows\\x.dll", "a/..\\b"] {
            #expect(try check("a.zip", zip([(bad, 10, 10, false)])).level == .danger, "\(bad)")
        }
    }

    @Test func `the worst reason is told first`() throws {
        // Over http it is "be careful" before it arrives; what it holds makes it dangerous.
        let r = try check("a.zip", zip([("../evil.sh", 10, 10, false)]), url: "http://a.com/a.zip")
        #expect(r.level == .danger)
        #expect(r.reasons.count > 1)
        #expect(r.reasons.first?.contains("http") == false)
        #expect(!r.short.contains("http"))
        // Both "be careful": what it holds says more than how it came.
        let p = try check("a.zip", zip([("setup.exe", 10, 10, false)]), url: "http://a.com/a.zip")
        #expect(p.level == .careful)
        #expect(p.short.contains("setup.exe"))
    }

    @Test func `a zip bomb is dangerous`() throws {
        let r = try check("big.zip", zip((0..<2).map { ("part\($0).bin", 1000, 4_000_000_000, false) }))
        #expect(r.level == .danger)
        #expect(r.reasons.contains { $0.contains("zip bomb") })
        // Packs very well but stays under 1 GB unpacked: text and pictures of one colour do that.
        #expect(try check("logs.zip", zip([("a.log", 1000, 500_000_000, false)])).level == .safe)
    }

    @Test func `a locked zip asks for care`() throws {
        let r = try check("secret.zip", zip([("a.txt", 10, 10, true)]))
        #expect(r.level == .careful && r.reasons.contains { $0.contains("password") })
    }

    @Test func `a zip holding programs names them`() throws {
        let r = try check("game.zip", zip([("game/setup.exe", 10, 10, false), ("game/readme.txt", 1, 1, false), ("game/run.bat", 1, 1, false), ("game/x.dll", 1, 1, false), ("game/y.dll", 1, 1, false)]))
        #expect(r.level == .careful)
        #expect(r.short == "Be careful: holds programs (setup.exe, run.bat, x.dll and 1 more)")
    }

    @Test func `disguises inside a zip are dangerous`() throws {
        #expect(try check("a.zip", zip([("invoice.pdf.exe", 10, 10, false)])).level == .danger)
        #expect(try check("a.zip", zip([("cat\u{202E}gpj.scr", 10, 10, false)])).level == .danger)
    }

    @Test func `a normal zip looks safe`() throws {
        let r = try check("photos.zip", zip([("photos/", 0, 0, false), ("photos/a.jpg", 100, 120, false), ("photos/b.jpg", 100, 120, false)]))
        #expect(r.level == .safe && r.kind == "ZIP" && r.short == "Looks safe")
    }

    @Test func `rar and 7z are recognised but not opened`() throws {
        #expect(try check("game.rar", Data("Rar!\u{1A}\u{07}\u{01}\u{00}".utf8) + Data(count: 50)).notes.contains { $0.contains("not checked") })
    }

    @Test func `programs carry the iPhone note`() throws {
        #expect(try check("setup.exe", mz).notes.contains { $0.contains("iPhone cannot run") })
    }

    @Test func `the fingerprint is SHA-256 and links to VirusTotal`() throws {
        let r = try check("a.txt", Data("abc".utf8))
        #expect(r.sha256 == "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        #expect(r.lookUp?.absoluteString == "https://www.virustotal.com/gui/file/ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    }
}

struct FetchTests {
    @Test func `names come from the site, else from the link`() {
        let u = URL(string: "https://a.com/dl?id=3")!
        #expect(Fetch.name("attachment; filename=\"My Game.zip\"", url: u) == "My Game.zip")
        #expect(Fetch.name("attachment; filename*=UTF-8''caf%C3%A9%20menu.pdf", url: u) == "café menu.pdf")
        #expect(Fetch.name("attachment; filename=plain.rar", url: u) == "plain.rar")
        #expect(Fetch.name(nil, url: URL(string: "https://a.com/files/Setup%201.exe")!) == "Setup 1.exe")
        #expect(Fetch.name(nil, url: URL(string: "https://a.com/")!) == "a.com")
    }

    @Test func `names from a site cannot reach another folder`() {
        let u = URL(string: "https://a.com/x")!
        #expect(Fetch.name("attachment; filename=\"../../etc/passwd\"", url: u) == "etcpasswd")
        #expect(Fetch.name("attachment; filename=\"..\"", url: u) == "download")
        #expect(Fetch.name("attachment; filename=\"a\\\\b:c.zip\"", url: u) == "abc.zip")
        // Hidden characters stay, so the check can see them.
        #expect(Fetch.name("attachment; filename=\"x\u{202E}gpj.exe\"", url: u).unicodeScalars.contains("\u{202E}"))
    }

    @Test func `the size comes from the range answer`() {
        #expect(Fetch.total("bytes 0-0/123456") == 123_456)
        #expect(Fetch.total("bytes */*") == nil)
        #expect(Fetch.total(nil) == nil)
    }

    @Test func `big files come in up to six parts that cover every byte`() {
        #expect(Fetch.plan(size: 3 << 20, ranges: true).count == 1)
        #expect(Fetch.plan(size: 10 << 20, ranges: true).count == 2)
        #expect(Fetch.plan(size: 200 << 20, ranges: false).count == 1)
        #expect(Fetch.plan(size: nil, ranges: true) == [.init(from: 0, to: -1)])
        let parts = Fetch.plan(size: 200_000_003, ranges: true)
        #expect(parts.count == 6 && parts.first?.from == 0 && parts.last?.to == 200_000_002)
        #expect(zip(parts, parts.dropFirst()).allSatisfy { $0.to + 1 == $1.from })
    }

    @Test func `what arrived is only used for the same file`() {
        let p = Fetch.Probe(url: URL(string: "https://a.com/a.zip")!, name: "a.zip", size: 100, mime: nil, ranges: true, validator: "\"v1\"")
        let s = Fetch.State(size: 100, validator: "\"v1\"", parts: Fetch.plan(size: 100, ranges: true))
        #expect(s.fits(p))
        var changed = p
        changed.validator = "\"v2\""
        #expect(!s.fits(changed))
        changed = p
        changed.size = 101
        #expect(!s.fits(changed))
        changed = p
        changed.ranges = false
        #expect(!s.fits(changed))
    }

    @Test func `what was kept is read from the notes`() throws {
        let dir = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }
        #expect(Fetch.kept(in: dir) == nil)
        var s = Fetch.State(size: 300 << 20, validator: nil, parts: Fetch.plan(size: 300 << 20, ranges: true))
        s.parts[0].done = 1000
        s.parts[3].done = 500
        try JSONEncoder().encode(s).write(to: dir.appending(path: ".state.json"))
        #expect(Fetch.kept(in: dir) == 1500)
    }

    @Test func `files go to the downloader, pages and videos to the engine`() {
        func p(_ name: String, _ mime: String?) -> Fetch.Probe { .init(url: URL(string: "https://a.com/\(name)")!, name: name, mime: mime) }
        #expect(Fetch.isFile(p("a.zip", "application/zip")))
        #expect(Fetch.isFile(p("a.rar", "application/octet-stream")))
        #expect(Fetch.isFile(p("setup.exe", nil)))
        #expect(Fetch.isFile(p("dl", "application/x-7z-compressed")))
        #expect(!Fetch.isFile(p("a.zip", "text/html")))
        #expect(!Fetch.isFile(p("v.mp4", "video/mp4")))
        #expect(!Fetch.isFile(p("live.m3u8", "application/vnd.apple.mpegurl")))
        #expect(!Fetch.isFile(p("watch", "text/plain")))
        #expect(!Fetch.worthAsking(URL(string: "https://www.youtube.com/watch?v=x")!))
        #expect(Fetch.worthAsking(URL(string: "https://www.7-zip.org/a/7z.exe")!))
        #expect(Fetch.named(URL(string: "https://a.com/Game.RAR")!))
    }

    @Test func `plain http becomes https except at home`() {
        #expect(Fetch.secured(URL(string: "http://a.com/x.zip")!).absoluteString == "https://a.com/x.zip")
        #expect(Fetch.secured(URL(string: "http://a.com:80/x.zip")!).absoluteString == "https://a.com/x.zip")
        #expect(Fetch.secured(URL(string: "http://127.0.0.1:8000/x.zip")!).absoluteString == "http://127.0.0.1:8000/x.zip")
        #expect(Fetch.secured(URL(string: "http://192.168.1.4/x.zip")!).scheme == "http")
        #expect(Fetch.secured(URL(string: "http://172.20.0.1/x.zip")!).scheme == "http")
        #expect(Fetch.secured(URL(string: "http://172.40.0.1/x.zip")!).scheme == "https")
    }
}
