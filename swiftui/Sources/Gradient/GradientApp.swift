import AppKit
import SwiftUI
import UniformTypeIdentifiers

@MainActor
@Observable
final class LauncherBridgeState {
    var profiles: [Profile] = []
    var showCommandPalette = false
    var launchProfileHandler: ((String) -> Void)?
    var openProfileHandler: ((String) -> Void)?
    var focusSearchHandler: (() -> Void)?
    var refreshHandler: (() -> Void)?
    var newProfileHandler: (() -> Void)?
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    var core: CoreClient?

    func applicationWillTerminate(_ notification: Notification) {
        guard let core else { return }
        let semaphore = DispatchSemaphore(value: 0)
        Task.detached {
            await core.detach()
            semaphore.signal()
        }
        _ = semaphore.wait(timeout: .now() + 2)
    }
}

@main
struct GradientApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var appDelegate
    @Environment(\.openWindow) private var openWindow
    @State private var core = CoreClient()
    @State private var appState = LauncherBridgeState()
    @AppStorage(InterfacePreferences.themeKey) private var theme = "system"
    @AppStorage(InterfacePreferences.languageKey) private var language = "uk"

    var body: some Scene {
        Window("Gradient Launcher", id: "launcher") {
            LauncherView(core: core, appState: appState)
                .id(language)
                .frame(minWidth: 760, minHeight: 560)
                .preferredColorScheme(InterfacePreferences.colorScheme(for: theme))
                .onAppear { appDelegate.core = core }
        }
        .defaultSize(width: 1120, height: 740)
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands {
            CommandGroup(replacing: .newItem) {
                Button(tr("Новий профіль")) {
                    appState.newProfileHandler?()
                }
                .keyboardShortcut("n", modifiers: .command)
            }
            CommandGroup(after: .toolbar) {
                Button(tr("Пошук")) {
                    appState.focusSearchHandler?()
                }
                .keyboardShortcut("f", modifiers: .command)
                Button(tr("Оновити дані")) {
                    appState.refreshHandler?()
                }
                .keyboardShortcut("r", modifiers: .command)
                Button(tr("Командна палітра")) {
                    appState.showCommandPalette = true
                }
                .keyboardShortcut("k", modifiers: .command)
            }
        }

        MenuBarExtra("Gradient", systemImage: "cube.fill") {
            Button(tr("Відкрити Gradient")) {
                openWindow(id: "launcher")
                NSApp.activate(ignoringOtherApps: true)
            }
            Button(tr("Командна палітра")) {
                openWindow(id: "launcher")
                NSApp.activate(ignoringOtherApps: true)
                appState.showCommandPalette = true
            }
            if !appState.profiles.isEmpty {
                Divider()
                ForEach(appState.profiles.prefix(6)) { entry in
                    Button(entry.running ? "\(entry.name) · \(tr("Запущено"))" : entry.name) {
                        if entry.running {
                            openWindow(id: "launcher")
                            NSApp.activate(ignoringOtherApps: true)
                            appState.openProfileHandler?(entry.id)
                        } else if !entry.quarantined {
                            appState.launchProfileHandler?(entry.id)
                        }
                    }
                    .disabled(entry.quarantined)
                }
            }
            Divider()
            Button(tr("Вийти")) {
                NSApp.terminate(nil)
            }
        }

        Settings {
            LaunchSettingsView(core: core)
                .id(language)
                .preferredColorScheme(InterfacePreferences.colorScheme(for: theme))
        }
    }
}

struct LauncherView: View {
    let core: CoreClient
    @Bindable var appState: LauncherBridgeState
    @Environment(\.colorScheme) var colorScheme
    var tint: Color { Color(nsColor: .windowBackgroundColor) }

