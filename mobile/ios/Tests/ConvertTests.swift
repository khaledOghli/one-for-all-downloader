import AVFoundation
import ImageIO
import Testing

@testable import OneForAll

/// Every conversion, on videos made here, with every picture decoded again.
@Suite(.serialized)
struct ConvertTests {
    nonisolated struct Found { var length = 0.0, frames = 0, size = CGSize.zero, audio = 0, soundLength = 0.0, video = 0, bytes = 0, colors: [[Int]] = [] }

    @Test(arguments: [(Convert.Edit.p720, CGSize(width: 1280, height: 720)), (.p480, CGSize(width: 854, height: 480))])
    func `smaller`(edit: Convert.Edit, want: CGSize) async throws {
        let f = try await done(edit, [source(seconds: 4, width: 1920, height: 1080)])
        #expect(f.size == want && f.video == 1 && f.audio == 1 && abs(f.length - 4) < 0.1 && f.frames >= 118, "\(f)")
    }

    @Test func `a small one is not blown up`() async throws {
        let f = try await done(.p720, [source(seconds: 2, width: 320, height: 180)])
        #expect(f.size == CGSize(width: 320, height: 180) && f.frames >= 59, "\(f)")
    }

    @Test func `what was filmed upright stays upright`() async throws {
        let from = try await source(seconds: 2, width: 1920, height: 1080, turned: true)
        let f = try await done(.p480, [from])
        #expect(f.size == CGSize(width: 480, height: 854), "\(f)")
        // The left half of the film is red. Turned to the right, that is the top.
        let image = try await AVAssetImageGenerator(asset: AVURLAsset(url: last)).image(at: CMTime(seconds: 1, preferredTimescale: 600)).image
        let top = color(image, 240, 100), bottom = color(image, 240, 750)
        #expect(top[0] > 150 && top[2] < 90 && bottom[2] > 150 && bottom[0] < 90, "\(top) \(bottom)")
    }

    @Test(.timeLimit(.minutes(5))) func `under 16 MB`() async throws {
        let from = try await source(seconds: 80, width: 960, height: 540, rate: 15, noise: true, bits: 6_000_000)
        let before = try from.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        let f = try await done(.small, [from])
        print("CONVERT small from \(before) to \(f.bytes)")
        #expect(before > 30_000_000 && f.bytes < 16_000_000 && f.bytes > 8_000_000 && f.audio == 1 && abs(f.length - 80) < 0.2, "\(before) \(f)")
    }

    @Test func `a part can be made small`() async throws {
        let f = try await done(.small, [source(seconds: 6, width: 640, height: 360)], from: 1, to: 3)
        #expect(f.bytes < 16_000_000 && abs(f.length - 2) < 0.1 && f.frames >= 58, "\(f)")
    }

    @Test func `too long for 16 MB is said`() async throws {
        let from = try await source(seconds: 4_200, width: 0, height: 0)
        await #expect(throws: Convert.Failure.self) { _ = try await Convert.run(.small, [from], in: folder()) }
    }

    @Test func `only the sound`() async throws {
        let f = try await done(.sound, [source(seconds: 4, width: 640, height: 360)])
        #expect(last.pathExtension == "m4a" && f.video == 0 && f.audio == 1 && abs(f.length - 4) < 0.1 && abs(f.soundLength - 4) < 0.15, "\(f)")
        let none = try await source(seconds: 1, width: 320, height: 180, sound: false)
        await #expect(throws: Convert.Failure.self) { _ = try await Convert.run(.sound, [none], in: folder()) }
    }

    @Test func `MP3 from a video and from a part of it`() async throws {
        let f = try await done(.mp3, [source(seconds: 4, width: 640, height: 360)])
        #expect(last.pathExtension == "mp3" && f.video == 0 && f.audio == 1 && abs(f.length - 4) < 0.2, "\(f)")
        let part = try await done(.mp3, [source(seconds: 4, width: 640, height: 360)], from: 1, to: 2.5)
        #expect(abs(part.length - 1.5) < 0.2 && abs(part.soundLength - 1.5) < 0.2, "\(part)")
        let again = try await done(.sound, [last])
        #expect(abs(again.length - 1.5) < 0.2, "\(again)")
    }

    @Test func `without the sound`() async throws {
        let f = try await done(.mute, [source(seconds: 3, width: 640, height: 360)])
        #expect(f.audio == 0 && f.video == 1 && f.frames == 90 && abs(f.length - 3) < 0.1, "\(f)")
        let part = try await done(.mute, [source(seconds: 3, width: 640, height: 360)], from: 1, to: 2)
        #expect(part.audio == 0 && abs(part.length - 1) < 0.1 && part.frames >= 29, "\(part)")
    }

