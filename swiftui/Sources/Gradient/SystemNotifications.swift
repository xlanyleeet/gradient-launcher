import AppKit
import Foundation
@preconcurrency import UserNotifications

@MainActor
enum SystemNotifications {
    private static var requestedAuth = false
    private static var isAuthorizing = false
    private static var pendingNotifications: [(title: String, body: String)] = []

    private static var isAppBundle: Bool {
        Bundle.main.bundleURL.pathExtension.lowercased() == "app"
    }

    static func notify(title: String, body: String) {
        guard isAppBundle, !NSApp.isActive else { return }
        let center = UNUserNotificationCenter.current()
        if !requestedAuth {
            requestedAuth = true
            isAuthorizing = true
            pendingNotifications.append((title, body))
            center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
                Task { @MainActor in
                    isAuthorizing = false
                    let queued = pendingNotifications
                    pendingNotifications.removeAll()
                    guard granted else { return }
                    for item in queued {
                        post(title: item.title, body: item.body)
                    }
                }
            }
            return
        }
        if isAuthorizing {
            pendingNotifications.append((title, body))
            return
        }
        center.getNotificationSettings { settings in
            guard settings.authorizationStatus == .authorized
                    || settings.authorizationStatus == .provisional else { return }
            Task { @MainActor in
                post(title: title, body: body)
            }
        }
    }

    private static func post(title: String, body: String) {
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        content.sound = .default
        let request = UNNotificationRequest(
            identifier: UUID().uuidString,
            content: content,
            trigger: nil
        )
        UNUserNotificationCenter.current().add(request)
    }
}