    @State var profiles: [Profile] = []
    @State var jobs: [Job] = []
    @State var selectedID: String?
    @State var showDiscover = false
    @State var showLibraryHome = true
    @State var showAllProfiles = false
    @AppStorage("interface.sidebarProfiles") var sidebarLimit = 6
    @State var startingLibrary = true
    @State var nativePreferences: NativePreferences?
    @State var gameWindow: NSWindow?
    @State var quickEntries: [QuickEntry] = []
    @State var quickIcons: [String: Data] = [:]
    @State var quickIconTask: Task<Void, Never>?
    @State var quickExpanded = true
    @State var showPackContent = false
    @State var allowPackEdit = false
    @State var contentSearch = ""
    @State var contentFilter = "all"
    @State var includeSnapshots = false
    @State var loaderVersions: [String] = []
    @State var loaderVersion = ""
    @State var modpackTarget: Profile?
    @State var modpackVersions: [ModpackVersionOption] = []
    @State var modpackCurrentVersion: String?
    @State var selectedModpackVersion = ""
    @State var pendingPack: URL?
    @State var catalogLink: String?
    @State var shortcutProfile: ShortcutProfile?
    @State var transfer: ProfileTransferView.Operation?
    @State var fileRefresh = 0
    @State var coverKey: String?
    @State var cover: NSImage?
    @State var log = ""
    @State var archivedLogs: [ArchivedLog] = []
    @State var selectedLog: ArchivedLog?
    @State var displayedLog: ArchivedLog?
    @State var logProfile: String?
    @State var logWasRunning = false
    @State var status = ""
    @State var busy = false
    @State var preparingProfileID: String?
    @State var stoppingProfileID: String?
    @State var pendingRefresh = false
    @State var liveLogRefresh: Task<Void, Never>?
    @State var actionRevision = 0
    @State var tab = ProfileTab.content
    @State var loadedTab: String?
    @State var loadingTab: String?
    @State var content: [ContentEntry] = []
    @State var busyContentIDs: Set<String> = []
    @State var worlds: [WorldEntry] = []
    @State var screenshots: [Screenshot] = []
    @State var selectedScreenshot = ""
    @State var screenshotPreview: NSImage?
    @State var profileGallery: DiscoverView.ScreenshotGallery?
    @State var pendingRemoval: (profileID: String, entry: ContentEntry)?
    @State var modVersion: ModVersionView.Target?
    @State var diagnosticsJob: Job?
    @State var skinSettings = false
    @State var showDownloads = false
    @State var profileSettings = false
    @State var search = ""
    @State var showLogin = false
    @State var showAddProfileSheet = false
    @State var nickname = ""
    @State var loginURL: URL?
    @State var showMicrosoft = false
    @State var librarySheet: LibrarySheet?
    @State var editedProfile: Profile?
    @State var profileName = ""
    @State var versions: [String] = []
    @State var version = ""
    @State var loader = "vanilla"
    @State var accounts: [Account] = []
    @State var profileToRemove: Profile?
    @State var accountToRemove: Account?
    @State var crashDiagnosis: CrashDiagnosis?
    @State var uploadedLogURL: URL?
    @State var profileSizeBytes: UInt64?
    @State var processMemoryMiB: UInt64?
    @State var droppedZipURL: URL?
    @State var droppedSkinURL: URL?
    @State var isOffline = false
    @State var logSearch = ""
    @State var logLevel = "all"
    @State var logAutoScroll = true
    @AppStorage("updates.promptedVersion") var promptedUpdateVersion = ""
    @State var availableUpdate: AvailableUpdateInfo?
    @State var showUpdateBanner = false
    enum ToastKind { case success, info, warning, error }
    @State var appToast = ""
    @State var appToastKind = ToastKind.success
    @State var appToastDismissTask: Task<Void, Never>?
    @State var isCoreLocked = false
    @State var coreLockedMessage = ""
    @State var confirmClearLogs = false
    @State var networkStatusTask: Task<Void, Never>?
    @State var accountsRefreshTask: Task<Void, Never>?
    @State var isDropTargeted = false
    @FocusState var sidebarSearchFocused: Bool