    @Test(arguments: [(Convert.Edit.fast, 2.0), (.slow, 8.0)]) func `faster and slower`(edit: Convert.Edit, want: Double) async throws {
        let f = try await done(edit, [source(seconds: 4, width: 640, height: 360)])
        #expect(abs(f.length - want) < 0.1 && f.video == 1 && f.audio == 1 && abs(f.soundLength - want) < 0.2 && f.frames >= Int(want * 15) - 2, "\(f)")
        let s = try await done(edit, [source(seconds: 4, width: 0, height: 0)])
        #expect(abs(s.length - want) < 0.1 && s.video == 0, "\(s)")
    }

    @Test func `a cut begins and ends where it should`() async throws {
        let f = try await done(.cut, [source(seconds: 6, width: 640, height: 360, bars: true)], from: 1.5, to: 4)
        #expect(abs(f.length - 2.5) < 0.06 && abs(f.frames - 75) <= 1 && f.audio == 1 && abs(f.soundLength - 2.5) < 0.1, "\(f)")
        // The brightness counts the seconds.
        #expect(abs(f.colors.first![0] - 1 * 40) < 14 && abs(f.colors.last![0] - 3 * 40) < 14, "\(f.colors.first!) \(f.colors.last!)")
        await #expect(throws: Convert.Failure.self) { _ = try await Convert.run(.cut, [source(seconds: 2, width: 320, height: 180)], from: 5, to: 6, in: folder()) }
    }

    @Test(arguments: [(nil as Double?, nil as Double?, 10.0), (2, 5, 3)]) func `a GIF`(from: Double?, to: Double?, want: Double) async throws {
        _ = try await done(.gif, [source(seconds: 12, width: 1280, height: 720)], from: from, to: to)
        let s = try #require(CGImageSourceCreateWithURL(last as CFURL, nil))
        let n = CGImageSourceGetCount(s)
        var length = 0.0
        for i in 0..<n {
            #expect(CGImageSourceCreateImageAtIndex(s, i, nil).map { $0.width == 480 && $0.height == 270 } == true)
            let p = CGImageSourceCopyPropertiesAtIndex(s, i, nil) as? [String: Any], g = p?[kCGImagePropertyGIFDictionary as String] as? [String: Any]
            length += g?[kCGImagePropertyGIFUnclampedDelayTime as String] as? Double ?? 0
        }
        #expect(CGImageSourceGetType(s) as String? == "com.compuserve.gif" && n == Int(want * 12) && abs(length - want) < 0.05, "\(n) pictures, \(length) s")
    }

    @Test func `several into one`() async throws {
        let f = try await done(.join, [
            source(seconds: 2, width: 640, height: 360, sound: false), source(seconds: 3, width: 1920, height: 1080), source(seconds: 2, width: 640, height: 360, turned: true),
        ])
        #expect(f.size == CGSize(width: 640, height: 360) && abs(f.length - 7) < 0.15 && abs(f.frames - 210) <= 3 && f.audio == 1 && abs(f.soundLength - 7) < 0.3, "\(f)")
        let s = try await done(.join, [source(seconds: 2, width: 0, height: 0), source(seconds: 3, width: 0, height: 0)])
        #expect(s.video == 0 && abs(s.length - 5) < 0.15, "\(s)")
        await #expect(throws: Convert.Failure.self) { _ = try await Convert.run(.join, [source(seconds: 1, width: 0, height: 0), source(seconds: 1, width: 320, height: 180)], in: folder()) }
    }

