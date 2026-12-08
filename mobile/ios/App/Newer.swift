import Foundation
import Observation
import os

/// A newer version on the website. The website keeps one small file naming the newest version;
/// it is read once a day and nothing about the person is sent.
@Observable final class Newer {
    static let shared = Newer()

    struct Offer: Equatable { let version: String; let page: URL }

    /// The newer version, until it is put off.
    private(set) var offer: Offer?

    private static let latest = URL(string: "https://one-for-all-app.vercel.app/latest.json")!
    private static let site = "https://one-for-all-app.vercel.app/"
    private let defaults = UserDefaults.standard
    private let log = Logger(subsystem: "dev.oneforall.app", category: "newer")

    private init() {}

    func look() async {
        // What was found last time shows at once, also without a connection.
        show(defaults.string(forKey: "newer.version"), defaults.string(forKey: "newer.page"))
        guard Date.now.timeIntervalSince1970 - defaults.double(forKey: "newer.checked") > 86_400 else { return }
        struct Latest: Decodable { let version: String; let page: String }
        do {
            var request = URLRequest(url: Self.latest, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 20)
            request.setValue("application/json", forHTTPHeaderField: "Accept")
            let (data, _) = try await URLSession.shared.data(for: request)
            let found = try JSONDecoder().decode(Latest.self, from: data)
            let page = found.page.hasPrefix(Self.site) ? found.page : Self.site
            defaults.set(found.version, forKey: "newer.version")
            defaults.set(page, forKey: "newer.page")
            defaults.set(Date.now.timeIntervalSince1970, forKey: "newer.checked")
            show(found.version, page)
        } catch {
            log.info("no newer version: \(error.localizedDescription, privacy: .public)")
        }
    }

    func later() {
        if let offer { defaults.set(offer.version, forKey: "newer.later") }
        offer = nil
    }

    private func show(_ version: String?, _ page: String?) {
        let current = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
        guard let version, let page, let url = URL(string: page), Self.isNewer(version, than: current), defaults.string(forKey: "newer.later") != version else { offer = nil; return }
        offer = Offer(version: version, page: url)
    }

    /// 1.10 is newer than 1.9, and 1.1 equals 1.1.0.
    nonisolated static func isNewer(_ candidate: String, than current: String) -> Bool {
        func parts(_ v: String) -> [Int]? {
            let numbers = v.trimmingCharacters(in: .whitespaces).trimmingPrefix("v").split(separator: ".").map { Int($0) }
            return numbers.contains(nil) ? nil : numbers.compactMap(\.self)
        }
        guard let a = parts(candidate), let b = parts(current) else { return false }
        for i in 0..<max(a.count, b.count) {
            let x = i < a.count ? a[i] : 0, y = i < b.count ? b[i] : 0
            if x != y { return x > y }
        }
        return false
    }
}
