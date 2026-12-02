import AVFoundation
import Foundation

/// Reads MPEG transport streams, which many sites stream and AVFoundation does not
/// open from a file, and writes their H.264 and AAC into an MP4 as they are.
nonisolated enum TransportStream {
    struct Sample { var data: Data; var pts: Int64; var dts: Int64; var key: Bool }

    static func looksLikeOne(_ file: URL) throws -> Bool {
        let h = try FileHandle(forReadingFrom: file)
        defer { try? h.close() }
        let d = [UInt8](try h.read(upToCount: 188 * 3) ?? Data())
        return d.count == 188 * 3 && d[0] == 0x47 && d[188] == 0x47 && d[376] == 0x47
    }

    /// Takes the stream apart. Pure, so it can be tested.
    struct Demuxer {
        private(set) var video: [Sample] = []
        private(set) var audio: [Sample] = []
        private(set) var sps: Data?
        private(set) var pps: Data?
        private(set) var rate = 0
        private(set) var channels = 0
        private var pmt = -1, videoPID = -1, audioPID = -1
        private var pending: [Int: (data: Data, pts: Int64, dts: Int64)] = [:]
        private var offset: Int64 = 0, lastRaw: Int64?
        private var held: (data: Data, pts: Int64, dts: Int64)?

        mutating func feed(_ packet: UnsafeRawBufferPointer) {
            guard packet.count == 188, packet[0] == 0x47 else { return }
            let start = packet[1] & 0x40 != 0
            let pid = Int(packet[1] & 0x1F) << 8 | Int(packet[2])
            let control = packet[3] >> 4 & 3
            guard control & 1 == 1 else { return }
            var at = 4
            if control == 3 { at += 1 + Int(packet[4]) }
            guard at < 188 else { return }
            let body = UnsafeRawBufferPointer(rebasing: packet[at...])
            switch pid {
            case 0 where start: readPAT(body)
            case pmt where start: readPMT(body)
            case videoPID, audioPID:
                if start { begin(pid, body) } else { pending[pid]?.data.append(contentsOf: body) }
            default: break
            }
        }

        mutating func end() {
            flush(videoPID)
            flush(audioPID)
            if let h = held { addVideo(h.data, h.pts, h.dts) }
            held = nil
        }

        private mutating func readPAT(_ b: UnsafeRawBufferPointer) {
            let s = 1 + Int(b[0])
            guard b.count > s + 12 else { return }
            let length = Int(b[s + 1] & 0x0F) << 8 | Int(b[s + 2])
            var i = s + 8
            while i + 4 <= min(b.count, s + 3 + length - 4) {
                if Int(b[i]) << 8 | Int(b[i + 1]) != 0 { pmt = Int(b[i + 2] & 0x1F) << 8 | Int(b[i + 3]); return }
                i += 4
            }
        }

        private mutating func readPMT(_ b: UnsafeRawBufferPointer) {
            let s = 1 + Int(b[0])
            guard b.count > s + 12, b[s] == 2 else { return }
            let length = Int(b[s + 1] & 0x0F) << 8 | Int(b[s + 2])
            var i = s + 12 + (Int(b[s + 10] & 0x0F) << 8 | Int(b[s + 11]))
            while i + 5 <= min(b.count, s + 3 + length - 4) {
                let pid = Int(b[i + 1] & 0x1F) << 8 | Int(b[i + 2])
                if b[i] == 0x1B, videoPID < 0 { videoPID = pid }
                if b[i] == 0x0F, audioPID < 0 { audioPID = pid }
                i += 5 + (Int(b[i + 3] & 0x0F) << 8 | Int(b[i + 4]))
            }
        }

        private mutating func begin(_ pid: Int, _ b: UnsafeRawBufferPointer) {
            guard b.count > 9, b[0] == 0, b[1] == 0, b[2] == 1 else { return }
            let flags = b[7] >> 6, head = 9 + Int(b[8])
            guard head <= b.count else { return }
            // Without a time of its own it continues what came before.
            guard flags & 2 != 0, b.count >= 14 else {
                pending[pid]?.data.append(contentsOf: b[head...])
                return
            }
            flush(pid)
            let time = { (i: Int) -> Int64 in
                Int64(b[i] >> 1 & 7) << 30 | Int64(b[i + 1]) << 22 | Int64(b[i + 2] >> 1) << 15 | Int64(b[i + 3]) << 7 | Int64(b[i + 4] >> 1)
            }
            let pts = time(9)
            let dts = flags == 3 && b.count >= 19 ? time(14) : pts
            pending[pid] = (Data(b[head...]), pts, dts)
        }

        private mutating func flush(_ pid: Int) {
            guard let p = pending.removeValue(forKey: pid), !p.data.isEmpty else { return }
            // Streams stitched together start their clock again, and it wraps after a day.
            if pid == videoPID || videoPID < 0 {
                if let last = lastRaw, abs(p.dts - last) > 90_000 * 10 { offset += last + 3_000 - p.dts }
                lastRaw = p.dts
            }
            let pts = p.pts + offset, dts = p.dts + offset
            if pid == videoPID { hold(p.data, pts, dts) } else { addAudio(p.data, pts) }
        }

        /// A block need not begin where a picture does: what stands before its first
        /// start code is the end of the picture before it.
        private mutating func hold(_ data: Data, _ pts: Int64, _ dts: Int64) {
            var d = data
            while let h = held, h.data.last == 0 { held?.data.removeLast(); d.insert(0, at: d.startIndex) }
            let b = [UInt8](d)
            let first = b.indices.dropLast(2).first { b[$0] == 0 && b[$0 + 1] == 0 && b[$0 + 2] == 1 } ?? b.count
            if held != nil { held?.data.append(contentsOf: b[..<first]) }
            guard first < b.count else { return }
            if let h = held { addVideo(h.data, h.pts, h.dts) }
            held = (Data(b[first...]), pts, dts)
        }

        private mutating func addVideo(_ data: Data, _ pts: Int64, _ dts: Int64) {
            var out = Data(capacity: data.count + 16), key = false
            for nal in Self.units(data) {
                guard let type = nal.first.map({ $0 & 0x1F }) else { continue }
                switch type {
                case 7: if sps == nil { sps = Data(nal) }
                case 8: if pps == nil { pps = Data(nal) }
                case 9: break
                default:
                    if type == 5 { key = true }
                    withUnsafeBytes(of: UInt32(nal.count).bigEndian) { out.append(contentsOf: $0) }
                    out.append(nal)
                }
            }
            if !out.isEmpty { video.append(Sample(data: out, pts: pts, dts: dts, key: key)) }
        }

        /// The parts between start codes.
        static func units(_ d: Data) -> [Data] {
            let b = [UInt8](d)
            var starts: [(code: Int, body: Int)] = []
            var i = 0
            while i + 2 < b.count {
                if b[i + 2] > 1 { i += 3 } else if b[i] == 0, b[i + 1] == 0, b[i + 2] == 1 { starts.append((i > 0 && b[i - 1] == 0 ? i - 1 : i, i + 3)); i += 3 } else { i += 1 }
            }
            return starts.indices.map { k in
                var end = k + 1 < starts.count ? starts[k + 1].code : b.count
                while end > starts[k].body, b[end - 1] == 0 { end -= 1 }
                return Data(b[starts[k].body..<end])
            }
        }

        private mutating func addAudio(_ data: Data, _ pts: Int64) {
            let b = [UInt8](data)
            var i = 0, n: Int64 = 0
            let rates = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350]
            while i + 7 <= b.count, b[i] == 0xFF, b[i + 1] & 0xF6 == 0xF0 {
                let head = b[i + 1] & 1 == 1 ? 7 : 9
                let size = Int(b[i + 3] & 3) << 11 | Int(b[i + 4]) << 3 | Int(b[i + 5] >> 5)
                let index = Int(b[i + 2] >> 2 & 15)
                guard index < rates.count, size > head, i + size <= b.count else { break }
                if rate == 0 { rate = rates[index]; channels = Int(b[i + 2] & 1) << 2 | Int(b[i + 3] >> 6) }
                let t = pts + n * 1024 * 90_000 / Int64(rate)
                audio.append(Sample(data: Data(b[(i + head)..<(i + size)]), pts: t, dts: t, key: true))
                n += 1
                i += size
            }
        }
    }

    static func demux(_ file: URL) throws -> Demuxer {
        let h = try FileHandle(forReadingFrom: file)
        defer { try? h.close() }
        var d = Demuxer()
        var rest = Data()
        while let chunk = try h.read(upToCount: 188 * 20_000), !chunk.isEmpty {
            rest.append(chunk)
            let whole = rest.count / 188
            rest.withUnsafeBytes { p in for i in 0..<whole { d.feed(UnsafeRawBufferPointer(rebasing: p[(i * 188)..<((i + 1) * 188)])) } }
            rest = Data(rest.dropFirst(whole * 188))
        }
        d.end()
        return d
    }

    static func remux(_ file: URL, to target: URL) async throws {
        let d = try demux(file)
        try? FileManager.default.removeItem(at: target)
        let writer = try AVAssetWriter(outputURL: target, fileType: .mp4)
        writer.shouldOptimizeForNetworkUse = true
        var tracks: [(AVAssetWriterInput, CMFormatDescription, [Sample])] = []
        if let sps = d.sps, let pps = d.pps, !d.video.isEmpty {
            var f: CMFormatDescription?
            let a = [UInt8](sps), b = [UInt8](pps)
            let status = a.withUnsafeBufferPointer { ap in
                b.withUnsafeBufferPointer { bp in
                    CMVideoFormatDescriptionCreateFromH264ParameterSets(
                        allocator: nil, parameterSetCount: 2, parameterSetPointers: [ap.baseAddress!, bp.baseAddress!], parameterSetSizes: [a.count, b.count], nalUnitHeaderLength: 4, formatDescriptionOut: &f)
                }
            }
            // A player cannot start anywhere but at a whole picture.
            let from = d.video.firstIndex(where: \.key) ?? 0
            if status == noErr, let f { tracks.append((AVAssetWriterInput(mediaType: .video, outputSettings: nil, sourceFormatHint: f), f, Array(d.video[from...]))) }
        }
        if d.rate > 0, !d.audio.isEmpty {
            var a = AudioStreamBasicDescription(
                mSampleRate: Double(d.rate), mFormatID: kAudioFormatMPEG4AAC, mFormatFlags: 2, mBytesPerPacket: 0, mFramesPerPacket: 1024, mBytesPerFrame: 0,
                mChannelsPerFrame: UInt32(max(d.channels, 1)), mBitsPerChannel: 0, mReserved: 0)
            let index = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350].firstIndex(of: d.rate) ?? 4
            let cookie: [UInt8] = [UInt8(2 << 3 | index >> 1), UInt8(index & 1) << 7 | UInt8(max(d.channels, 1)) << 3]
            let esds = esds(cookie)
            var f: CMFormatDescription?
            CMAudioFormatDescriptionCreate(allocator: nil, asbd: &a, layoutSize: 0, layout: nil, magicCookieSize: esds.count, magicCookie: esds, extensions: nil, formatDescriptionOut: &f)
            if let f { tracks.append((AVAssetWriterInput(mediaType: .audio, outputSettings: nil, sourceFormatHint: f), f, d.audio)) }
        }
        guard !tracks.isEmpty else { throw Media.Failure.nothingPlayable }
        tracks.forEach { writer.add($0.0) }
        guard writer.startWriting() else { throw Media.Failure.notJoined(writer.error?.localizedDescription ?? "") }
        let zero = tracks.map { $0.2.map(\.pts).min() ?? 0 }.min() ?? 0
        writer.startSession(atSourceTime: .zero)
        var at = Array(repeating: 0, count: tracks.count)
        // The writer decides which kind it wants next; insisting on an order of one's
        // own makes both sides wait for each other.
        while true {
            let open = tracks.indices.filter { at[$0] < tracks[$0].2.count }
            if open.isEmpty { break }
            var moved = false
            for i in open {
                let (input, format, samples) = tracks[i]
                while at[i] < samples.count, input.isReadyForMoreMediaData {
                    let s = samples[at[i]]
                    let length = at[i] + 1 < samples.count ? max(1, samples[at[i] + 1].dts - s.dts) : 3_000
                    if let buffer = sample(s, format, length, zero) { guard input.append(buffer) else { throw Media.Failure.notJoined(writer.error?.localizedDescription ?? "") } }
                    at[i] += 1
                    moved = true
                }
                if at[i] == samples.count { input.markAsFinished() }
            }
            guard writer.status == .writing else { throw Media.Failure.notJoined(writer.error?.localizedDescription ?? "") }
            if !moved { try await Task.sleep(for: .milliseconds(3)) }
        }
        await writer.finishWriting()
        guard writer.status == .completed else { throw Media.Failure.notJoined(writer.error?.localizedDescription ?? "") }
    }

    private static func sample(_ s: Sample, _ format: CMFormatDescription, _ length: Int64, _ zero: Int64) -> CMSampleBuffer? {
        var block: CMBlockBuffer?
        guard CMBlockBufferCreateWithMemoryBlock(allocator: nil, memoryBlock: nil, blockLength: s.data.count, blockAllocator: nil, customBlockSource: nil, offsetToData: 0, dataLength: s.data.count, flags: 0, blockBufferOut: &block) == noErr, let block else { return nil }
        s.data.withUnsafeBytes { _ = CMBlockBufferReplaceDataBytes(with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: s.data.count) }
        var time = CMSampleTimingInfo(duration: CMTime(value: length, timescale: 90_000), presentationTimeStamp: CMTime(value: s.pts - zero, timescale: 90_000), decodeTimeStamp: CMTime(value: s.dts - zero, timescale: 90_000))
        var size = s.data.count
        var out: CMSampleBuffer?
        CMSampleBufferCreateReady(allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1, sampleTimingEntryCount: 1, sampleTimingArray: &time, sampleSizeEntryCount: 1, sampleSizeArray: &size, sampleBufferOut: &out)
        if !s.key, let out, let list = CMSampleBufferGetSampleAttachmentsArray(out, createIfNecessary: true) as? [NSMutableDictionary] {
            list.first?[kCMSampleAttachmentKey_NotSync as String] = true
        }
        return out
    }

    /// The box in which Apple's AAC decoder expects its settings.
    private static func esds(_ config: [UInt8]) -> [UInt8] {
        let decoder: [UInt8] = [0x04, UInt8(13 + 2 + config.count), 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0] + [0x05, UInt8(config.count)] + config
        return [0x03, UInt8(3 + decoder.count + 3), 0, 0, 0] + decoder + [0x06, 0x01, 0x02]
    }
}