    @Test func `sounds where a video is needed, and no media at all`() async throws {
        let s = try await source(seconds: 1, width: 0, height: 0)
        for e in [Convert.Edit.p720, .mute, .gif] { await #expect(throws: Convert.Failure.self) { _ = try await Convert.run(e, [s], in: folder()) } }
        let junk = folder().appending(path: "x.mp4")
        try Data((0..<5_000).map { UInt8($0 % 251) }).write(to: junk)
        await #expect(throws: (any Error).self) { _ = try await Convert.run(.p720, [junk], in: folder()) }
        #expect(await Convert.look(junk) == nil)
    }

    @Test func `it can be stopped`() async throws {
        let from = try await source(seconds: 20, width: 1920, height: 1080), to = folder()
        let t = Task { try await Convert.run(.p720, [from], in: to) }
        try await Task.sleep(for: .milliseconds(200))
        t.cancel()
        await #expect(throws: CancellationError.self) { _ = try await t.value }
    }

    @Test(.enabled(if: ProcessInfo.processInfo.environment["OFA_FILES"] != nil), arguments: [Convert.Edit.p480, .cut, .mute, .sound, .mp3, .fast, .gif])
    func `a transport stream`(edit: Convert.Edit) async throws {
        let file = URL(filePath: ProcessInfo.processInfo.environment["OFA_FILES"]!).appending(path: "sample.ts")
        let seen = try #require(await Convert.look(file))
        #expect(seen.video && abs(seen.length - 12) < 0.6)
        let f = try await done(edit, [file], from: edit == .cut ? 2 : nil, to: edit == .cut ? 5 : nil, name: "ts")
        let want: Double = switch edit { case .cut: 3; case .fast: 6; case .gif: 10; default: 12 }
        #expect(edit == .gif || abs(f.length - want) < 0.6, "\(f)")
        #expect(edit == .gif || edit.isSound || f.frames > Int(want * 23), "\(f)")
    }

    // MARK: making and checking

    nonisolated(unsafe) static var made = URL(filePath: "/")
    private var last: URL { Self.made }

    private func folder() -> URL {
        let f = URL.temporaryDirectory.appending(path: UUID().uuidString)
        try? FileManager.default.createDirectory(at: f, withIntermediateDirectories: true)
        return f
    }

    private func done(_ edit: Convert.Edit, _ files: [URL], from: Double? = nil, to: Double? = nil, name: String = "") async throws -> Found {
        let t = ContinuousClock.now
        let out = try await Convert.run(edit, files, from: from, to: to, in: folder())
        Self.made = out
        if let keep = ProcessInfo.processInfo.environment["OFA_FILES"] {
            let copy = URL(filePath: keep).appending(path: "conv/\(edit.rawValue)-\(name)\(UUID().uuidString.prefix(4)).\(out.pathExtension)")
            try? FileManager.default.createDirectory(at: copy.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? FileManager.default.copyItem(at: out, to: copy)
        }
        if out.pathExtension == "gif" { return Found() }
        let a = AVURLAsset(url: out)
        var f = Found()
        f.bytes = try out.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
        f.length = try await a.load(.duration).seconds
        #expect(try await a.load(.isPlayable))
        let v = try await a.loadTracks(withMediaType: .video), s = try await a.loadTracks(withMediaType: .audio)
        f.video = v.count
        f.audio = s.count
        if let v = v.first {
            f.size = try await v.load(.naturalSize)
            let reader = try AVAssetReader(asset: a)
            let o = AVAssetReaderTrackOutput(track: v, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange])
            reader.add(o)
            reader.startReading()
            while let b = o.copyNextSampleBuffer() {
                guard let p = CMSampleBufferGetImageBuffer(b) else { continue }
                f.frames += 1
                CVPixelBufferLockBaseAddress(p, .readOnly)
                let row = CVPixelBufferGetBytesPerRowOfPlane(p, 0), base = CVPixelBufferGetBaseAddressOfPlane(p, 0)!.assumingMemoryBound(to: UInt8.self)
                f.colors.append([(Int(base[row * (CVPixelBufferGetHeight(p) / 2) + CVPixelBufferGetWidth(p) / 2]) - 16) * 255 / 219])
                CVPixelBufferUnlockBaseAddress(p, .readOnly)
            }
            #expect(reader.status == .completed)
        }
        if let s = s.first {
            let reader = try AVAssetReader(asset: a)
            let o = AVAssetReaderTrackOutput(track: s, outputSettings: [AVFormatIDKey: kAudioFormatLinearPCM])
            reader.add(o)
            reader.startReading()
            while let b = o.copyNextSampleBuffer() { f.soundLength += CMSampleBufferGetDuration(b).seconds }
            #expect(reader.status == .completed)
        }
        print("CONVERT \(edit) \(f.size) \(f.length) s, \(f.frames) frames, sound \(f.soundLength) s, \(f.bytes) bytes, took \(t.duration(to: .now))")
        return f
    }

    private func color(_ i: CGImage, _ x: Int, _ y: Int) -> [Int] {
        var px = [UInt8](repeating: 0, count: 4)
        let c = CGContext(data: &px, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        c.draw(i, in: CGRect(x: -x, y: y - i.height + 1, width: i.width, height: i.height))
        return px.prefix(3).map(Int.init)
    }

    /// Left half red and right half blue, or noise, or grey by the second. No width means only sound.
    private func source(seconds: Double, width: Int, height: Int, rate: Int = 30, sound: Bool = true, noise: Bool = false, bars: Bool = false, turned: Bool = false, bits: Int = 1_500_000) async throws -> URL {
        let file = folder().appending(path: width > 0 ? "film.mp4" : "tone.m4a")
        try await Maker.make(file, seconds, width, height, rate, sound, noise, bars, turned, bits)
        return file
    }
}

nonisolated enum Maker {
    @concurrent
    static func make(_ file: URL, _ seconds: Double, _ width: Int, _ height: Int, _ rate: Int, _ sound: Bool, _ noise: Bool, _ bars: Bool, _ turned: Bool, _ bits: Int) async throws {
        let w = try AVAssetWriter(outputURL: file, fileType: width > 0 ? .mp4 : .m4a)
        var video: AVAssetWriterInput?, adaptor: AVAssetWriterInputPixelBufferAdaptor?, audio: AVAssetWriterInput?
        if width > 0 {
            let i = AVAssetWriterInput(mediaType: .video, outputSettings: [AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width, AVVideoHeightKey: height, AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: bits]])
            if turned { i.transform = CGAffineTransform(rotationAngle: .pi / 2).concatenating(CGAffineTransform(translationX: CGFloat(height), y: 0)) }
            adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: i, sourcePixelBufferAttributes: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA, kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height])
            w.add(i)
            video = i
        }
        if sound {
            let i = AVAssetWriterInput(mediaType: .audio, outputSettings: [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 44_100, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 64_000])
            w.add(i)
            audio = i
        }
        w.startWriting()
        w.startSession(atSourceTime: .zero)
        let frames = width > 0 ? Int(seconds * Double(rate)) : 0, blocks = sound ? Int((seconds * 44_100 / 4_410).rounded()) : 0
        var f = 0, b = 0
        while f < frames || b < blocks {
            var moved = false
            if let video, let adaptor, f < frames, video.isReadyForMoreMediaData {
                let p = picture(adaptor.pixelBufferPool!, f / rate, noise, bars)
                guard adaptor.append(p, withPresentationTime: CMTime(value: CMTimeValue(f), timescale: CMTimeScale(rate))) else { throw w.error! }
                f += 1
                moved = true
                if f == frames { video.markAsFinished() }
            }
            if let audio, b < blocks, audio.isReadyForMoreMediaData {
                guard audio.append(tone(b)) else { throw w.error! }
                b += 1
                moved = true
                if b == blocks { audio.markAsFinished() }
            }
            if !moved { try await Task.sleep(for: .milliseconds(1)) }
        }
        w.endSession(atSourceTime: CMTime(seconds: seconds, preferredTimescale: 600))
        await w.finishWriting()
        if w.status != .completed { throw w.error! }
    }

    static func picture(_ pool: CVPixelBufferPool, _ second: Int, _ noise: Bool, _ bars: Bool) -> CVPixelBuffer {
        var p: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &p)
        let b = p!
        CVPixelBufferLockBaseAddress(b, [])
        let row = CVPixelBufferGetBytesPerRow(b), h = CVPixelBufferGetHeight(b), w = CVPixelBufferGetWidth(b), base = CVPixelBufferGetBaseAddress(b)!
        if noise { arc4random_buf(base, row * h) } else if bars { memset(base, Int32(second * 40), row * h) } else {
            let px = base.assumingMemoryBound(to: UInt32.self)
            for x in 0..<w { px[x] = x < w / 2 ? 0xFFE0_1010 : 0xFF10_10E0 }
            for y in 1..<h { memcpy(base + y * row, base, w * 4) }
        }
        CVPixelBufferUnlockBaseAddress(b, [])
        return b
    }

    static func tone(_ n: Int) -> CMSampleBuffer {
        var a = AudioStreamBasicDescription(mSampleRate: 44_100, mFormatID: kAudioFormatLinearPCM, mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked, mBytesPerPacket: 2, mFramesPerPacket: 1, mBytesPerFrame: 2, mChannelsPerFrame: 1, mBitsPerChannel: 16, mReserved: 0)
        var f: CMFormatDescription?, block: CMBlockBuffer?, out: CMSampleBuffer?
        CMAudioFormatDescriptionCreate(allocator: nil, asbd: &a, layoutSize: 0, layout: nil, magicCookieSize: 0, magicCookie: nil, extensions: nil, formatDescriptionOut: &f)
        let data = (0..<4_410).map { Int16(sin(Double(n * 4_410 + $0) * 440 * 2 * .pi / 44_100) * 9_000) }
        CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: 8_820, blockAllocator: nil, customBlockSource: nil, offsetToData: 0, dataLength: 8_820, flags: 0, blockBufferOut: &block)
        data.withUnsafeBytes { _ = CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block!, offsetIntoDestination: 0, dataLength: 8_820) }
        CMAudioSampleBufferCreateReadyWithPacketDescriptions(allocator: nil, dataBuffer: block!, formatDescription: f!, sampleCount: 4_410, presentationTimeStamp: CMTime(value: CMTimeValue(n * 4_410), timescale: 44_100), packetDescriptions: nil, sampleBufferOut: &out)
        return out!
    }
}
