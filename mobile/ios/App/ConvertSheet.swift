import AVFoundation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// A video or sound the person chose, copied into the inbox.
struct Chosen: Identifiable, Equatable {
    let file: URL
    var length = 0.0
    var video = false
    var id: URL { file }
    var name: String { file.deletingPathExtension().lastPathComponent }
    var inInbox: String { file.pathComponents.suffix(2).joined(separator: "/") }
}

nonisolated struct Film: Transferable {
    let file: URL
    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(importedContentType: .movie) { try Film(file: take(in: $0.file)) }
    }

    static func take(in file: URL) throws -> URL {
        let folder = Downloads.inbox.appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let target = folder.appending(path: file.lastPathComponent)
        try FileManager.default.copyItem(at: file, to: target)
        return target
    }
}

struct ConvertSheet: View {
    let model: Downloads
    @State private var chosen: [Chosen] = []
    @State private var picked: [PhotosPickerItem] = []
    @State private var gallery = false
    @State private var files = false
    @State private var busy = false
    @State private var trouble = ""
    @State private var edit = Convert.Edit.p720
    @State private var from = ""
    @State private var to = ""
    @State private var photos = false
    @State private var kept = false
    @Environment(\.dismiss) private var dismiss
    private let grid = [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)]

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    ForEach(chosen) { c in
                        HStack(spacing: 8) {
                            Label("\(c.name), \(clock(c.length))", systemImage: c.video ? "film" : "waveform").lineLimit(1).truncationMode(.middle)
                            Spacer()
                            Button { drop(c) } label: { Image(systemName: "xmark").font(.footnote.weight(.semibold)).frame(minWidth: 44, minHeight: 44) }.accessibilityLabel("Remove").foregroundStyle(Color.quiet)
                        }
                        .padding(.leading, 16).background(Color.card, in: .rect(cornerRadius: 14))
                    }
                    if busy { HStack(spacing: 10) { ProgressView(); Text("Copying").foregroundStyle(Color.quiet) } }
                    if !trouble.isEmpty { Text(trouble).foregroundStyle(.red) }
                    HStack(spacing: 8) {
                        Button { gallery = true } label: { source("From Photos", "photo.on.rectangle") }
                        Button { files = true } label: { source("From Files", "folder") }
                    }
                    if chosen.isEmpty { Text("Choose a video or a sound. Choose several to join them into one, in the order of the list.").font(.subheadline).foregroundStyle(Color.quiet) } else { what }
                }
                .padding(16).buttonStyle(.plain)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(Color.ground.ignoresSafeArea()).foregroundStyle(Color.ink)
            .navigationTitle("Convert").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
            }
            .safeAreaInset(edge: .bottom) {
                if !chosen.isEmpty {
                    Button(action: start) { Text("Convert").font(.headline).frame(maxWidth: .infinity, minHeight: 54).contentShape(.rect) }
                        .background(Color.signal, in: .rect(cornerRadius: 14)).foregroundStyle(Color.onSignal).buttonStyle(.plain)
                        .disabled(!fine).opacity(fine ? 1 : 0.4).padding(.horizontal, 16).padding(.vertical, 8).background(Color.ground)
                }
            }
        }
        .onAppear {
            photos = model.shelf.photos
            arrived()
        }
        .onChange(of: model.films) { arrived() }
        .onChange(of: picked) {
            let items = picked
            guard !items.isEmpty else { return }
            picked = []
            Task { await take { for i in items { guard let f = try await i.loadTransferable(type: Film.self) else { throw Convert.Failure.unreadable }; try await add(f.file) } } }
        }
        .photosPicker(isPresented: $gallery, selection: $picked, maxSelectionCount: 20, matching: .videos, preferredItemEncoding: .current)
        .fileImporter(isPresented: $files, allowedContentTypes: [.movie, .audio, .mpeg2TransportStream], allowsMultipleSelection: true) { result in
            guard let urls = try? result.get() else { return }
            Task { await take { for u in urls { try await add(try await Self.copy(u)) } } }
        }
        .onDisappear { if !kept { chosen.forEach(discard) } }
    }

    @ViewBuilder private var what: some View {
        LazyVGrid(columns: grid, spacing: 8) {
            ForEach(offered) { e in
                Button { edit = e } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(e.name).font(.headline)
                        Text(e.note).font(.footnote).foregroundStyle(Color.quiet)
                    }
                    .frame(maxWidth: .infinity, minHeight: 58, alignment: .leading).padding(.horizontal, 16)
                    .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(e == edit ? Color.stored : Color.line, lineWidth: e == edit ? 2.5 : 1.5) }
                    .contentShape(.rect)
                }
                .accessibilityIdentifier("edit-\(e.rawValue)").accessibilityAddTraits(e == edit ? .isSelected : [])
            }
        }
        VStack(spacing: 0) {
            if chosen.count == 1 {
                if let why = partTrouble { Text(why).font(.footnote).foregroundStyle(.red).frame(maxWidth: .infinity, alignment: .leading).padding(.top, 10) }
                time("From", "the start", $from)
                time("To", edit == .gif ? "10 seconds later" : "the end", $to)
            }
            if chosen.contains(where: \.video), !edit.isSound { Toggle("Put it into Photos", isOn: $photos).frame(minHeight: 50).tint(Color.stored) }
        }
        .padding(.horizontal, 16).background(Color.card, in: .rect(cornerRadius: 14))
    }

    private var offered: [Convert.Edit] { Convert.Edit.allCases.filter { $0.offered(files: chosen.count, video: chosen.contains(where: \.video)) } }
    private var part: (from: Double?, to: Double?)? {
        if chosen.count > 1 { return (nil, nil) }
        let a = seconds(from), b = seconds(to)
        if (a == nil && !from.isEmpty) || (b == nil && !to.isEmpty) { return nil }
        guard (a ?? 0) < (b ?? .infinity), (a ?? 0) < (chosen.first?.length ?? 0) else { return nil }
        return (a, b)
    }
    private var partTrouble: String? {
        if part == nil { return "Write times like 1:05. They must lie within \(clock(chosen.first?.length ?? 0))." }
        return edit == .cut && from.isEmpty && to.isEmpty ? "Say from when or to when." : nil
    }
    private var fine: Bool { !busy && offered.contains(edit) && (chosen.count > 1 || partTrouble == nil) }

    private func time(_ name: String, _ none: String, _ text: Binding<String>) -> some View {
        HStack {
            Text(name)
            Spacer()
            TextField(none, text: text).multilineTextAlignment(.trailing).keyboardType(.numbersAndPunctuation).autocorrectionDisabled().submitLabel(.done).accessibilityIdentifier(name.lowercased())
        }
        .frame(minHeight: 50)
    }
    private func source(_ name: String, _ icon: String) -> some View {
        Label(name, systemImage: icon).font(.headline).frame(maxWidth: .infinity, minHeight: 54)
            .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(Color.line, lineWidth: 1.5) }.contentShape(.rect)
    }

    private func start() {
        guard fine, let part, let first = chosen.first else { return }
        kept = true
        model.convert(Job.Change(edit: edit, files: chosen.map(\.inInbox), from: part.from, to: part.to, photos: photos && !edit.isSound), title: "\(first.name) (\(edit.name))")
        dismiss()
    }

    private func arrived() {
        let new = model.films
        guard !new.isEmpty else { return }
        model.films = []
        Task { await take { for f in new { try await add(f) } } }
    }

    private func take(_ body: () async throws -> Void) async {
        busy = true
        trouble = ""
        do { try await body() } catch { trouble = (error as? Convert.Failure)?.localizedDescription ?? "It could not be read. \(error.localizedDescription)" }
        busy = false
    }

    private func add(_ file: URL) async throws {
        guard let c = await Convert.look(file) else {
            try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
            throw Convert.Failure.unreadable
        }
        chosen.append(Chosen(file: file, length: c.length, video: c.video))
        if !offered.contains(edit) { edit = offered.first ?? edit }
    }
    private func drop(_ c: Chosen) {
        chosen.removeAll { $0 == c }
        discard(c)
        if !offered.contains(edit) { edit = offered.first ?? edit }
    }
    private func discard(_ c: Chosen) { try? FileManager.default.removeItem(at: c.file.deletingLastPathComponent()) }

    @concurrent nonisolated private static func copy(_ file: URL) async throws -> URL {
        let may = file.startAccessingSecurityScopedResource()
        defer { if may { file.stopAccessingSecurityScopedResource() } }
        return try Film.take(in: file)
    }
}
