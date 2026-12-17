import AVFoundation
import Foundation
import Testing

@testable import OneForAll

struct SharedTests {
    @Test(arguments: [
        ("Watch \"Cats\" on YouTube\nhttps://youtu.be/abc?si=x", "https://youtu.be/abc?si=x"),
        ("Check this! https://vm.tiktok.com/Z/ #fyp", "https://vm.tiktok.com/Z/"),
        ("(https://a.com/x).", "https://a.com/x"),
    ])
    func `finds the link in what apps share`(text: String, want: String) { #expect(link(in: text)?.absoluteString == want) }

    @Test func `no link is no link`() { #expect(link(in: "nothing here") == nil) }

    @Test func `keeps what was shared until the app takes it`() throws {
        let d = try #require(UserDefaults(suiteName: "test-\(UUID())"))
        Shelf(d).pending.append(Pending(url: URL(string: "https://a.com")!, title: "", choice: .m4a))
        #expect(Shelf(d).pending.count == 1 && Shelf(d).usual == .best && Shelf(d).photos && !Shelf(d).direct)
    }

    @Test func `the action hands the link over in the one that opens the app`() throws {
        let link = try #require(URL(string: "https://youtu.be/abc?si=x&t=10"))
        let opening = try #require(Handover.url(for: link, title: "Cats & dogs"))
        let h = try #require(Handover.read(opening))
        #expect(h.link == link && h.title == "Cats & dogs")
        #expect(Handover.read(URL(string: "oneforall://now?link=file:///etc/passwd")!) == nil)
        #expect(Handover.read(URL(string: "oneforall://shared")!) == nil)
    }

    @Test func `the privacy policy in the app is the one in docs`() throws {
        let here = try String(contentsOf: try #require(Bundle.main.url(forResource: "Privacy", withExtension: "md")), encoding: .utf8)
        let docs = URL(filePath: #filePath).deletingLastPathComponent().appending(path: "../../../docs/PRIVACY.md").standardized
        #expect(here == (try String(contentsOf: docs, encoding: .utf8)), "copy docs/PRIVACY.md to mobile/ios/Shared/Privacy.md")
    }

    @Test func `links shared for every quality wait for the app, and old lists still open`() throws {
        let d = try #require(UserDefaults(suiteName: "test-\(UUID())"))
        Shelf(d).pending.append(Pending(url: URL(string: "https://a.com/v")!, title: "A", choice: .best, height: 1440, ask: true))
        let back = try #require(Shelf(d).pending.first)
        #expect(back.ask == true && back.height == 1440)
        // Written before height, picture and ask existed.
        let old = try JSONDecoder().decode(Pending.self, from: Data(#"{"url":"https://a.com/v","title":"","choice":"mp3","list":false}"#.utf8))
        #expect(old.ask == nil && old.height == nil && old.choice == .mp3)
    }

    @Test(arguments: [
        ("ERROR: [Instagram] x: login required", "signing in"), ("ERROR: [x] This video is DRM protected", "encrypts"),
        ("ERROR: [x] 1: Requested format is not available", "nothing this iPhone can play"), ("", "It did not work"),
        ("ERROR: [x] 123: Unable to extract data; please report this issue on x. Confirm you are on the latest version", "Unable to extract data"),
        ("The engine could not start (Python)", "inside the app"),
        ("HTTP Error 429", "busy"), ("ERROR: [x] a: HTTP Error 503: Service Unavailable", "busy"),
    ])
    func `errors are explained`(raw: String, want: String) { #expect(explain(raw).contains(want), "\(explain(raw))") }

    @Test func `start codes separate the parts of a picture`() {
        let d = Data([0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 9, 9, 9])
        #expect(TransportStream.Demuxer.units(d) == [Data([0x67, 1, 2]), Data([0x68, 3]), Data([0x65, 9, 9, 9])])
    }

    @Test func `a picture may end in the next block`() {
        func packet(_ pid: Int, _ body: [UInt8]) -> [UInt8] {
            let fill = 183 - body.count
            return [0x47, 0x40 | UInt8(pid >> 8), UInt8(pid & 255), 0x30, UInt8(fill)] + (fill > 0 ? [0] + Array(repeating: 0xFF, count: fill - 1) : []) + body
        }
        func block(_ pts: UInt8, _ data: [UInt8]) -> [UInt8] { [0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5, 0x21, 0, 1, pts >> 7, pts << 1 | 1] + data }
        let table: [UInt8] = [0, 2, 0xB0, 18, 0, 1, 0xC1, 0, 0, 0xE1, 0, 0xF0, 0, 0x1B, 0xE1, 0, 0xF0, 0, 0, 0, 0, 0]
        var d = TransportStream.Demuxer()
        for p in [
            packet(0, [0, 0, 0xB0, 13, 0, 1, 0xC1, 0, 0, 0, 1, 0xE0, 0x20, 0, 0, 0, 0]), packet(0x20, table),
            packet(0x100, block(1, [0, 0, 0, 1, 0x65, 7, 8])), packet(0x100, block(2, [9, 0, 0, 0, 1, 0x41, 5, 0, 0])), packet(0x100, block(3, [1, 0x41, 6])),
        ] { p.withUnsafeBytes { d.feed($0) } }
        d.end()
        #expect(d.video.map(\.data) == [Data([0, 0, 0, 4, 0x65, 7, 8, 9]), Data([0, 0, 0, 2, 0x41, 5]), Data([0, 0, 0, 2, 0x41, 6])])
        #expect(d.video.map(\.pts) == [1, 2, 3] && d.video.map(\.key) == [true, false, false])
    }
}

/// Runs the real engine inside the app, against real sites and files.
@Suite(.serialized, .enabled(if: ProcessInfo.processInfo.environment["OFA_LIVE"] != nil))
struct EngineTests {
    @Test func `the engine starts`() async {
        let a = await Engine.shared.call("version", [:])
        #expect(a.version?.hasPrefix("20") == true, "\(a)")
    }

    @Test func `javascript runs`() { #expect(Engine.run(javascript: "console.log(JSON.stringify({a: 1 + 1}))").contains("{\\\"a\\\":2}")) }

    @Test(arguments: ["sample.ts"]) func `transport streams become videos`(name: String) async throws {
        let folder = try #require(ProcessInfo.processInfo.environment["OFA_FILES"])
        let from = URL(filePath: folder).appending(path: name)
        #expect(try TransportStream.looksLikeOne(from))
        let copy = URL.temporaryDirectory.appending(path: "\(UUID()).ts")
        try FileManager.default.copyItem(at: from, to: copy)
        let made = try await Media.finish([copy], sound: false, stem: URL.temporaryDirectory.appending(path: "\(UUID())"))
        let asset = AVURLAsset(url: made)
        #expect(try await asset.load(.isPlayable))
        let video = try await asset.loadTracks(withMediaType: .video).count, audio = try await asset.loadTracks(withMediaType: .audio).count
        let length = try await asset.load(.duration).seconds, frames = try await decoded(asset)
        #expect(video == 1 && audio == 1)
        #expect(abs(length - 12) < 0.6 && frames > 280, "\(length) s, \(frames) frames")
    }

    nonisolated static let links = (ProcessInfo.processInfo.environment["OFA_LIVE"] ?? "").split(separator: " ").map(String.init)
    @Test(arguments: links) func `downloads`(line: String) async throws {
        let parts = line.split(separator: "|").map(String.init)
        let work = URL.temporaryDirectory.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
        let t = ContinuousClock.now
        let a = await Engine.shared.call("download", ["id": UUID().uuidString, "url": parts[1], "kind": parts[0], "dir": work.path(percentEncoded: false), "list": false])
        let files = try #require(a.files, "\(a.error ?? "") \(a.trace ?? "")")
        var made = try await Media.finish(files.map { work.appending(path: $0) }, sound: parts[0] == "m4a" || parts[0] == "mp3", stem: work.appending(path: "done"))
        if parts[0] == "mp3", made.pathExtension != "mp3" {
            let about = a.marks?[files[0]]
            made = try await MP3.make(made, tags: MP3.Tags(title: about?.title ?? "", artist: about?.artist ?? "", cover: a.covers?.first.map { work.appending(path: $0) }))
        }
        if let folder = ProcessInfo.processInfo.environment["OFA_FILES"] { try? FileManager.default.copyItem(at: made, to: URL(filePath: folder).appending(path: "ios-\(abs(line.hashValue)).\(made.pathExtension)")) }
        let asset = AVURLAsset(url: made)
        #expect(try await asset.load(.isPlayable))
        let v = try await asset.loadTracks(withMediaType: .video), s = try await asset.loadTracks(withMediaType: .audio)
        let size = try await v.first?.load(.naturalSize) ?? .zero
        let frames = v.isEmpty ? 0 : try await decoded(asset)
        print("LIVE \(line) -> \(made.pathExtension) \(Int(size.width))x\(Int(size.height)) v\(v.count) a\(s.count) \(frames) frames \(try await asset.load(.duration).seconds) s, took \(t.duration(to: .now)) from \(files)")
        #expect(v.isEmpty || frames > 0)
    }

    private func decoded(_ asset: AVURLAsset) async throws -> Int {
        let reader = try AVAssetReader(asset: asset)
        let track = try #require(try await asset.loadTracks(withMediaType: .video).first)
        let out = AVAssetReaderTrackOutput(track: track, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange])
        reader.add(out)
        reader.startReading()
        var n = 0
        while out.copyNextSampleBuffer() != nil { n += 1 }
        #expect(reader.status == .completed, "\(String(describing: reader.error))")
        return n
    }
}
