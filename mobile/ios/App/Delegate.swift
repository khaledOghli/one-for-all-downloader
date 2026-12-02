import BackgroundTasks
import UIKit

/// What iOS only tells an app's delegate: time in the background and quick actions.
final class Delegate: NSObject, UIApplicationDelegate {
    func application(_ application: UIApplication, didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        // iOS calls this on a thread of its own.
        let begin: @Sendable (BGTask) -> Void = { task in
            nonisolated(unsafe) let task = task
            let work = Task { @MainActor in
                await Downloads.shared.workThrough()
                task.setTaskCompleted(success: !Task.isCancelled)
            }
            task.expirationHandler = { @Sendable in work.cancel() }
        }
        BGTaskScheduler.shared.register(forTaskWithIdentifier: Downloads.later, using: nil, launchHandler: begin)
        return true
    }

    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        if options.shortcutItem?.type == "copied" { Downloads.shared.copied() }
        let c = UISceneConfiguration(name: nil, sessionRole: session.role)
        c.delegateClass = SceneDelegate.self
        return c
    }
}

final class SceneDelegate: NSObject, UIWindowSceneDelegate {
    func windowScene(_ windowScene: UIWindowScene, performActionFor item: UIApplicationShortcutItem) async -> Bool {
        if item.type == "copied" { Downloads.shared.copied() }
        return item.type == "copied"
    }
}
