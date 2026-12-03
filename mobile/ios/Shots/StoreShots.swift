import XCTest

/// The App Store screenshots, taken in the real app: `./shots.sh` runs this on a 6.9-inch
/// iPhone and a 13-inch iPad. Only links that anyone may share: Blender's open movies
/// (Creative Commons) and their PDF, and the free 7-Zip installer (to show what a program looks like).
final class StoreShots: XCTestCase {
    @MainActor func testStoreScreenshots() {
        continueAfterFailure = false
        Shooter(test: self).run()
    }
}

@MainActor
private struct Shooter {
    let test: XCTestCase
    private let app = XCUIApplication()
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    func run() {
        app.launchArguments += ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
        app.launch()
        XCTAssertTrue(field.waitForExistence(timeout: 20))
        shot("1-start")

        // A video page: every quality it has, with sizes.
        ask("https://video.blender.org/w/8B5QmoLSS3mWJ4fmZZu3Ye") // Spring, Blender open movie, CC BY
        XCTAssertTrue(button.waitForExistence(timeout: 90))
        sleep(6) // the film's picture
        shot("2-quality")
        button.tap()
        allowAlerts()

        // Plain files.
        for link in ["https://download.blender.org/documentation/BlenderHotkeyReference.pdf",
                     "https://download.blender.org/durian/trailer/sintel_trailer-480p.mp4"] {
            ask(link)
            XCTAssertTrue(button.waitForExistence(timeout: 60))
            button.tap()
            allowAlerts()
        }

        // A program: shown plainly before it is kept.
        ask("https://www.7-zip.org/a/7z2409-x64.exe")
        XCTAssertTrue(button.waitForExistence(timeout: 60))
        shot("4-checked")
        button.tap()
        allowAlerts()

        // A large one, still arriving when the list is shown.
        ask("https://download.blender.org/demo/movies/ToS/tears_of_steel_720p.mov")
        XCTAssertTrue(button.waitForExistence(timeout: 60))
        button.tap()
        allowAlerts()

        // Wait until the four small ones are saved; the large one is still arriving.
        let deadline = Date.now.addingTimeInterval(420)
        while Date.now < deadline, savedCount < 4 {
            allowAlerts()
            sleep(3)
        }
        XCTAssertGreaterThanOrEqual(savedCount, 4)
        sleep(3)
        shot("3-list")

        app.buttons["Settings"].firstMatch.tap()
        sleep(2)
        shot("5-settings")
    }

    private var field: XCUIElement { app.textFields["link"] }
    /// The "Saved" heading reads "Saved" and the number of rows under it.
    private var savedCount: Int {
        let heading = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH 'Saved'")).firstMatch
        guard heading.exists else { return 0 }
        return Int(heading.label.filter(\.isNumber)) ?? 0
    }
    private var button: XCUIElement { app.buttons["download"] }

    private func ask(_ link: String) {
        allowAlerts()
        field.tap()
        field.typeText(link + "\n")
    }

    /// iOS asks about notifications and Photos once.
    private func allowAlerts() {
        for name in ["Allow", "Allow Full Access", "Allow Access to All Photos", "OK"] {
            let b = springboard.buttons[name]
            if b.waitForExistence(timeout: 1) { b.tap() }
        }
    }

    private func shot(_ name: String) {
        let a = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        a.name = name
        a.lifetime = .keepAlways
        test.add(a)
    }
}