    var profile: Profile? { profiles.first { $0.id == selectedID } }
    var filteredProfiles: [Profile] {
        sortedProfiles.filter { search.isEmpty || $0.name.localizedCaseInsensitiveContains(search) }
    }
    var sortedProfiles: [Profile] { profiles.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending } }

    var body: some View {
        launcherSheets
    }

    var navigation: some View {
        NavigationSplitView {
            sidebar
        } detail: {
            detail
        }
        .toolbarBackgroundVisibility(.automatic, for: .windowToolbar)
        .task {
            appState.launchProfileHandler = { id in
                mutate("play", ["id": id])
            }
            appState.openProfileHandler = { id in
                if let target = profiles.first(where: { $0.id == id }) {
                    openProfile(target)
                }
            }
            appState.focusSearchHandler = {
                sidebarSearchFocused = true
            }
            appState.refreshHandler = {
                coverKey = nil
                loadedTab = nil
                logProfile = nil
                fileRefresh += 1
                Task { await perform { try await refresh() } }
            }
            appState.newProfileHandler = {
                beginCreateProfile()
            }
            async let prefs: Void = loadNativePreferences()
            async let updateCheck: Void = checkUpdateOnStartup()
            _ = await (prefs, updateCheck)
        }
        .onReceive(NotificationCenter.default.publisher(for: PreferenceBridge.didSave)) { _ in
            Task { await loadNativePreferences() }
        }
        .task {
            await poll()
            for await event in core.events {
                if Task.isCancelled { return }
                await handleCoreEvent(event)
            }
        }
        .task {
            if let argument = CommandLine.arguments.dropFirst().first(where: {
                URL(fileURLWithPath: $0).pathExtension.lowercased() == "mrpack" &&
                FileManager.default.fileExists(atPath: $0)
            }) {
                requestPackImport(URL(fileURLWithPath: argument))
            }
        }
        .onOpenURL { url in
            if url.isFileURL && url.pathExtension.lowercased() == "mrpack" {
                requestPackImport(url)
            } else if url.scheme == "gradient-native", url.host == "launch" {
                Task { await openProfileShortcut(url) }
            } else if let scheme = url.scheme, ["gradient-native", "gradient", "modrinth"].contains(scheme) {
                catalogLink = url.absoluteString
                showDownloads = false
                showDiscover = true
            }
        }
        .onChange(of: selectedID) {
            contentSearch = ""
            contentFilter = "all"
            status = ""
            Task { await perform(loadSelection) }
        }
        .onChange(of: sidebarLimit) { showAllProfiles = false }
        .onChange(of: tab) {
            status = ""
            Task { await perform(loadSelection) }
        }
        .onChange(of: showPackContent) {
            Task { await perform(loadSelection) }
        }
        .onChange(of: selectedLog) {
            Task { await perform(loadSelection) }
        }
        .onChange(of: selectedScreenshot) { updateScreenshotPreview() }
        .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
            handleFileDrop(providers)
        }
        .overlay {
            if isDropTargeted {
                RoundedRectangle(cornerRadius: 12)
                    .strokeBorder(style: StrokeStyle(lineWidth: 2.5, dash: [8]))
                    .foregroundStyle(Color.accentColor)
                    .background(Color.accentColor.opacity(0.08), in: RoundedRectangle(cornerRadius: 12))
                    .padding(12)
                    .allowsHitTesting(false)
            }
        }
        .onDisappear {
            appState.openProfileHandler = nil
            appState.launchProfileHandler = nil
            appState.focusSearchHandler = nil
            appState.refreshHandler = nil
            appState.newProfileHandler = nil
        }
    }

    var launcherConfirmations: some View {
        navigation
        .confirmationDialog(tr("Запустити Minecraft?"), isPresented: Binding(
            get: { shortcutProfile != nil },
            set: { if !$0 { shortcutProfile = nil } }
        ), presenting: shortcutProfile) { entry in
            Button(tr("Грати")) {
                Task {
                    await perform {
                        showAppToast(tr("Готуємо Minecraft…"), .info)
                        _ = try await core.call("play", ["id": entry.id], as: EmptyReply.self)
                        status = ""
                        try await refresh()
                    }
                }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { Text($0.name) }
        .confirmationDialog(tr("Очистити логи"), isPresented: $confirmClearLogs) {
            Button(tr("Очистити логи"), role: .destructive) {
                guard let profile else { return }
                mutate("clear_logs", ["id": profile.id], message: tr("Логи очищено."))
                log = ""
                archivedLogs = []
                selectedLog = nil
                displayedLog = nil
                crashDiagnosis = nil
                uploadedLogURL = nil
            }
            Button(tr("Скасувати"), role: .cancel) {}
        }
        .confirmationDialog(tr("Імпортувати модпак?"), isPresented: Binding(
            get: { pendingPack != nil },
            set: { if !$0 { pendingPack = nil } }
        ), presenting: pendingPack) { url in
            Button(tr("Імпортувати")) {
                Task {
                    await perform {
                        _ = try await core.call("import", ["path": url.path], as: EmptyReply.self)
                        showAppToast(tr("Модпак додано до черги."))
                        try await refresh()
                    }
                }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { Text($0.lastPathComponent) }
        .confirmationDialog(tr("Видалити контент?"), isPresented: Binding(
            get: { pendingRemoval != nil },
            set: { if !$0 { pendingRemoval = nil } }
        ), presenting: pendingRemoval) { removal in
            Button(tr("Видалити"), role: .destructive) {
                removeContentEntry(profileID: removal.profileID, entry: removal.entry)
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { removal in
            Text(removal.entry.name)
        }
        .alert(tr("Видалити профіль?"), isPresented: Binding(
            get: { profileToRemove != nil },
            set: { if !$0 { profileToRemove = nil } }
        ), presenting: profileToRemove) { entry in
            Button(tr("Видалити"), role: .destructive) {
                Task {
                    await perform {
                        _ = try await core.call("remove_profile", ["id": entry.id], as: EmptyReply.self)
                        loadedTab = nil
                        returnToLibrary()
                        selectedID = nil
                        try await refresh()
                        showAppToast(tr("Профіль «{0}» видалено.", entry.name))
                    }
                }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { entry in
            Text(tr("«{0}» і його локальні файли буде видалено.", String(describing: entry.name)))
        }
        .confirmationDialog(tr("Додати .zip у профіль"), isPresented: Binding(
            get: { droppedZipURL != nil },
            set: { if !$0 { droppedZipURL = nil } }
        ), presenting: droppedZipURL) { url in
            if let profile, !profile.running && !profile.quarantined {
                Button(tr("Пакет ресурсів")) { mutate("add_content", ["id": profile.id, "path": url.path, "kind": "resourcepack"], message: tr("Файл додано до профілю.")) }
                Button(tr("Шейдер")) { mutate("add_content", ["id": profile.id, "path": url.path, "kind": "shaderpack"], message: tr("Файл додано до профілю.")) }
                Button(tr("Пакет даних")) { mutate("add_content", ["id": profile.id, "path": url.path, "kind": "datapack"], message: tr("Файл додано до профілю.")) }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { Text($0.lastPathComponent) }
        .confirmationDialog(tr("Застосувати скін?"), isPresented: Binding(
            get: { droppedSkinURL != nil },
            set: { if !$0 { droppedSkinURL = nil } }
        ), presenting: droppedSkinURL) { url in
            Button(tr("Класична")) {
                mutate("upload_skin", ["path": url.path, "variant": "classic"], message: tr("Скін Minecraft застосовано."))
            }
            Button(tr("Тонкі руки")) {
                mutate("upload_skin", ["path": url.path, "variant": "slim"], message: tr("Скін Minecraft застосовано."))
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { Text($0.lastPathComponent) }
    }

    var accountPresentation: some View {
        launcherConfirmations
        .alert(tr("Офлайн-акаунт"), isPresented: $showLogin) {
            TextField(tr("Ім’я гравця"), text: $nickname)
            Button(tr("Зберегти")) {
                mutate("offline_login", ["name": nickname], message: tr("Офлайн-акаунт вибрано."))
            }
            Button(tr("Скасувати"), role: .cancel) {}
        }
        .sheet(isPresented: $showAddProfileSheet) {
            AddProfileSheet(
                core: core,
                onCreateNew: beginCreateProfile,
                onImportFile: { url in mutate("import", ["path": url.path], message: tr("Імпорт модпаку розпочато.")) },
                onImportLauncher: { transfer = .importLauncher }
            )
        }
        .sheet(isPresented: $showMicrosoft, onDismiss: cancelMicrosoft) {
            if let loginURL {
                VStack {
                    MicrosoftWebView(url: loginURL, complete: completeMicrosoft)
                    Button(tr("Скасувати")) { showMicrosoft = false }
                        .keyboardShortcut(.cancelAction)
                        .padding(.bottom, 12)
                }
                .frame(width: 680, height: 550)
            }
        }
    }

    var launcherSheets: some View {
        accountPresentation
        .sheet(item: $librarySheet) { sheet in
            if sheet == .groups, let editedProfile {
                ProfileGroupsView(core: core, profileID: editedProfile.id)
            } else {
                libraryEditor(sheet)
            }
        }
        .sheet(item: $transfer) { operation in
            ProfileTransferView(core: core, operation: operation) { showAppToast($0) }
        }
        .sheet(item: $modVersion) { target in
            ModVersionView(core: core, target: target) {
                loadedTab = nil
                showAppToast(tr("Версію мода змінено."))
            }
        }
        .sheet(item: $diagnosticsJob) { job in
            JobDiagnosticsView(core: core, jobID: job.id)
        }
        .sheet(item: $profileGallery) { gallery in
            DiscoverView.ScreenshotViewer(urls: gallery.urls, position: gallery.position)
        }
        .sheet(isPresented: $appState.showCommandPalette) {
            CommandPaletteView(
                profiles: sortedProfiles.map {
                    PaletteProfileItem(id: $0.id, name: $0.name, version: $0.version, loader: $0.loader,
                                       running: $0.running, quarantined: $0.quarantined)
                },
                quickItems: quickEntries.map { entry in
                    PaletteQuickItem(
                        id: entry.id,
                        profileID: entry.profile,
                        profileName: profiles.first { $0.id == entry.profile }?.name ?? "",
                        name: entry.name,
                        isServer: entry.server
                    )
                },
                selectedProfileID: selectedID,
                onOpenProfile: { id in
                    if let target = profiles.first(where: { $0.id == id }) {
                        openProfile(target)
                    }
                },
                onLaunchProfile: { id in
                    mutate("play", ["id": id])
                },
                onQuickPlay: { entry in
                    let key = entry.isServer ? "server" : "world"
                    mutate(entry.isServer ? "join_server" : "open_world", ["id": entry.profileID, key: entry.id])
                },
                onJoinAddress: { id, address in
                    mutate("join_server_address", ["id": id, "address": address], message: tr("Запускаємо Minecraft…"))
                },
                onOpenDiscover: {
                    skinSettings = false
                    showDownloads = false
                    showDiscover = true
                },
                onCreateProfile: {
                    beginCreateProfile()
                }
            )
        }
        .sheet(item: $modpackTarget) { target in
            VStack(alignment: .leading, spacing: 16) {
                Text(tr("Оновити модпак")).font(.title2.bold())
                Text(target.name).foregroundStyle(.secondary)
                if modpackVersions.isEmpty {
                    Text(tr("Сумісних версій немає."))
                } else {
                    Picker(tr("Версія модпаку"), selection: $selectedModpackVersion) {
                        ForEach(modpackVersions) { option in
                            Text(option.label).tag(option.id)
                        }
                    }
                }
                HStack {
                    Spacer()
                    Button(tr("Скасувати")) { modpackTarget = nil }.keyboardShortcut(.cancelAction)
                    Button(tr("Встановити")) {
                        let chosen = selectedModpackVersion
                        modpackTarget = nil
                        mutate("update_modpack", ["id": target.id, "version": chosen],
                               message: tr("Оновлення модпаку додано до черги."))
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(selectedModpackVersion.isEmpty || selectedModpackVersion == modpackCurrentVersion)
                }
            }
            .padding(24)
            .frame(minWidth: 460)
        }
    }


    var statusVisible: Bool { !showDiscover && !skinSettings && !showDownloads && !profileSettings }

    @MainActor func showAppToast(_ message: String, _ kind: ToastKind = .success) {
        appToastDismissTask?.cancel()
        appToastDismissTask = nil
        withAnimation(.easeInOut(duration: 0.2)) {
            appToast = message
            appToastKind = kind
        }
        guard !message.isEmpty else { return }
        appToastDismissTask = Task {
            // Помилку треба встигнути прочитати й скопіювати, підтвердження — лише помітити.
            let duration = switch kind {
            case .error: 20
            case .warning: 7
            case .success, .info: 3
            }
            try? await Task.sleep(for: .seconds(duration))
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.2)) {
                appToast = ""
            }
        }
    }

    var detail: some View {
        detailView
            .overlay(alignment: .top) {
                VStack(spacing: 6) {
                    coreLockedBannerView
                    updateBannerView
                }
            }
            .overlay(alignment: .bottom) { appToastView }
            // Смуга завантаження займає власне місце, а не лежить поверх кінця списку.
            .safeAreaInset(edge: .bottom, spacing: 0) { activeJobBannerView }
            .toolbar {
                if isOffline {
                    ToolbarItem {
                        Label(tr("Офлайн"), systemImage: "wifi.slash")
                            .labelStyle(.titleAndIcon)
                            .font(.caption)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(.orange.opacity(0.18), in: Capsule())
                            .help(tr("Немає підключення до інтернету — локальні профілі доступні"))
                    }
                }
            }
            .onChange(of: status) {
                // Рядок статусу є лише в бібліотеці та профілі, деінде помилку показує сповіщення.
                guard !status.isEmpty, !statusVisible else { return }
                showAppToast(status, .error)
                status = ""
            }
    }

    @ViewBuilder var appToastView: some View {
        if !appToast.isEmpty {
            HStack(spacing: 8) {
                switch appToastKind {
                case .success: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                case .info: Image(systemName: "info.circle.fill").foregroundStyle(.secondary)
                case .warning: Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                case .error: Image(systemName: "xmark.octagon.fill").foregroundStyle(.red)
                }
                Text(appToast)
                    .font(.callout.weight(.medium))
                    .lineLimit(6)
                    .textSelection(.enabled)
                if appToastKind == .error {
                    Button(tr("Копіювати")) {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(appToast, forType: .string)
                    }
                    .buttonStyle(.link)
                    Button { showAppToast("") } label: {
                        Image(systemName: "xmark").font(.caption).foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .help(tr("Закрити"))
                    .accessibilityLabel(Text(tr("Закрити")))
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
            .overlay(
                RoundedRectangle(cornerRadius: 16)
                    .stroke(Color.primary.opacity(0.12))
            )
            .frame(maxWidth: 560)
            .shadow(color: .black.opacity(0.16), radius: 8, y: 3)
            .padding(.bottom, 16)
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
    }

    @ViewBuilder var activeJobBannerView: some View {
        if let activeJob = jobs.first(where: { $0.status == "queued" || $0.status == "running" }),
           !profileSettings,
           !showDownloads,
           !(!showLibraryHome && !showDiscover && !skinSettings && selectedID == activeJob.instance_id) {
            let targetName = activeJob.instance_id.flatMap { id in profiles.first(where: { $0.id == id })?.name } ?? tr("Модпак")
            HStack(spacing: 12) {
                ProgressView().controlSize(.small)
                VStack(alignment: .leading, spacing: 3) {
                    Text(tr("Завантаження: {0}", targetName))
                        .font(.callout.weight(.semibold))
                        .lineLimit(1)
                    if let progress = activeJob.progress {
                        ProgressView(value: min(max(progress, 0), 1))
                    } else {
                        ProgressView()
                    }
                }
                if let id = activeJob.instance_id, let entry = profiles.first(where: { $0.id == id }) {
                    Button(tr("Відкрити")) { openProfile(entry) }
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .frame(maxWidth: 460)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(.secondary.opacity(0.25), lineWidth: 1))
            .padding(.top, 8)
            .padding(.bottom, 12)
            .frame(maxWidth: .infinity)
        }
    }

    @ViewBuilder var coreLockedBannerView: some View {
        if isCoreLocked {
            HStack(spacing: 12) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.title3)
                    .foregroundStyle(.orange)
                Text(coreLockedMessage)
                    .font(.callout)
                    .lineLimit(3)
                Spacer(minLength: 8)
                Button(tr("Спробувати знову")) {
                    isCoreLocked = false
                    coreLockedMessage = ""
                    Task { await poll() }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .stroke(Color.orange.opacity(0.5))
            )
            .padding(.horizontal, 16)
            .padding(.top, 10)
        }
    }

    @ViewBuilder var updateBannerView: some View {
        if showUpdateBanner, let update = availableUpdate {
            HStack(spacing: 12) {
                Image(systemName: "arrow.down.circle.fill")
                    .font(.title3)
                    .foregroundStyle(Color.accentColor)
                VStack(alignment: .leading, spacing: 2) {
                    Text(tr("Доступно оновлення Gradient"))
                        .font(.callout.weight(.semibold))
                    Text(tr("Доступна версія {0}.", update.version))
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer(minLength: 8)
                Button(tr("Оновити")) {
                    triggerAppUpdate(update)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                Button {
                    showUpdateBanner = false
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 22, height: 22)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(tr("Пізніше"))
                .accessibilityLabel(Text(tr("Пізніше")))
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .stroke(.separator.opacity(0.5))
            )
            .padding(.horizontal, 16)
            .padding(.top, 10)
            .padding(.bottom, 4)
        }
    }

    var detailRouteKey: String {
        if showDiscover { return "discover" }
        if skinSettings { return "skins" }
        if showDownloads { return "downloads" }
        if profileSettings { return "profileSettings-\(selectedID ?? "")" }
        if showLibraryHome { return "library" }
        return "profile-\(selectedID ?? "")"
    }

    @ViewBuilder var detailView: some View {
        ZStack {
            if showDiscover {
                DiscoverView(
                    core: core,
                    profileID: selectedID,
                    profiles: profiles.map {
                        DiscoverProfile(id: $0.id, name: $0.name, version: $0.version, loader: $0.loader,
                                        icon: $0.icon, running: $0.running, quarantined: $0.quarantined)
                    },
                    incomingLink: $catalogLink,
                    back: returnToLibrary,
                    installed: { loadedTab = nil }
                )
                .transition(.opacity.combined(with: .offset(y: 8)))
            } else if skinSettings {
                SkinSettingsView(
                    core: core,
                    playerName: accounts.first(where: \.selected)?.name ?? "",
                    back: returnToLibrary,
                    onSkinChanged: {
                        if let updated = try? await core.call("accounts", as: [Account].self) { accounts = updated }
                    }
                )
                .transition(.opacity.combined(with: .offset(y: 8)))
            } else if showDownloads {
                downloadsPage
                    .transition(.opacity.combined(with: .offset(y: 8)))
            } else if profileSettings, let profile {
                ProfileLaunchSettingsView(
                    core: core,
                    profileID: profile.id,
                    profileName: profile.name,
                    profileIconPath: profile.icon,
                    isModpack: profile.is_modpack == true,
                    showPackContent: $showPackContent,
                    allowPackEdit: $allowPackEdit,
                    back: { profileSettings = false },
                    onChangeIcon: { changeProfileIcon(profile) },
                    onOpenGroups: {
                        editedProfile = profile
                        librarySheet = .groups
                    },
                    onUpdateModpack: { openModpackUpdater(profile) },
                    onDuplicate: {
                        mutate("duplicate_profile", ["id": profile.id], message: tr("Дублювання додано до черги."))
                    },
                    onExport: { transfer = .export(profile.id) },
                    onCreateShortcut: { createProfileShortcut(profile) },
                    onDelete: { profileToRemove = profile },
                    saved: {
                        loadedTab = nil
                        Task {
                            await perform {
                                try await refresh()
                            }
                        }
                    }
                )
                .transition(.opacity.combined(with: .offset(y: 8)))
            } else if showLibraryHome {
                libraryHome
                    .transition(.opacity.combined(with: .offset(y: 8)))
            } else {
                profileDetails
                    .id(detailRouteKey)
                    .transition(.opacity.combined(with: .offset(y: 8)))
            }
        }
        .animation(.easeOut(duration: 0.18), value: detailRouteKey)
    }

    @ViewBuilder var statusDetails: some View {
        if !status.isEmpty {
            HStack(spacing: 8) {
                Text(status).font(.callout).foregroundStyle(.red)
                if nativePreferences?.always_show_copy_details == true {
                    Button(tr("Копіювати"), systemImage: "document.on.document") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(status, forType: .string)
                    }
                    .buttonStyle(.link)
                }
                Spacer(minLength: 0)
                Button {
                    status = ""
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help(tr("Закрити"))
                .accessibilityLabel(Text(tr("Закрити")))
            }
        }
    }

    @MainActor func loadNativePreferences() async {
        guard let preferences = try? await PreferenceBridge.call(core, "read", as: NativePreferences.self) else { return }
        nativePreferences = preferences
        if !visibleProfileTabs.contains(tab) { tab = .content }
    }
}
