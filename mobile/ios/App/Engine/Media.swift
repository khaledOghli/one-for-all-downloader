import AVFoundation
import Foundation

/// Apple's media engine in place of ffmpeg. Nothing is encoded again.
nonisolated enum Media {
    enum Failure: LocalizedError {
        case nothingPlayable, notJoined(String)
        var errorDescription: String? {
            switch self {
            case .nothingPlayable: "This iPhone cannot play what the site offers."
            case .notJoined(let why): "Picture and sound could not be joined. \(why)"
            }
        }
    }

    /// Turns what belongs to one video into one file. `stem` has no extension.
    @concurrent
    static func finish(_ parts: [URL], sound: Bool, stem: URL) async throws -> URL {
        var ready: [URL] = []
        for p in parts {
            if try TransportStream.looksLikeOne(p) {
                let mp4 = p.appendingPathExtension("mp4")
                try await TransportStream.remux(p, to: mp4)
                ready.append(mp4)
            } else {
                ready.append(p)
            }
        }
        if let only = ready.first, ready.count == 1 {
            let kind = try signature(only)
            if kind == .other || (sound && kind == .mp3) { return try move(only, to: stem.appendingPathExtension(kind == .mp3 ? "mp3" : parts[0].pathExtension)) }
            let asset = AVURLAsset(url: typed(only, as: "mp4"))
            let video = try await asset.loadTracks(withMediaType: .video)
            guard try await asset.load(.isPlayable) else { throw Failure.nothingPlayable }
            // Files made for streaming come in fragments, and then Apple reads sounds as
            // twice as long as they are. Writing them anew puts that right.
            if try fragmented(asset.url) || (sound && !video.isEmpty) { return try await rewrite([asset], sound: sound || video.isEmpty, to: stem.appendingPathExtension(sound || video.isEmpty ? "m4a" : "mp4")) }
            return try move(asset.url, to: stem.appendingPathExtension(sound || video.isEmpty ? "m4a" : "mp4"))
        }
        let assets = try ready.map { AVURLAsset(url: try signature($0) == .mp4 ? typed($0, as: "mp4") : $0) }
        return try await rewrite(assets, sound: sound, to: stem.appendingPathExtension(sound ? "m4a" : "mp4"))
    }

    private enum Signature { case mp4, mp3, other }
    private static func signature(_ file: URL) throws -> Signature {
        let h = try FileHandle(forReadingFrom: file)
        defer { try? h.close() }
        let b = [UInt8](try h.read(upToCount: 12) ?? Data())
        if b.count >= 8, b[4...7].elementsEqual("ftyp".utf8) { return .mp4 }
        if b.count >= 3, b[0...2].elementsEqual("ID3".utf8) || (b[0] == 0xFF && b[1] & 0xE6 == 0xE2) { return .mp3 }
        return .other
    }

    /// AVFoundation goes by the name, and sites name files as they like.
    private static func typed(_ file: URL, as ext: String) -> URL {
        if ["mp4", "m4a", "mov"].contains(file.pathExtension.lowercased()) { return file }
        let better = file.appendingPathExtension(ext)
        return (try? FileManager.default.moveItem(at: file, to: better)) == nil ? file : better
    }

    private static func move(_ file: URL, to target: URL) throws -> URL {
        try? FileManager.default.removeItem(at: target)
        try FileManager.default.moveItem(at: file, to: target)
        return target
    }

    /// Whether the index is spread over the file instead of being in one place.
    static func fragmented(_ file: URL) throws -> Bool {
        let h = try FileHandle(forReadingFrom: file)
        defer { try? h.close() }
        let head = try h.read(upToCount: 1 << 20) ?? Data()
        return head.range(of: Data("moof".utf8)) != nil || head.range(of: Data("mvex".utf8)) != nil
    }

    /// Copies picture and sound, sample by sample, into one ordinary file.
    static func rewrite(_ assets: [AVURLAsset], sound: Bool, mute: Bool = false, to target: URL) async throws -> URL {
        var picked: [(asset: AVURLAsset, track: AVAssetTrack)] = []
        for kind in sound ? [AVMediaType.audio] : mute ? [.video] : [.video, .audio] {
            for a in assets { if let t = try await a.loadTracks(withMediaType: kind).first { picked.append((a, t)); break } }
        }
        guard !picked.isEmpty else { throw Failure.nothingPlayable }
        try? FileManager.default.removeItem(at: target)
        let writer = try AVAssetWriter(outputURL: target, fileType: sound ? .m4a : .mp4)
        writer.shouldOptimizeForNetworkUse = true
        var lines: [(reader: AVAssetReader, out: AVAssetReaderTrackOutput, into: AVAssetWriterInput)] = []
        for (asset, track) in picked {
            let reader = try AVAssetReader(asset: asset)
            let out = AVAssetReaderTrackOutput(track: track, outputSettings: nil)
            out.alwaysCopiesSampleData = false
            reader.add(out)
            let input = AVAssetWriterInput(mediaType: track.mediaType, outputSettings: nil, sourceFormatHint: try await track.load(.formatDescriptions).first)
            if track.mediaType == .video { input.transform = try await track.load(.preferredTransform) }
            guard writer.canAdd(input) else { throw Failure.nothingPlayable }
            writer.add(input)
            guard reader.startReading() else { throw Failure.notJoined(reader.error?.localizedDescription ?? "") }
            lines.append((reader, out, input))
        }
        guard writer.startWriting() else { throw Failure.notJoined(writer.error?.localizedDescription ?? "") }
        writer.startSession(atSourceTime: .zero)
        var open = Set(lines.indices)
        while !open.isEmpty {
            var moved = false
            for i in open {
                while lines[i].into.isReadyForMoreMediaData {
                    moved = true
                    guard let s = lines[i].out.copyNextSampleBuffer() else {
                        guard lines[i].reader.status != .failed else { throw Failure.notJoined(lines[i].reader.error?.localizedDescription ?? "") }
                        lines[i].into.markAsFinished()
                        open.remove(i)
                        break
                    }
                    if CMSampleBufferGetNumSamples(s) == 0 { continue }
                    guard lines[i].into.append(s) else { throw Failure.notJoined(writer.error?.localizedDescription ?? "") }
                }
            }
            if !moved { try await Task.sleep(for: .milliseconds(3)) }
        }
        await writer.finishWriting()
        guard writer.status == .completed else { throw Failure.notJoined(writer.error?.localizedDescription ?? "") }
        let made = AVURLAsset(url: target)
        let count = try await made.loadTracks(withMediaType: .video).count + made.loadTracks(withMediaType: .audio).count
        guard count == picked.count else { throw Failure.notJoined("") }
        return target
    }
}
