import AppKit
import Sparkle

@MainActor
final class SparkleUpdates: NSObject, SPUUpdaterDelegate {
    static let shared = SparkleUpdates()

    private lazy var controller = SPUStandardUpdaterController(
        startingUpdater: true, updaterDelegate: self, userDriverDelegate: nil
    )
    private var suspendedCore: CoreClient?
    private weak var lastCore: CoreClient?

    var isConfigured: Bool {
        guard let key = Bundle.main.object(forInfoDictionaryKey: "SUPublicEDKey") as? String,
              !key.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
              let feedString = Bundle.main.object(forInfoDictionaryKey: "SUFeedURL") as? String,
              let feedURL = URL(string: feedString.trimmingCharacters(in: .whitespacesAndNewlines)),
              SafeURL.isAllowedExternal(feedURL) else {
            return false
        }
        return true
    }

    func check(using core: CoreClient) async throws {
        lastCore = core
        guard suspendedCore == nil, controller.updater.canCheckForUpdates else {
            throw CoreError(tr("Перевірка оновлень уже відкрита."))
        }
        suspendedCore = core
        do {
            try await core.suspendForUpdate()
        } catch {
            suspendedCore = nil
            throw error
        }
        controller.checkForUpdates(nil)
    }

    func updater(
        _ updater: SPUUpdater,
        didFinishUpdateCycleFor updateCheck: SPUUpdateCheck,
        error: Error?
    ) {
        guard let core = suspendedCore else { return }
        suspendedCore = nil
        Task { await core.resumeAfterUpdate() }
    }

    func updater(_ updater: SPUUpdater, didAbortWithError error: Error) {
        guard let core = suspendedCore else { return }
        suspendedCore = nil
        Task { await core.resumeAfterUpdate() }
    }

    func updaterWillRelaunchApplication(_ updater: SPUUpdater) {
        let core = suspendedCore ?? lastCore
        suspendedCore = nil
        guard let core else { return }
        let semaphore = DispatchSemaphore(value: 0)
        Task.detached {
            try? await core.suspendForUpdate()
            semaphore.signal()
        }
        _ = semaphore.wait(timeout: .now() + 2)
    }
}
