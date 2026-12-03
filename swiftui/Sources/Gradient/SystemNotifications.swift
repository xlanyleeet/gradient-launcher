import AppKit
import Foundation
import UserNotifications

@MainActor
enum SystemNotifications {
    private static var requestedAuth = false

    private static var isAppBundle: Bool {
        Bundle.main.bundleURL.pathExtension.lowercased() == "app"
    }

    static func notify(title: String, body: String) {
        guard isAppBundle, !NSApp.isActive else { return }
        let center = UNUserNotificationCenter.current()
        if !requestedAuth {
            requestedAuth = true
            center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
                guard granted else { return }
                Task { @MainActor in
                    post(center: center, title: title, body: body)
                }
            }
            return
        }
        center.getNotificationSettings { settings in
            guard settings.authorizationStatus == .authorized
                    || settings.authorizationStatus == .provisional else { return }
            Task { @MainActor in
                post(center: center, title: title, body: body)
            }
        }
    }

    private static func post(center: UNUserNotificationCenter, title: String, body: String) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        let request = UNNotificationRequest(
            identifier: UUID().uuidString,
            content: content,
            trigger: nil
        )
        center.add(request)
    }
}
