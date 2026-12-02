import AVFoundation
import Testing
import UIKit

@testable import OneForAll

@Suite(.serialized)
struct MP3Tests {
    private func tone(_ seconds: Double, channels: Int, rate: Double) throws -> URL {
        let file = URL.temporaryDirectory.appending(path: "\(UUID()).wav")
        let f = AVAudioFormat(standardFormatWithSampleRate: rate, channels: AVAudioChannelCount(channels))!
        let n = AVAudioFrameCount(seconds * rate), b = AVAudioPCMBuffer(pcmFormat: f, frameCapacity: n)!
        b.frameLength = n
        for c in 0..<channels { for i in 0..<Int(n) { b.floatChannelData![c][i] = 0.3 * sinf(Float(i) * (c == 0 ? 440 : 660) * 2 * .pi / Float(rate)) } }
        let out = try AVAudioFile(forWriting: file, settings: [AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: channels, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false])
        try out.write(from: b)
        return file
    }

    /// Frames that decode, and the strongest of the two test tones in each channel.
    private func read(_ file: URL) throws -> (seconds: Double, channels: Int, rate: Double, peaks: [Double]) {
        let a = try AVAudioFile(forReading: file), f = a.processingFormat
        let b = AVAudioPCMBuffer(pcmFormat: f, frameCapacity: AVAudioFrameCount(a.length))!
        try a.read(into: b)
        let n = Int(b.frameLength), peaks = (0..<Int(f.channelCount)).map { c in
            [440.0, 660].max { x, y in power(b.floatChannelData![c], n, x, f.sampleRate) < power(b.floatChannelData![c], n, y, f.sampleRate) }!
        }
        return (Double(n) / f.sampleRate, Int(f.channelCount), f.sampleRate, peaks)
    }
    private func power(_ p: UnsafeMutablePointer<Float>, _ n: Int, _ hz: Double, _ rate: Double) -> Double {
        var s = 0.0, c = 0.0
        for i in 0..<n { s += Double(p[i]) * sin(Double(i) * hz * 2 * .pi / rate); c += Double(p[i]) * cos(Double(i) * hz * 2 * .pi / rate) }
        return s * s + c * c
    }

    @Test(arguments: [(1.0, 1, 44_100.0, 0), (1, 2, 44_100, 0), (7.3, 2, 48_000, 0), (5, 1, 22_050, 0), (5, 2, 44_100, 192), (3, 2, 96_000, 320), (0.2, 1, 48_000, 0), (3, 1, 8_000, 0)])
    func `sound becomes MP3`(length: Double, channels: Int, rate: Double, kbps: Int) async throws {
        let wav = try tone(length, channels: channels, rate: rate)
        let out = try await MP3.make(wav, kbps: kbps, tags: MP3.Tags(title: "Tést ♪", artist: "Ärtist"))
        keep(out, "mp3-\(length)-\(channels)-\(Int(rate))-\(kbps)")
        let r = try read(out)
        #expect(abs(r.seconds - length) < 0.12 && r.channels == channels && r.rate == (rate == 96_000 ? 48_000 : rate), "\(r)")
        #expect(r.peaks == (channels == 1 ? [440] : [440, 660]), "\(r)")
        let a = AVURLAsset(url: out)
        let playable = try await a.load(.isPlayable), said = try await a.load(.commonMetadata), told = try await a.load(.duration).seconds
        #expect(playable && abs(told - length) < 0.2, "\(told)")
        #expect(try await AVMetadataItem.metadataItems(from: said, filteredByIdentifier: .commonIdentifierTitle).first?.load(.stringValue) == "Tést ♪")
        #expect(try await AVMetadataItem.metadataItems(from: said, filteredByIdentifier: .commonIdentifierArtist).first?.load(.stringValue) == "Ärtist")
        if kbps > 0 {
            let size = Double(try out.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0)
            #expect(abs(size * 8 / length / 1_000 - Double(kbps)) < Double(kbps) * 0.12, "\(size)")
        }
    }

    @Test func `the first frame says how long it is`() async throws {
        let out = try await MP3.make(tone(2, channels: 2, rate: 44_100), tags: MP3.Tags(title: "A"))
        let d = try Data(contentsOf: out), head = MP3.header(MP3.Tags(title: "A")).count
        #expect(d.prefix(3) == Data("ID3".utf8) && d[head] == 0xFF && d[head + 1] & 0xE0 == 0xE0)
        #expect(d[head..<(head + 400)].range(of: Data("Xing".utf8)) != nil && d[head..<(head + 400)].range(of: Data("LAME3.100".utf8)) != nil)
    }

    @Test func `a cover goes in`() async throws {
        let png = URL.temporaryDirectory.appending(path: "\(UUID()).png")
        let plain = UIGraphicsImageRendererFormat()
        plain.scale = 1
        let image = UIGraphicsImageRenderer(size: CGSize(width: 1_280, height: 720), format: plain).image { c in UIColor.red.setFill(); c.fill(CGRect(x: 0, y: 0, width: 1_280, height: 720)) }
        try image.pngData()!.write(to: png)
        let out = try await MP3.make(tone(1, channels: 1, rate: 44_100), tags: MP3.Tags(title: "A", cover: png))
        keep(out, "mp3-cover")
        let said = try await AVURLAsset(url: out).load(.commonMetadata)
        let data = try #require(try await AVMetadataItem.metadataItems(from: said, filteredByIdentifier: .commonIdentifierArtwork).first?.load(.dataValue))
        #expect(data.prefix(2) == Data([0xFF, 0xD8]) && UIImage(data: data)?.size == CGSize(width: 800, height: 450))
        let junk = URL.temporaryDirectory.appending(path: "\(UUID()).jpg")
        try Data("no picture".utf8).write(to: junk)
        #expect(MP3.header(MP3.Tags(cover: junk)).isEmpty)
    }

    @Test func `it can be stopped and leaves nothing`() async throws {
        let wav = try tone(600, channels: 2, rate: 44_100)
        let t = Task { try await MP3.make(wav, tags: MP3.Tags()) }
        try await Task.sleep(for: .milliseconds(150))
        t.cancel()
        await #expect(throws: CancellationError.self) { _ = try await t.value }
        #expect(!FileManager.default.fileExists(atPath: wav.deletingPathExtension().appendingPathExtension("mp3").path(percentEncoded: false)))
    }

    @Test func `progress is told`() async throws {
        let (stream, sink) = AsyncStream.makeStream(of: Double.self)
        _ = try await MP3.make(tone(30, channels: 2, rate: 44_100), tags: MP3.Tags()) { sink.yield($0) }
        sink.finish()
        var all: [Double] = []
        for await s in stream { all.append(s) }
        #expect(all.count > 20 && all == all.sorted() && all.last! > 0.9, "\(all.count)")
    }

    @Test func `no sound, no MP3`() async throws {
        let f = URL.temporaryDirectory.appending(path: "\(UUID()).mp4")
        try await Maker.make(f, 1, 320, 180, 30, false, false, false, false, 500_000)
        await #expect(throws: MP3.Failure.self) { _ = try await MP3.make(f, tags: MP3.Tags()) }
    }

    private func keep(_ file: URL, _ name: String) {
        if let folder = ProcessInfo.processInfo.environment["OFA_FILES"] { try? FileManager.default.copyItem(at: file, to: URL(filePath: folder).appending(path: "conv/\(name)-\(UUID().uuidString.prefix(4)).mp3")) }
    }
}
