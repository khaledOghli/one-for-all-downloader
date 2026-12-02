import AVFoundation
import ImageIO
import UniformTypeIdentifiers

/// Makes something else out of videos and sounds on this iPhone, with Apple's engine only.
nonisolated enum Convert {
    enum Edit: String, CaseIterable, Identifiable, Codable, Sendable {
        case p720, p480, small, sound, mp3, mute, fast, slow, cut, gif, join
        var id: Self { self }
        var name: String {
            switch self {
            case .p720: "MP4 720p"
            case .p480: "MP4 480p"
            case .small: "Under 16 MB"
            case .sound: "M4A"
            case .mp3: "MP3"
            case .mute: "No sound"
            case .fast: "Twice as fast"
            case .slow: "Half as fast"
            case .cut: "Cut"
            case .gif: "GIF"
            case .join: "Join"
            }
        }
        var note: String {
            switch self {
            case .p720: "plays everywhere"
            case .p480: "smaller"
            case .small: "for messages"
            case .sound, .mp3: "only sound"
            case .mute: "only the picture"
            case .fast: "speed x2"
            case .slow: "speed x0.5"
            case .cut: "only the part below"
            case .gif: "at most 10 seconds"
            case .join: "all into one"
            }
        }
        var speed: Double { self == .fast ? 2 : self == .slow ? 0.5 : 1 }
        var isSound: Bool { self == .sound || self == .mp3 }
        /// What can be done with a sound.
        static let forSound: [Edit] = [.sound, .mp3, .small, .fast, .slow, .cut, .join]

        func offered(files: Int, video: Bool) -> Bool {
            files > 1 ? self == .join : self != .join && (video || Self.forSound.contains(self))
        }
    }

    enum Failure: LocalizedError {
        case unreadable, protected, tooLong, noPart, noVideo, noSound, broken(String)
        var errorDescription: String? {
            switch self {
            case .unreadable: "This iPhone cannot read that file."
            case .protected: "That file is protected, so it cannot be converted."
            case .tooLong: "It is too long for 16 MB. Choose a shorter part."
            case .noPart: "The part you chose is not in it."
            case .noVideo: "There is no picture in that file."
            case .noSound: "There is no sound in that file."
            case .broken(let why): "It could not be converted. \(why)"
            }
        }
    }

    static let limit = 16_000_000

    private struct Piece { var asset: AVURLAsset; var video: AVAssetTrack?; var audio: AVAssetTrack?; var range: CMTimeRange }
    private struct Film {
        var asset: AVMutableComposition
        var picture: AVMutableVideoComposition?
        var size = CGSize.zero
        var rate = 30.0
        /// Bits per second of the picture as it came in, or nothing when that is unknown.
        var bits = 0.0
        var length: Double { asset.duration.seconds }
        var sound: Bool { !asset.tracks(withMediaType: .audio).isEmpty }
    }

    /// `folder` is this job's own. What is made is called "done" in it.
    @concurrent
    static func run(_ edit: Edit, _ files: [URL], from: Double? = nil, to: Double? = nil, kbps: Int = 0, in folder: URL, report: @escaping @Sendable (Double) -> Void = { _ in }) async throws -> URL {
        let stem = folder.appending(path: "done")
        var pieces: [Piece] = []
        for (i, f) in files.enumerated() { pieces.append(try await open(f, from, to, sound: edit.isSound, folder.appending(path: "in\(i)"))) }
        guard let first = pieces.first else { throw Failure.unreadable }
        let part = from != nil || to != nil
        switch edit {
        case .sound where first.audio == nil, .mp3 where first.audio == nil: throw Failure.noSound
        case .mute where first.video == nil, .gif where first.video == nil, .p720 where first.video == nil, .p480 where first.video == nil: throw Failure.noVideo
        case .join where pieces.contains { ($0.video == nil) != (first.video == nil) }: throw Failure.broken("Choose only videos or only sounds.")
        case .gif: return try await gif(first, stem.appendingPathExtension("gif"), report)
        case .mute where !part:
            // Nothing has to be encoded again, unless the kind of picture does not fit into an MP4.
            if let made = try? await Media.rewrite([first.asset], sound: false, mute: true, to: stem.appendingPathExtension("mp4")) { return made }
        default: break
        }
        if edit.isSound { for i in pieces.indices { pieces[i].video = nil } }
        if edit == .mute { for i in pieces.indices { pieces[i].audio = nil } }
        let short: Double = switch edit { case .p720: 720; case .p480: 480; default: 1080 }
        if edit == .small { return try await small(pieces, stem, report) }
        let film = try await compose(pieces, short: short, speed: edit.speed)
        if edit == .mp3 {
            let target = stem.appendingPathExtension("mp3")
            let name = files[0].deletingPathExtension().lastPathComponent
            try await MP3.encode(film.asset, to: target, kbps: kbps, tags: MP3.Tags(title: name), report)
            return target
        }
        let pixels = film.size.width * film.size.height * film.rate
        var bits = pixels * (edit == .p720 || edit == .p480 ? 0.11 : 0.15)
        if film.bits > 0 { bits = min(bits, max(film.bits * 1.2, pixels * 0.02)) }
        return try await encode(film, picture: bits, sound: 192_000, stem, report)
    }

    private static func small(_ pieces: [Piece], _ stem: URL, _ report: @escaping @Sendable (Double) -> Void) async throws -> URL {
        var share = 0.94
        for _ in 0..<5 {
            let length = pieces.reduce(0) { $0 + $1.range.duration.seconds }
            let total = Double(limit) * 8 * share / length
            let film: Film, made: URL
            if pieces.contains(where: { $0.video != nil }) {
                let sound: Double = pieces.allSatisfy { $0.audio == nil } ? 0 : total > 700_000 ? 128_000 : total > 250_000 ? 64_000 : 32_000
                var bits = total - sound
                guard bits >= 60_000 else { throw Failure.tooLong }
                film = try await compose(pieces, short: bits >= 1_400_000 ? 720 : bits >= 700_000 ? 480 : bits >= 300_000 ? 360 : bits >= 120_000 ? 240 : 144, top: bits >= 300_000 ? 30 : 15, speed: 1)
                bits = min(bits, 2_500_000)
                if film.bits > 0 { bits = min(bits, max(film.bits * 1.2, 200_000)) }
                made = try await encode(film, picture: bits, sound: sound, stem, report)
            } else {
                guard total >= 32_000 else { throw Failure.tooLong }
                film = try await compose(pieces, short: 0, speed: 1)
                made = try await encode(film, picture: 0, sound: min(total, 192_000), stem, report)
            }
            let size = try made.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? .max
            if size < limit { return made }
            share *= Double(limit) / Double(size) * 0.95
        }
        throw Failure.tooLong
    }

    // MARK: reading

    /// How long it is and whether it has a picture, or nothing when it cannot be read.
    @concurrent
    static func look(_ file: URL) async -> (length: Double, video: Bool)? {
        if (try? TransportStream.looksLikeOne(file)) == true, let d = try? TransportStream.demux(file) {
            let line = d.video.isEmpty ? d.audio : d.video
            guard let first = line.map(\.pts).min(), let last = line.map(\.pts).max() else { return nil }
            return (Double(last - first) / 90_000, !d.video.isEmpty)
        }
        let asset = AVURLAsset(url: file)
        guard let (readable, length, video, audio) = try? await (asset.load(.isReadable), asset.load(.duration).seconds, asset.loadTracks(withMediaType: .video), asset.loadTracks(withMediaType: .audio)),
            readable, !video.isEmpty || !audio.isEmpty, length.isFinite, length > 0 else { return nil }
        return (length, !video.isEmpty)
    }

    private static func open(_ file: URL, _ from: Double?, _ to: Double?, sound: Bool, _ stem: URL) async throws -> Piece {
        var f = file
        if try TransportStream.looksLikeOne(file) {
            f = stem.appendingPathExtension("mp4")
            try await TransportStream.remux(file, to: f)
        } else if ["mp4", "m4a", "mov", "m4v"].contains(file.pathExtension.lowercased()), try Media.fragmented(file) {
            let copy = stem.appendingPathExtension(file.pathExtension)
            try? FileManager.default.removeItem(at: copy)
            try FileManager.default.copyItem(at: file, to: copy)
            f = try await Media.rewrite([AVURLAsset(url: copy)], sound: try await AVURLAsset(url: copy).loadTracks(withMediaType: .video).isEmpty, to: stem.appendingPathExtension("whole.mp4"))
        }
        let asset = AVURLAsset(url: f, options: [AVURLAssetPreferPreciseDurationAndTimingKey: true])
        guard let (readable, closed, length) = try? await asset.load(.isReadable, .hasProtectedContent, .duration) else { throw Failure.unreadable }
        if closed { throw Failure.protected }
        let video = try await asset.loadTracks(withMediaType: .video).first, audio = try await asset.loadTracks(withMediaType: .audio).first
        guard readable, video != nil || audio != nil else { throw Failure.unreadable }
        // Sound is often a little longer than the picture.
        var range = try await (sound ? audio : video)?.load(.timeRange) ?? CMTimeRange(start: .zero, duration: length)
        let start = max(range.start, at(from ?? 0)), end = min(range.end, to.map(at) ?? range.end)
        guard (end - start).seconds >= 0.05 else { throw Failure.noPart }
        range = CMTimeRange(start: start, end: end)
        return Piece(asset: asset, video: video, audio: audio, range: range)
    }

    private static func at(_ seconds: Double) -> CMTime { CMTime(seconds: seconds, preferredTimescale: 90_000) }

    /// Puts the pieces one after the other, upright, all in the size of the first.
    private static func compose(_ pieces: [Piece], short: Double, top: Double = 60, speed: Double) async throws -> Film {
        var film = Film(asset: AVMutableComposition())
        let video = pieces[0].video == nil ? nil : film.asset.addMutableTrack(withMediaType: .video, preferredTrackID: kCMPersistentTrackID_Invalid)
        let audio = pieces.allSatisfy { $0.audio == nil } ? nil : film.asset.addMutableTrack(withMediaType: .audio, preferredTrackID: kCMPersistentTrackID_Invalid)
        var now = CMTime.zero, places: [(range: CMTimeRange, size: CGSize, turn: CGAffineTransform)] = []
        for p in pieces {
            if let t = p.video, let video {
                try video.insertTimeRange(p.range, of: t, at: now)
                let (size, turn, rate, bits) = try await t.load(.naturalSize, .preferredTransform, .nominalFrameRate, .estimatedDataRate)
                guard size.width >= 1, size.height >= 1 else { throw Failure.unreadable }
                if film.size == .zero {
                    let box = CGRect(origin: .zero, size: size).applying(turn)
                    let shrink = min(1, short / min(box.width, box.height))
                    film.size = CGSize(width: max(2, (box.width * shrink / 2).rounded() * 2), height: max(2, (box.height * shrink / 2).rounded() * 2))
                    let own = rate >= 1 ? Double(rate) : 30
                    film.rate = min(own * speed, max(30, min(own, 60)), top)
                }
                film.bits = max(film.bits, Double(bits) * max(1, speed))
                places.append((CMTimeRange(start: now, duration: p.range.duration), size, turn))
            }
            if let t = p.audio, let audio {
                let there = CMTimeRangeGetIntersection(try await t.load(.timeRange), otherRange: p.range)
                if there.duration > .zero { try audio.insertTimeRange(there, of: t, at: now + (there.start - p.range.start)) }
            }
            now = now + p.range.duration
        }
        let end = CMTimeMultiplyByFloat64(now, multiplier: 1 / speed)
        if speed != 1 { film.asset.scaleTimeRange(CMTimeRange(start: .zero, duration: now), toDuration: end) }
        if let audio, audio.timeRange.duration == .zero { film.asset.removeTrack(audio) }
        guard let video else { return film }
        let picture = AVMutableVideoComposition()
        picture.renderSize = film.size
        picture.frameDuration = CMTime(value: 1_000, timescale: CMTimeScale(film.rate * 1_000))
        picture.colorPrimaries = AVVideoColorPrimaries_ITU_R_709_2
        picture.colorTransferFunction = AVVideoTransferFunction_ITU_R_709_2
        picture.colorYCbCrMatrix = AVVideoYCbCrMatrix_ITU_R_709_2
        picture.instructions = places.enumerated().map { i, p in
            let start = CMTimeMultiplyByFloat64(p.range.start, multiplier: 1 / speed)
            let step = AVMutableVideoCompositionInstruction()
            step.timeRange = CMTimeRange(start: start, end: i == places.count - 1 ? max(end, film.asset.duration) : CMTimeMultiplyByFloat64(p.range.end, multiplier: 1 / speed))
            let layer = AVMutableVideoCompositionLayerInstruction(assetTrack: video)
            let box = CGRect(origin: .zero, size: p.size).applying(p.turn)
            let scale = min(film.size.width / box.width, film.size.height / box.height)
            layer.setTransform(
                p.turn.concatenating(CGAffineTransform(translationX: -box.minX, y: -box.minY)).concatenating(CGAffineTransform(scaleX: scale, y: scale))
                    .concatenating(CGAffineTransform(translationX: (film.size.width - box.width * scale) / 2, y: (film.size.height - box.height * scale) / 2)), at: start)
            step.layerInstructions = [layer]
            return step
        }
        film.picture = picture
        return film
    }

    // MARK: writing

    private static func encode(_ film: Film, picture: Double, sound: Double, _ stem: URL, _ report: @escaping @Sendable (Double) -> Void) async throws -> URL {
        let target = stem.appendingPathExtension(film.picture == nil ? "m4a" : "mp4")
        try? FileManager.default.removeItem(at: target)
        let reader = try AVAssetReader(asset: film.asset)
        let writer = try AVAssetWriter(outputURL: target, fileType: film.picture == nil ? .m4a : .mp4)
        writer.shouldOptimizeForNetworkUse = true
        var lines: [(out: AVAssetReaderOutput, into: AVAssetWriterInput)] = []
        if let p = film.picture {
            let out = AVAssetReaderVideoCompositionOutput(videoTracks: film.asset.tracks(withMediaType: .video), videoSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange])
            out.videoComposition = p
            out.alwaysCopiesSampleData = false
            lines.append((out, AVAssetWriterInput(mediaType: .video, outputSettings: [
                AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: film.size.width, AVVideoHeightKey: film.size.height,
                AVVideoColorPropertiesKey: [AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2, AVVideoTransferFunctionKey: AVVideoTransferFunction_ITU_R_709_2, AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2],
                AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: Int(picture), AVVideoMaxKeyFrameIntervalDurationKey: 3, AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel],
            ])))
        }
        if film.sound {
            let channels = sound > 48_000 ? 2 : 1
            let out = AVAssetReaderAudioMixOutput(audioTracks: film.asset.tracks(withMediaType: .audio), audioSettings: [
                AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 44_100, AVNumberOfChannelsKey: channels, AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
            ])
            out.audioTimePitchAlgorithm = .spectral
            out.alwaysCopiesSampleData = false
            lines.append((out, AVAssetWriterInput(mediaType: .audio, outputSettings: [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 44_100, AVNumberOfChannelsKey: channels, AVEncoderBitRateKey: Int(sound)])))
        }
        guard !lines.isEmpty else { throw Failure.unreadable }
        for (out, into) in lines {
            guard reader.canAdd(out), writer.canAdd(into) else { throw Failure.unreadable }
            into.expectsMediaDataInRealTime = false
            reader.add(out)
            writer.add(into)
        }
        guard reader.startReading() else { throw Failure.broken(reader.error?.localizedDescription ?? "") }
        guard writer.startWriting() else { throw Failure.broken(writer.error?.localizedDescription ?? "") }
        writer.startSession(atSourceTime: .zero)
        let length = film.length
        var open = Set(lines.indices), shown = 0.0
        do {
            while !open.isEmpty {
                var moved = false
                for i in open {
                    while lines[i].into.isReadyForMoreMediaData {
                        try Task.checkCancellation()
                        moved = true
                        guard let all = lines[i].out.copyNextSampleBuffer() else {
                            guard reader.status != .failed else { throw reader.error ?? Failure.broken("") }
                            lines[i].into.markAsFinished()
                            open.remove(i)
                            break
                        }
                        let s = lines[i].into.mediaType == .audio ? before(length, all) : all
                        guard let s else { continue }
                        guard lines[i].into.append(s) else { throw writer.error ?? Failure.broken("") }
                        let share = CMSampleBufferGetPresentationTimeStamp(s).seconds / length
                        if i == 0, share - shown > 0.01 { shown = share; report(min(share, 1)) }
                    }
                }
                guard writer.status == .writing else { throw writer.error ?? Failure.broken("") }
                if !moved { try await Task.sleep(for: .milliseconds(3)) }
            }
        } catch {
            reader.cancelReading()
            writer.cancelWriting()
            throw error
        }
        writer.endSession(atSourceTime: film.asset.duration)
        await writer.finishWriting()
        guard writer.status == .completed else { throw writer.error ?? Failure.broken("") }
        let made = AVURLAsset(url: target)
        let count = try await made.loadTracks(withMediaType: .video).count + made.loadTracks(withMediaType: .audio).count
        guard count == lines.count, try await made.load(.isPlayable) else { throw Failure.broken("") }
        return target
    }

    /// Stretched sound goes on for a moment after the end.
    private static func before(_ end: Double, _ s: CMSampleBuffer) -> CMSampleBuffer? {
        let count = CMSampleBufferGetNumSamples(s), left = Int(((end - CMSampleBufferGetPresentationTimeStamp(s).seconds) * 44_100).rounded())
        if left >= count { return s }
        guard left > 0 else { return nil }
        var part: CMSampleBuffer?
        CMSampleBufferCopySampleBufferForRange(allocator: nil, sampleBuffer: s, sampleRange: CFRange(location: 0, length: left), sampleBufferOut: &part)
        return part
    }

    private static func gif(_ piece: Piece, _ target: URL, _ report: @escaping @Sendable (Double) -> Void) async throws -> URL {
        let count = max(1, Int((min(piece.range.duration.seconds, 10) * 12).rounded(.down)))
        // Some films have no picture at the very start or end; then the nearest one is taken.
        let exact = AVAssetImageGenerator(asset: piece.asset), near = AVAssetImageGenerator(asset: piece.asset)
        for g in [exact, near] {
            g.appliesPreferredTrackTransform = true
            g.maximumSize = CGSize(width: 480, height: 480)
        }
        exact.requestedTimeToleranceBefore = .zero
        exact.requestedTimeToleranceAfter = .zero
        try? FileManager.default.removeItem(at: target)
        guard let out = CGImageDestinationCreateWithURL(target as CFURL, UTType.gif.identifier as CFString, count, nil) else { throw Failure.broken("") }
        CGImageDestinationSetProperties(out, [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFLoopCount: 0]] as CFDictionary)
        for n in 0..<count {
            try Task.checkCancellation()
            let when = piece.range.start + at(Double(n) / 12)
            var image = try? await exact.image(at: when).image
            if image == nil { image = try await near.image(at: when).image }
            guard let image else { throw Failure.broken("") }
            // GIF counts in hundredths of a second, so one picture in three lasts a little longer.
            let delay = (Double(n + 1) / 0.12).rounded() / 100 - (Double(n) / 0.12).rounded() / 100
            CGImageDestinationAddImage(out, image, [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFUnclampedDelayTime: delay, kCGImagePropertyGIFDelayTime: delay]] as CFDictionary)
            report(Double(n + 1) / Double(count))
        }
        guard CGImageDestinationFinalize(out) else { throw Failure.broken("") }
        return target
    }
}

/// "1:05" or "65" or "0:01:05.5" in seconds.
nonisolated func seconds(_ text: String) -> Double? {
    guard let m = text.trimmingCharacters(in: .whitespaces).wholeMatch(of: /(?:(?:([0-9]{1,2}):)?([0-9]{1,3}):)?([0-9]{1,5}(?:[.,][0-9]{1,3})?)/) else { return nil }
    let s = Double(m.3.replacing(",", with: ".")) ?? 0, minutes = m.2.flatMap { Double($0) }
    if minutes != nil, s >= 60 { return nil }
    if m.1 != nil, let minutes, minutes >= 60 { return nil }
    return (m.1.flatMap { Double($0) } ?? 0) * 3_600 + (minutes ?? 0) * 60 + s
}

nonisolated func clock(_ seconds: Double) -> String {
    let t = Int(seconds), s = t % 60 < 10 ? "0\(t % 60)" : "\(t % 60)"
    return t < 3_600 ? "\(t / 60):\(s)" : "\(t / 3_600):\(t / 60 % 60 < 10 ? "0" : "")\(t / 60 % 60):\(s)"
}
