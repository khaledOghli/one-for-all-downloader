import SwiftUI

/// How a download is to be done beyond its quality.
nonisolated struct Plan: Codable, Equatable, Sendable {
    /// Nothing means at once.
    var start: Date?
    var every = Every.none
    /// As in "1-10,15,20-". Empty means all.
    var items = ""
    var skip = false
}

/// Time between the videos of a playlist.
nonisolated enum Every: Int, CaseIterable, Identifiable, Codable, Sendable {
    case none = 0, hour = 1, hours = 6, day = 24
    var id: Self { self }
    var name: String {
        switch self {
        case .none: "All at once"
        case .hour: "1 hour"
        case .hours: "6 hours"
        case .day: "Day"
        }
    }

    /// When each of `count` videos starts. A day keeps the time of day when clocks change.
    func times(_ count: Int, from first: Date, calendar: Calendar = .current) -> [Date] {
        (0..<max(0, count)).map { n in
            switch self {
            case .none: first
            case .day: calendar.date(byAdding: .day, value: n, to: first) ?? first.addingTimeInterval(Double(n) * 86_400)
            default: first.addingTimeInterval(Double(n * rawValue) * 3_600)
            }
        }
    }
}

nonisolated enum When: CaseIterable, Identifiable, Sendable {
    case now, hour, tonight, date
    var id: Self { self }
    var name: String {
        switch self {
        case .now: "Now"
        case .hour: "In 1 hour"
        case .tonight: "Tonight (01:00)"
        case .date: "Pick date and time"
        }
    }

    func start(_ picked: Date, now: Date = .now, calendar: Calendar = .current) -> Date? {
        switch self {
        case .now: nil
        case .hour: now.addingTimeInterval(3_600)
        case .tonight: calendar.nextDate(after: now, matching: DateComponents(hour: 1, minute: 0, second: 0), matchingPolicy: .nextTime)
        case .date: picked > now ? picked : nil
        }
    }
}

/// "Tue 01:00", and the date when that would be unclear.
nonisolated func moment(_ d: Date, now: Date = .now) -> String {
    d.timeIntervalSince(now) < 6 * 86_400 ? d.formatted(.dateTime.weekday(.abbreviated).hour().minute()) : d.formatted(.dateTime.day().month(.abbreviated).hour().minute())
}

/// What was typed as parts of a playlist in the form the engine takes, or nothing when
/// it makes no sense. Empty text means all of it.
nonisolated func parts(of text: String) -> String? {
    if text.allSatisfy(\.isWhitespace) { return "" }
    var out: [String] = []
    for piece in text.split(separator: ",", omittingEmptySubsequences: false) {
        guard let m = piece.wholeMatch(of: /\s*([0-9]{1,5})\s*(?:(-)\s*([0-9]{1,5})?\s*)?/), let from = Int(m.1), from > 0 else { return nil }
        if let last = m.3 {
            guard let to = Int(last), to >= from else { return nil }
            out.append("\(from)-\(to)")
        } else {
            out.append(m.2 == nil ? "\(from)" : "\(from)-")
        }
    }
    return out.count <= 100 ? out.joined(separator: ",") : nil
}

/// What the person has set in the sheet so far.
struct Draft {
    var when = When.now
    var date = Date.now.addingTimeInterval(7_200)
    var list = false
    var every = Every.none
    var items = ""
    var skip = false

    init(_ url: URL? = nil) { list = url.map(isList) ?? false }

    var fine: Bool { !list || parts(of: items) != nil }
    func plan(now: Date = .now) -> Plan {
        Plan(start: when.start(date, now: now), every: list ? every : .none, items: list ? parts(of: items) ?? "" : "", skip: list && skip)
    }
}

struct Options: View {
    @Binding var draft: Draft
    let mayBeList: Bool

    var body: some View {
        VStack(spacing: 0) {
            line("When") { Picker("When", selection: $draft.when) { ForEach(When.allCases) { Text($0.name).tag($0) } }.accessibilityIdentifier("when") }
            if draft.when == .date { line("Start") { DatePicker("Start", selection: $draft.date, in: Date.now...).labelsHidden().fixedSize().tint(Color.stored) } }
            if mayBeList {
                toggle("The whole playlist", $draft.list)
                if draft.list {
                    if !draft.fine { Text("Write it like 1-10, 15, 20-").font(.footnote).foregroundStyle(.red).frame(maxWidth: .infinity, alignment: .trailing).padding(.top, 4) }
                    line("Which ones") {
                        TextField("All, or 1-10, 15, 20-", text: $draft.items)
                            .multilineTextAlignment(.trailing).keyboardType(.numbersAndPunctuation).autocorrectionDisabled().submitLabel(.done)
                            .accessibilityIdentifier("items")
                    }
                    toggle("Skip what I already saved", $draft.skip)
                    line("One every") { Picker("One every", selection: $draft.every) { ForEach(Every.allCases) { Text($0.name).tag($0) } }.accessibilityIdentifier("every") }
                }
            }
        }
        .tint(Color.stored)
        .padding(.horizontal, 16).background(Color.card, in: .rect(cornerRadius: 12))
    }

    private func line(_ name: String, @ViewBuilder _ value: () -> some View) -> some View {
        HStack { Text(name).layoutPriority(1); Spacer(); value().labelsHidden() }.frame(minHeight: 50)
    }
    private func toggle(_ name: String, _ on: Binding<Bool>) -> some View { Toggle(name, isOn: on).frame(minHeight: 50) }
}
