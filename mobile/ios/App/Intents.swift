import AppIntents

enum Quality: String, AppEnum {
    case best, p720, p480, m4a, mp3
    nonisolated static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Quality")
    nonisolated static let caseDisplayRepresentations: [Quality: DisplayRepresentation] = [.best: "Best, up to 1080p", .p720: "720p", .p480: "480p", .m4a: "M4A, only sound", .mp3: "MP3, only sound"]
}

struct NoLink: Error, CustomLocalizedStringResourceConvertible {
    nonisolated var localizedStringResource: LocalizedStringResource { "That is not a link" }
}

struct DownloadCopied: AppIntent {
    nonisolated static let title: LocalizedStringResource = "Download copied link"
    nonisolated static let description = IntentDescription("Opens One for All and downloads the link you copied.")
    nonisolated static let openAppWhenRun = true

    @MainActor func perform() async throws -> some IntentResult {
        Downloads.shared.copied()
        return .result()
    }
}

struct DownloadLink: AppIntent {
    nonisolated static let title: LocalizedStringResource = "Download link"
    nonisolated static let description = IntentDescription("Opens One for All and downloads a link.")
    nonisolated static let openAppWhenRun = true
    nonisolated static var parameterSummary: some ParameterSummary { Summary("Download \(\.$link) in \(\.$quality)") }

    @Parameter(title: "Link") var link: URL
    @Parameter(title: "Quality", default: .best) var quality: Quality

    @MainActor func perform() async throws -> some IntentResult {
        guard isWeb(link) else { throw NoLink() }
        Downloads.shared.add(Pending(url: link, title: "", choice: Choice(rawValue: quality.rawValue) ?? .best))
        return .result()
    }
}

struct Shortcuts: AppShortcutsProvider {
    nonisolated static var appShortcuts: [AppShortcut] {
        AppShortcut(intent: DownloadCopied(), phrases: ["Download copied link with \(.applicationName)", "Download the link I copied with \(.applicationName)"], shortTitle: "Download copied link", systemImageName: "doc.on.clipboard")
        AppShortcut(intent: DownloadLink(), phrases: ["Download link with \(.applicationName)", "Download with \(.applicationName)"], shortTitle: "Download link", systemImageName: "arrow.down.circle")
    }
}
