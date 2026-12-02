import SwiftUI

nonisolated extension Color {
    static let ground = Color(light: 0xF2F5F3, dark: 0x0C1311)
    static let card = Color(light: 0xFFFFFF, dark: 0x141D1A)
    static let ink = Color(light: 0x10231E, dark: 0xE9F1ED)
    static let quiet = Color(light: 0x536761, dark: 0x9DB2AA)
    static let line = Color(light: 0xD5DED9, dark: 0x2A3833)
    static let tint = Color(light: 0xE2F1EB, dark: 0x16302A)
    static let stored = Color(light: 0x14705A, dark: 0x5FD0AE)
    static let signal = Color(light: 0xFFC53D, dark: 0xFFC53D)
    static let onSignal = Color(light: 0x1D1600, dark: 0x1D1600)

    private init(light: UInt32, dark: UInt32) {
        @Sendable nonisolated func c(_ v: UInt32) -> UIColor { UIColor(red: CGFloat(v >> 16 & 255) / 255, green: CGFloat(v >> 8 & 255) / 255, blue: CGFloat(v & 255) / 255, alpha: 1) }
        // SwiftUI may ask for it from the thread it draws on.
        self.init(uiColor: UIColor { @Sendable in $0.userInterfaceStyle == .dark ? c(dark) : c(light) })
    }
}

struct ChoiceButton: View {
    let choice: Choice
    let main: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 2) {
                Text(choice.name).font(.headline)
                Text(choice.note).font(.footnote).foregroundStyle(main ? Color.onSignal : Color.quiet)
            }
            .frame(maxWidth: .infinity, minHeight: 58, alignment: .leading)
            .padding(.horizontal, 16)
            .background(main ? Color.signal : Color.clear, in: .rect(cornerRadius: 14))
            .overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(main ? Color.signal : Color.line, lineWidth: 1) }
            .foregroundStyle(main ? Color.onSignal : Color.ink)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("choice-\(choice.rawValue)")
    }
}

struct Choices: View {
    let usual: Choice
    let pick: (Choice) -> Void
    private let grid = [GridItem(.flexible(), spacing: 8), GridItem(.flexible(), spacing: 8)]

    var body: some View {
        VStack(spacing: 8) {
            button(.best)
            LazyVGrid(columns: grid, spacing: 8) { ForEach(Choice.allCases.dropFirst()) { button($0) } }
        }
    }

    private func button(_ c: Choice) -> some View { ChoiceButton(choice: c, main: c == usual) { pick(c) } }
}
