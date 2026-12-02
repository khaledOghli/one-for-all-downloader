import AVFoundation
import ImageIO
import UniformTypeIdentifiers

/// Makes MP3 with LAME, piece by piece, so that even hours of sound need little memory.
nonisolated enum MP3 {
    struct Tags: Sendable {
        var title = ""
        var artist = ""
        /// Any picture. It is made into a small JPEG.
        var cover: URL?
    }
    enum Failure: LocalizedError {
        case noSound, broken(String)
        var errorDescription: String? {
            switch self {
            case .noSound: "There is no sound in that file."
            case .broken(let why): "The MP3 could not be made. \(why)"
            }
        }
    }

    /// Beside the file it is made from.
    @concurrent
    static func make(_ file: URL, kbps: Int = 0, tags: Tags, report: @escaping @Sendable (Double) -> Void = { _ in }) async throws -> URL {
        let target = file.deletingPathExtension().appendingPathExtension("mp3")
        try await encode(AVURLAsset(url: file, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true]), to: target, kbps: kbps, tags: tags, report)
        return target
    }

    static func encode(_ asset: AVAsset, to target: URL, kbps: Int = 0, tags: Tags = Tags(), _ report: @escaping @Sendable (Double) -> Void = { _ in }) async throws {
        let tracks = try await asset.loadTracks(withMediaType: .audio)
        guard let track = tracks.first else { throw Failure.noSound }
        let found = try await track.load(.formatDescriptions).first.flatMap { CMAudioFormatDescriptionGetStreamBasicDescription($0)?.pointee }
        let rates = [48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000], own = Int(found?.mSampleRate ?? 0)
        let rate = rates.contains(own) ? own : own > 48_000 && own % 48_000 == 0 ? 48_000 : 44_100
        let channels = found?.mChannelsPerFrame == 1 ? 1 : 2
        let length = try await asset.load(.duration)

        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = CMTimeRange(start: .zero, duration: length)
        let out = AVAssetReaderAudioMixOutput(audioTracks: [track], audioSettings: [
            AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: channels, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
        ])
        out.alwaysCopiesSampleData = false
        guard reader.canAdd(out) else { throw Failure.noSound }
        reader.add(out)

        guard let lame = lame_init() else { throw Failure.broken("") }
        defer { lame_close(lame) }
        lame_set_num_channels(lame, Int32(channels))
        lame_set_in_samplerate(lame, Int32(rate))
        lame_set_out_samplerate(lame, Int32(rate))
        lame_set_mode(lame, channels == 1 ? MONO : JOINT_STEREO)
        if kbps > 0 {
            lame_set_VBR(lame, vbr_off)
            lame_set_brate(lame, Int32(kbps))
        } else {
            lame_set_VBR(lame, vbr_mtrh)
            lame_set_VBR_quality(lame, 2)
        }
        lame_set_bWriteVbrTag(lame, 1)
        lame_set_write_id3tag_automatic(lame, 0)
        guard lame_init_params(lame) >= 0 else { throw Failure.broken("") }

        let head = header(tags)
        guard FileManager.default.createFile(atPath: target.path(percentEncoded: false), contents: head) else { throw Failure.broken("") }
        do {
            let file = try FileHandle(forUpdating: target)
            defer { try? file.close() }
            try file.seekToEnd()
            guard reader.startReading() else { throw reader.error ?? Failure.broken("") }
            var pcm: [Int16] = [], mp3: [UInt8] = [], shown = 0.0
            while let s = out.copyNextSampleBuffer() {
                try Task.checkCancellation()
                guard let block = CMSampleBufferGetDataBuffer(s) else { continue }
                let bytes = CMBlockBufferGetDataLength(block), count = bytes / 2 / channels
                if count == 0 { continue }
                if pcm.count < count * channels { pcm = Array(repeating: 0, count: count * channels) }
                if mp3.count < count * 5 / 4 + 7_200 { mp3 = Array(repeating: 0, count: count * 5 / 4 + 7_200) }
                guard pcm.withUnsafeMutableBytes({ CMBlockBufferCopyDataBytes(block, atOffset: 0, dataLength: count * channels * 2, destination: $0.baseAddress!) }) == noErr else { throw Failure.broken("") }
                let n = channels == 1 ? lame_encode_buffer(lame, pcm, pcm, Int32(count), &mp3, Int32(mp3.count)) : lame_encode_buffer_interleaved(lame, &pcm, Int32(count), &mp3, Int32(mp3.count))
                guard n >= 0 else { throw Failure.broken("") }
                try file.write(contentsOf: Data(mp3[0..<Int(n)]))
                let share = CMSampleBufferGetPresentationTimeStamp(s).seconds / length.seconds
                if share - shown > 0.01 { shown = share; report(min(share, 1)) }
            }
            guard reader.status == .completed else { throw reader.error ?? Failure.broken("") }
            if mp3.count < 7_200 { mp3 = Array(repeating: 0, count: 7_200) }
            let rest = lame_encode_flush(lame, &mp3, Int32(mp3.count))
            guard rest >= 0 else { throw Failure.broken("") }
            try file.write(contentsOf: Data(mp3[0..<Int(rest)]))
            // The first frame tells players how long it is and where to seek.
            let size = lame_get_lametag_frame(lame, &mp3, mp3.count)
            if size > 0, size <= mp3.count {
                try file.seek(toOffset: UInt64(head.count))
                try file.write(contentsOf: Data(mp3[0..<size]))
            }
        } catch {
            reader.cancelReading()
            try? FileManager.default.removeItem(at: target)
            throw error
        }
    }

    /// ID3v2.3: title, artist and cover.
    static func header(_ t: Tags) -> Data {
        var body = Data()
        func frame(_ id: String, _ data: Data) {
            body += Data(id.utf8)
            withUnsafeBytes(of: UInt32(data.count).bigEndian) { body.append(contentsOf: $0) }
            body += [0, 0] + data
        }
        func text(_ s: String) -> Data { Data([1, 0xFF, 0xFE]) + (s.data(using: .utf16LittleEndian) ?? Data()) }
        if !t.title.isEmpty { frame("TIT2", text(t.title)) }
        if !t.artist.isEmpty { frame("TPE1", text(t.artist)) }
        if let image = t.cover.flatMap(jpeg) { frame("APIC", Data([0]) + Data("image/jpeg".utf8) + [0, 3, 0] + image) }
        if body.isEmpty { return Data() }
        let n = body.count
        return Data("ID3".utf8) + [3, 0, 0, UInt8(n >> 21 & 127), UInt8(n >> 14 & 127), UInt8(n >> 7 & 127), UInt8(n & 127)] + body
    }

    private static func jpeg(_ file: URL) -> Data? {
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
            let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 800, kCGImageSourceCreateThumbnailWithTransform: true] as CFDictionary)
        else { return nil }
        let data = NSMutableData()
        guard let out = CGImageDestinationCreateWithData(data, UTType.jpeg.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(out, image, [kCGImageDestinationLossyCompressionQuality: 0.85] as CFDictionary)
        return CGImageDestinationFinalize(out) && data.length < 2 << 20 ? data as Data : nil
    }
}
