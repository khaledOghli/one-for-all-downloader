import SwiftUI

extension Safety.Level {
    var color: Color {
        switch self {
        case .safe: .stored
        case .careful: .orange
        case .danger: .red
        }
    }
    var symbol: String {
        switch self {
        case .safe: "checkmark.shield.fill"
        case .careful: "exclamationmark.shield.fill"
        case .danger: "xmark.shield.fill"
        }
    }
}

/// What the check found, in a box of its colour.
struct Verdict: View {
    let report: Safety.Report
    /// Before downloading only the name is known.
    var early = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(report.level.name, systemImage: report.level.symbol).font(.headline).foregroundStyle(report.level.color)
            ForEach(report.reasons, id: \.self) { Text($0).font(.subheadline) }
            ForEach(report.notes, id: \.self) { Text($0).font(.footnote).foregroundStyle(Color.quiet) }
            if early { Text("The file itself is checked when it has arrived.").font(.footnote).foregroundStyle(Color.quiet) }
        }
        .padding(14).frame(maxWidth: .infinity, alignment: .leading)
        .background(report.level.color.opacity(0.1), in: .rect(cornerRadius: 14))
        .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(report.level.color.opacity(0.4), lineWidth: 1) }
        .accessibilityElement(children: .combine)
    }
}

/// The reasons, the fingerprint, and a way to look the fingerprint up.
struct AboutFile: View {
    let job: Job
    let report: Safety.Report
    @Environment(\.dismiss) private var dismiss
    @Environment(\.openURL) private var open

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Text(job.title).font(.headline).lineLimit(3)
                    if !report.kind.isEmpty { LabeledContent("What it really is", value: report.kind).font(.subheadline) }
                    Verdict(report: report)
                    if let hash = report.sha256 {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("Fingerprint (SHA-256)").font(.subheadline.weight(.semibold))
                            Text(hash).font(.footnote.monospaced()).textSelection(.enabled).foregroundStyle(Color.quiet)
                            if let url = report.lookUp {
                                Button { open(url) } label: { Label("Look it up on VirusTotal", systemImage: "magnifyingglass").frame(maxWidth: .infinity, minHeight: 48) }
                                    .buttonStyle(.plain).background(Color.tint, in: .rect(cornerRadius: 12)).foregroundStyle(Color.stored)
                                Text("Opens VirusTotal in the browser with only this fingerprint, never the file. It knows files that someone checked before.").font(.footnote).foregroundStyle(Color.quiet)
                            }
                        }
                    }
                    Text("No check can promise a file is harmless. Open programs only from people and sites you trust.").font(.footnote).foregroundStyle(Color.quiet)
                }
                .padding(20)
            }
            .background(Color.ground.ignoresSafeArea())
            .foregroundStyle(Color.ink)
            .navigationTitle("About this file").navigationBarTitleDisplayMode(.inline)
            .toolbar { Button("Done") { dismiss() } }
        }
        .tint(Color.stored)
    }
}

/// An icon for a file by what it is.
func fileIcon(_ name: String) -> String {
    let e = Safety.ext(name)
    if Safety.archives.contains(e) { return "doc.zipper" }
    if Safety.programs.contains(e) { return "app.badge" }
    if ["pdf", "doc", "docx", "txt", "rtf", "odt", "epub"].contains(e) { return "doc.text" }
    if ["jpg", "jpeg", "png", "gif", "webp", "heic", "bmp", "tif", "tiff", "svg"].contains(e) { return "photo" }
    return "doc"
}
