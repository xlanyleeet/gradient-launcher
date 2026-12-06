import AppKit
import SwiftUI
import UniformTypeIdentifiers
import WebKit

@MainActor
@Observable
private final class LauncherBridgeState {
    var profiles: [Profile] = []
    var showCommandPalette = false
    var launchProfileHandler: ((String) -> Void)?
    var openProfileHandler: ((String) -> Void)?
}

@main
struct GradientApp: App {
    @Environment(\.openWindow) private var openWindow
    @State private var core = CoreClient()
    @State private var appState = LauncherBridgeState()
    @AppStorage(InterfacePreferences.themeKey) private var theme = "system"

    var body: some Scene {
        Window("Gradient Launcher", id: "launcher") {
            LauncherView(core: core, appState: appState)
                .frame(minWidth: 760, minHeight: 560)
                .preferredColorScheme(InterfacePreferences.colorScheme(for: theme))
        }
        .defaultSize(width: 1120, height: 740)
        .windowToolbarStyle(.unified(showsTitle: false))
        .commands {
            CommandGroup(after: .toolbar) {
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
                .preferredColorScheme(InterfacePreferences.colorScheme(for: theme))
        }
    }
}

private struct Profile: Decodable, Identifiable, Equatable {
    let id: String
    let name: String
    let version: String
    let loader: String
    let last_played: String?
    let running: Bool
    let quarantined: Bool
    let icon: String?
    let play_seconds: UInt64?
    let is_modpack: Bool?
}

private struct ModpackVersionOption: Decodable, Identifiable {
    let id: String
    let name: String
    let channel: String
    let game_versions: [String]?

    var label: String {
        guard let game_versions, !game_versions.isEmpty else { return "\(name) · \(channel)" }
        return "\(name) · Minecraft \(game_versions.joined(separator: ", ")) · \(channel)"
    }
}

private struct ModpackVersionsResponse: Decodable {
    let current_id: String?
    let options: [ModpackVersionOption]
}

private struct UpdateAllResult: Decodable {
    let updated: UInt32
    let failed: UInt32
}

private struct GameVersionsRequest: Encodable {
    let method = "game_versions"
    let include_snapshots: Bool
}

private struct CreateProfileRequest: Encodable {
    let method = "create_profile"
    let name: String
    let version: String
    let loader: String
    let loader_version: String?
}

private struct Account: Decodable, Identifiable, Equatable {
    let id: String
    let name: String
    let selected: Bool
    let avatar_url: URL?
    let avatar_png: Data?
    let needs_reauth: Bool?
}

private struct QuickEntry: Decodable, Hashable {
    let id: String
    let profile: String
    let name: String
    let server: Bool
}

private struct ShortcutProfile: Decodable {
    let id: String
    let name: String
    let quarantined: Bool
}

private enum LibrarySheet: String, Identifiable {
    case create, rename, accounts, launch, groups
    var id: String { rawValue }
}

private struct Job: Decodable, Identifiable, Equatable {
    let job_id: String
    let instance_id: String?
    let status: String
    let phase: String
    let paused: Bool
    let can_pause: Bool
    let can_cancel: Bool
    let progress: Double?
    let error: String?
    var id: String { job_id }
}

private enum ProfileTab: String, CaseIterable {
    case content = "Контент"
    case log = "Логи"
    case queue = "Завантаження"
    case worlds = "Світи"
    case screenshots = "Скриншоти"
    case files = "Файли"
    case servers = "Сервери"
}

private struct ContentEntry: Decodable, Identifiable {
    let entry_id: String?
    let path: String
    let name: String
    let file: String
    let version: String?
    let kind: String
    let enabled: Bool
    let locked: Bool
    let synced: Bool
    let has_update: Bool
    let can_choose_version: Bool
    let pack_default: Bool?
    var id: String { path.isEmpty ? entry_id ?? file : path }
}

private struct ContentRequest: Encodable {
    let method = "content"
    let id: String
    let include_pack: Bool
}

private struct WorldEntry: Decodable, Identifiable {
    let id: String
    let name: String
    let last_played: String?
}

private struct ArchivedLog: Decodable, Hashable {
    let filename: String
    let log_type: String

    var label: String {
        log_type == "CrashReport" ? tr("{0} · Звіт про збій", String(describing: filename)) : filename
    }
}

private struct Screenshot: Decodable, Identifiable {
    let filename: String
    let path: String
    var id: String { filename }
}

private struct CrashDiagnosis: Decodable {
    let detected: Bool
    let kind: String?
    let mod_hint: String?
    let summary: String
    let details: String
    let suggestion: String
}

private struct LogUploadResult: Decodable {
    let url: URL
}

private struct ProcessMemory: Decodable {
    let used_mib: UInt64?
    let max_mib: UInt32
}

private struct NetworkStatus: Decodable {
    let online: Bool
}

private struct AvailableUpdateInfo: Decodable {
    let version: String
    let download_url: URL
}

private struct UpdateCheckReply: Decodable {
    let installed: String
    let available: AvailableUpdateInfo?
}

private struct LogTargetRequest: Encodable {
    let method: String
    let id: String
    let kind: String?
    let filename: String?
}

private struct LauncherView: View {
    let core: CoreClient
    @Bindable var appState: LauncherBridgeState
    @Environment(\.colorScheme) private var colorScheme
    private var tint: Color {
        colorScheme == .dark ? Color(red: 0.09, green: 0.18, blue: 0.20)
            : Color(red: 0.66, green: 0.87, blue: 0.84)
    }

    @State private var profiles: [Profile] = []
    @State private var jobs: [Job] = []
    @State private var selectedID: String?
    @State private var showDiscover = false
    @State private var showLibraryHome = true
    @State private var showAllProfiles = false
    @AppStorage("interface.sidebarProfiles") private var sidebarLimit = 6
    @State private var startingLibrary = true
    @State private var nativePreferences: NativePreferences?
    @State private var gameWindow: NSWindow?
    @State private var quickEntries: [QuickEntry] = []
    @State private var quickExpanded = true
    @State private var showPackContent = false
    @State private var contentSearch = ""
    @State private var contentFilter = "all"
    @State private var includeSnapshots = false
    @State private var loaderVersions: [String] = []
    @State private var loaderVersion = ""
    @State private var modpackTarget: Profile?
    @State private var modpackVersions: [ModpackVersionOption] = []
    @State private var modpackCurrentVersion: String?
    @State private var selectedModpackVersion = ""
    @State private var pendingPack: URL?
    @State private var catalogLink: String?
    @State private var shortcutProfile: ShortcutProfile?
    @State private var transfer: ProfileTransferView.Operation?
    @State private var fileRefresh = 0
    @State private var coverKey: String?
    @State private var cover: NSImage?
    @State private var log = ""
    @State private var archivedLogs: [ArchivedLog] = []
    @State private var selectedLog: ArchivedLog?
    @State private var displayedLog: ArchivedLog?
    @State private var logProfile: String?
    @State private var logWasRunning = false
    @State private var status = ""
    @State private var busy = false
    @State private var pendingRefresh = false
    @State private var actionRevision = 0
    @State private var tab = ProfileTab.content
    @State private var loadedTab: String?
    @State private var loadingTab: String?
    @State private var content: [ContentEntry] = []
    @State private var worlds: [WorldEntry] = []
    @State private var screenshots: [Screenshot] = []
    @State private var selectedScreenshot = ""
    @State private var screenshotPreview: NSImage?
    @State private var profileGallery: DiscoverView.ScreenshotGallery?
    @State private var pendingRemoval: (profileID: String, entry: ContentEntry)?
    @State private var modVersion: ModVersionView.Target?
    @State private var diagnosticsJob: Job?
    @State private var skinSettings = false
    @State private var profileSettings = false
    @State private var search = ""
    @State private var showLogin = false
    @State private var nickname = ""
    @State private var loginURL: URL?
    @State private var showMicrosoft = false
    @State private var librarySheet: LibrarySheet?
    @State private var editedProfile: Profile?
    @State private var profileName = ""
    @State private var versions: [String] = []
    @State private var version = ""
    @State private var loader = "vanilla"
    @State private var accounts: [Account] = []
    @State private var profileToRemove: Profile?
    @State private var accountToRemove: Account?
    @State private var crashDiagnosis: CrashDiagnosis?
    @State private var uploadedLogURL: URL?
    @State private var processMemory: ProcessMemory?
    @State private var droppedZipURL: URL?
    @State private var droppedSkinURL: URL?
    @State private var isOffline = false
    @State private var logSearch = ""
    @State private var logLevel = "all"
    @State private var logAutoScroll = true
    @AppStorage("updates.promptedVersion") private var promptedUpdateVersion = ""
    @State private var availableUpdate: AvailableUpdateInfo?
    @State private var showUpdateBanner = false
    @State private var appToast = ""
    @State private var appToastDismissTask: Task<Void, Never>?

    private var profile: Profile? { profiles.first { $0.id == selectedID } }
    private var filteredProfiles: [Profile] {
        sortedProfiles.filter { search.isEmpty || $0.name.localizedCaseInsensitiveContains(search) }
    }
    private var sortedProfiles: [Profile] { profiles.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending } }

    var body: some View {
        launcherSheets
    }

    private var navigation: some View {
        NavigationSplitView(columnVisibility: .constant(.all)) {
            sidebar
                .toolbar(removing: .sidebarToggle)
        } detail: {
            detailView
                .safeAreaInset(edge: .top, spacing: 0) {
                    updateBannerView
                }
                .overlay(alignment: .bottom) {
                    appToastView
                }
        }
        .toolbar(removing: .sidebarToggle)
        .toolbarBackgroundVisibility(.visible, for: .windowToolbar)
        .task {
            appState.launchProfileHandler = { id in
                mutate("play", ["id": id])
            }
            appState.openProfileHandler = { id in
                if let target = profiles.first(where: { $0.id == id }) {
                    openProfile(target)
                }
            }
            await loadNativePreferences()
            await checkUpdateOnStartup()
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
        .onDrop(of: [.fileURL], isTargeted: nil) { providers in
            handleFileDrop(providers)
        }
        .task(id: profile?.running == true ? profile?.id : nil) {
            processMemory = nil
            guard let runningProfile = profile, runningProfile.running else { return }
            while !Task.isCancelled {
                if let mem = try? await core.call("process_memory", ["id": runningProfile.id], as: ProcessMemory.self) {
                    processMemory = mem
                }
                try? await Task.sleep(for: .seconds(3))
            }
        }
    }

    private var launcherConfirmations: some View {
        navigation
        .confirmationDialog(tr("Запустити Minecraft?"), isPresented: Binding(
            get: { shortcutProfile != nil },
            set: { if !$0 { shortcutProfile = nil } }
        ), presenting: shortcutProfile) { entry in
            Button(tr("Грати")) {
                Task {
                    status = tr("Готуємо Minecraft…")
                    do {
                        _ = try await core.call("play", ["id": entry.id], as: EmptyReply.self)
                        status = ""
                        await perform { try await refresh() }
                    } catch { status = error.localizedDescription }
                }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { Text($0.name) }
        .confirmationDialog(tr("Імпортувати модпак?"), isPresented: Binding(
            get: { pendingPack != nil },
            set: { if !$0 { pendingPack = nil } }
        ), presenting: pendingPack) { url in
            Button(tr("Імпортувати")) {
                Task {
                    do {
                        _ = try await core.call("import", ["path": url.path], as: EmptyReply.self)
                        status = tr("Модпак додано до черги.")
                        await perform { try await refresh() }
                    } catch { status = error.localizedDescription }
                }
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { Text($0.lastPathComponent) }
        .confirmationDialog(tr("Видалити контент?"), isPresented: Binding(
            get: { pendingRemoval != nil },
            set: { if !$0 { pendingRemoval = nil } }
        ), presenting: pendingRemoval) { removal in
            Button(tr("Видалити"), role: .destructive) {
                mutate("remove_content", ["id": removal.profileID, "path": removal.entry.path])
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

    private var accountPresentation: some View {
        launcherConfirmations
        .alert(tr("Офлайн-акаунт"), isPresented: $showLogin) {
            TextField(tr("Ім’я гравця"), text: $nickname)
            Button(tr("Зберегти")) {
                mutate("offline_login", ["name": nickname], message: tr("Офлайн-акаунт вибрано."))
            }
            Button(tr("Скасувати"), role: .cancel) {}
        }
        .sheet(isPresented: $showMicrosoft, onDismiss: cancelMicrosoft) {
            if let loginURL {
                VStack {
                    MicrosoftWebView(url: loginURL, complete: completeMicrosoft)
                    Button(tr("Скасувати")) { showMicrosoft = false }
                        .padding(.bottom, 12)
                }
                .frame(width: 680, height: 550)
            }
        }
    }

    private var launcherSheets: some View {
        accountPresentation
        .sheet(item: $librarySheet) { sheet in
            if sheet == .groups, let editedProfile {
                ProfileGroupsView(core: core, profileID: editedProfile.id)
            } else {
                libraryEditor(sheet)
            }
        }
        .sheet(item: $transfer) { operation in
            ProfileTransferView(core: core, operation: operation) { status = $0 }
        }
        .sheet(item: $modVersion) { target in
            ModVersionView(core: core, target: target) {
                loadedTab = nil
                status = tr("Версію мода змінено.")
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

    private var sidebarProfiles: [Profile] {
        let entries = search.isEmpty ? sortedProfiles : filteredProfiles
        return showAllProfiles ? entries : Array(entries.prefix(max(1, sidebarLimit)))
    }

    private func sidebarProfileRow(_ entry: Profile) -> some View {
        let selected = !showLibraryHome && !showDiscover && !skinSettings && entry.id == selectedID
        return Button {
            openProfile(entry)
        } label: {
            HStack(spacing: 10) {
                Group {
                    if let icon = entry.icon, let image = NSImage(contentsOfFile: icon) {
                        Image(nsImage: image).resizable().scaledToFit()
                            .clipShape(RoundedRectangle(cornerRadius: 5))
                    } else {
                        Image(systemName: entry.running ? "play.circle.fill" : "cube")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(Color.accentColor)
                    }
                }
                .frame(width: 22, height: 22)
                Text(entry.name)
                    .font(.callout.weight(selected ? .semibold : .medium))
                    .lineLimit(1)
                Spacer(minLength: 0)
                if entry.running {
                    Circle()
                        .fill(Color.green)
                        .frame(width: 7, height: 7)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(selected ? Color.primary.opacity(0.11) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(entry.name)
        .accessibilityLabel(Text(entry.name))
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var sidebar: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    TextField(tr("Пошук"), text: $search)
                        .textFieldStyle(.plain)
                    if !search.isEmpty {
                        Button {
                            search = ""
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(.quaternary.opacity(0.6), in: Capsule())
                .overlay(Capsule().stroke(.secondary.opacity(0.25), lineWidth: 1))
                .padding(.bottom, 8)

                sidebarAction(tr("Бібліотека"), icon: "square.grid.2x2",
                              selected: showLibraryHome && !showDiscover && !skinSettings,
                              action: returnToLibrary)
                sidebarAction(tr("Каталог"), icon: "safari", selected: showDiscover) {
                    skinSettings = false
                    profileSettings = false
                    showDiscover = true
                }
                if nativePreferences?.show_skin_selector_in_sidebar != false {
                    sidebarAction(tr("Скін Minecraft"), icon: "person.crop.square", selected: skinSettings) {
                        showDiscover = false
                        profileSettings = false
                        skinSettings = true
                    }
                }
                Divider().padding(.vertical, 6)
                ForEach(sidebarProfiles, content: sidebarProfileRow)
                if profiles.count > sidebarLimit && search.isEmpty {
                    sidebarAction(tr(showAllProfiles ? "Менше" : "Більше"),
                                  icon: showAllProfiles ? "chevron.up" : "ellipsis") { showAllProfiles.toggle() }
                }
                Divider().padding(.vertical, 6)
                Menu {
                    Button(tr("Новий профіль"), action: beginCreateProfile)
                    Button(tr("Імпортувати .mrpack"), action: importPack)
                    Button(tr("Імпорт з лаунчера")) { transfer = .importLauncher }
                } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "plus.circle")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(Color.accentColor)
                            .frame(width: 22)
                        Text(tr("Додати профіль"))
                            .font(.callout.weight(.medium))
                            .lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .help(tr("Додати профіль"))
                .accessibilityLabel(Text(tr("Додати профіль")))
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .navigationSplitViewColumnWidth(min: 220, ideal: 220, max: 220)
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 0) {
                if let update = availableUpdate {
                    Divider()
                    Button {
                        triggerAppUpdate(update)
                    } label: {
                        HStack(spacing: 10) {
                            Image(systemName: "arrow.down.circle.fill")
                                .font(.body.weight(.semibold))
                                .foregroundStyle(Color.accentColor)
                                .frame(width: 22)
                            Text(tr("Оновити до {0}", update.version))
                                .font(.callout.weight(.semibold))
                                .lineLimit(1)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help(tr("Оновити до {0}", update.version))
                }
                accountMenu
            }
        }
    }

    private func sidebarAction(_ title: String, icon: String, selected: Bool = false, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: icon)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 22)
                Text(title)
                    .font(.body.weight(selected ? .semibold : .medium))
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(selected ? Color.primary.opacity(0.11) : .clear, in: RoundedRectangle(cornerRadius: 9))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(title)
        .accessibilityLabel(Text(title))
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    @MainActor private func showAppToast(_ message: String) {
        appToastDismissTask?.cancel()
        appToastDismissTask = nil
        withAnimation(.easeInOut(duration: 0.2)) {
            appToast = message
        }
        guard !message.isEmpty else { return }
        appToastDismissTask = Task {
            try? await Task.sleep(for: .seconds(3))
            guard !Task.isCancelled else { return }
            withAnimation(.easeInOut(duration: 0.2)) {
                appToast = ""
            }
        }
    }

    @ViewBuilder private var appToastView: some View {
        if !appToast.isEmpty {
            HStack(spacing: 8) {
                Image(systemName: "checkmark.circle.fill")
                    .foregroundStyle(.green)
                Text(appToast)
                    .font(.callout.weight(.medium))
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 9)
            .background(.regularMaterial, in: Capsule())
            .overlay(
                Capsule()
                    .stroke(Color.primary.opacity(0.12))
            )
            .shadow(color: .black.opacity(0.16), radius: 8, y: 3)
            .padding(.bottom, 16)
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
    }

    @ViewBuilder private var updateBannerView: some View {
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

    private var detailRouteKey: String {
        if showDiscover { return "discover" }
        if skinSettings { return "skins" }
        if profileSettings { return "profileSettings-\(selectedID ?? "")" }
        if showLibraryHome { return "library" }
        return "profile-\(selectedID ?? "")"
    }

    @ViewBuilder private var detailView: some View {
        ZStack {
            if showDiscover {
                DiscoverView(
                    core: core,
                    profileID: selectedID,
                    profiles: profiles.map {
                        DiscoverProfile(id: $0.id, name: $0.name, running: $0.running, quarantined: $0.quarantined)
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
            } else if profileSettings, let profile {
                ProfileLaunchSettingsView(
                    core: core,
                    profileID: profile.id,
                    profileName: profile.name,
                    profileIconPath: profile.icon,
                    isModpack: profile.is_modpack == true,
                    showPackContent: $showPackContent,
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
                        profileSettings = false
                        loadedTab = nil
                        Task {
                            await perform {
                                try await refresh()
                                showAppToast(tr("Налаштування профілю збережено."))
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

    @ViewBuilder private var statusDetails: some View {
        if !status.isEmpty {
            HStack(spacing: 8) {
                Text(status).font(.callout)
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

    private var visibleProfileTabs: [ProfileTab] {
        ProfileTab.allCases.filter {
            switch $0 {
            case .worlds: nativePreferences?.show_worlds_tab_in_instances != false
            case .files: nativePreferences?.show_files_tab_in_instances != false
            case .screenshots: nativePreferences?.show_screenshots_tab_in_instances != false
            default: true
            }
        }
    }

    @MainActor private func loadNativePreferences() async {
        guard let preferences = try? await PreferenceBridge.call(core, "read", as: NativePreferences.self) else { return }
        nativePreferences = preferences
        if !visibleProfileTabs.contains(tab) { tab = .content }
    }

    private var profileDetails: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                hero
                VStack(alignment: .leading, spacing: 14) {
                    Divider()
                    if let entry = profile {
                        HStack(alignment: .top, spacing: 20) {
                            profileStatColumn(label: "MINECRAFT", value: entry.version)
                            profileStatColumn(label: tr("ЗАВАНТАЖУВАЧ"), value: formattedLoader(entry.loader))
                            profileStatColumn(label: tr("ЧАС ГРИ"), value: formattedPlaytime(entry.play_seconds))
                            profileStatColumn(label: tr("ОСТАННІЙ ЗАПУСК"), value: entry.last_played ?? "—")
                            if entry.running, let used = processMemory?.used_mib, let max = processMemory?.max_mib {
                                profileStatColumn(label: tr("ОЗП"), value: "\(used) / \(max) МіБ")
                            }
                            Spacer(minLength: 0)
                        }
                        .padding(.vertical, 2)
                    } else {
                        Text(tr("Виберіть профіль або імпортуйте модпак."))
                            .font(.callout)
                    }
                    statusDetails
                    Picker(tr("Деталі"), selection: $tab) {
                        ForEach(visibleProfileTabs, id: \.self) { item in
                            Text(tr(item.rawValue)).tag(item)
                        }
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    tabContent
                        .animation(.easeOut(duration: 0.15), value: tab)
                }
                .padding(.horizontal, 30)
                .padding(.bottom, 30)
            }
        }
        .background(tint)
        .toolbar {
            backToolbar
            ToolbarItemGroup {
                if isOffline {
                    Label(tr("Офлайн"), systemImage: "wifi.slash")
                        .font(.caption)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(.orange.opacity(0.18), in: Capsule())
                        .help(tr("Немає підключення до інтернету — локальні профілі доступні"))
                }
                Button(tr("Новий профіль"), systemImage: "plus.square", action: beginCreateProfile)
                    .labelStyle(.iconOnly)
                    .help(tr("Новий профіль"))
                Button(tr("Імпортувати .mrpack"), systemImage: "plus", action: importPack)
                    .labelStyle(.iconOnly)
                    .help(tr("Імпортувати .mrpack"))
                Button(tr("Імпорт з лаунчера"), systemImage: "folder.badge.plus") { transfer = .importLauncher }
                    .labelStyle(.iconOnly)
                    .help(tr("Імпорт з лаунчера"))
                Button(tr("Оновити"), systemImage: "arrow.clockwise") {
                    coverKey = nil
                    loadedTab = nil
                    logProfile = nil
                    fileRefresh += 1
                    Task { await perform { try await refresh() } }
                }
                .labelStyle(.iconOnly)
                .help(tr("Оновити"))
            }
        }
    }

    @ToolbarContentBuilder private var backToolbar: some ToolbarContent {
        ToolbarItem(placement: .navigation) {
            Button(tr("До бібліотеки"), systemImage: "chevron.left", action: returnToLibrary).labelStyle(.iconOnly)
        }
    }

    private func returnToLibrary() {
        showDiscover = false
        skinSettings = false
        profileSettings = false
        showLibraryHome = true
    }

    private func openProfile(_ entry: Profile) {
        if selectedID != entry.id { tab = .content }
        selectedID = entry.id
        showDiscover = false
        skinSettings = false
        profileSettings = false
        showLibraryHome = false
    }

    private var libraryHome: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if nativePreferences?.show_jump_in != false && !quickEntries.isEmpty {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(tr("Швидкий перехід")).font(.title3.bold())
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 10) {
                                ForEach(quickEntries, id: \.self) { entry in
                                    let profileName = profiles.first { $0.id == entry.profile }?.name ?? ""
                                    let kindLabel = entry.server ? tr("Сервер") : tr("Світ")
                                    let subtitle = profileName.isEmpty ? kindLabel : "\(profileName) · \(kindLabel)"
                                    Button {
                                        let key = entry.server ? "server" : "world"
                                        mutate(entry.server ? "join_server" : "open_world", ["id": entry.profile, key: entry.id])
                                    } label: {
                                        HStack(spacing: 12) {
                                            Image(systemName: entry.server ? "network" : "globe.americas.fill")
                                                .font(.system(size: 16))
                                                .frame(width: 36, height: 36)
                                                .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
                                            VStack(alignment: .leading, spacing: 2) {
                                                Text(entry.name)
                                                    .fontWeight(.semibold)
                                                    .lineLimit(1)
                                                Text(subtitle)
                                                    .font(.caption)
                                                    .foregroundStyle(.secondary)
                                                    .lineLimit(1)
                                            }
                                            Spacer(minLength: 4)
                                            Image(systemName: "play.fill")
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                        }
                                        .frame(width: 248, alignment: .leading)
                                        .padding(.horizontal, 12)
                                        .padding(.vertical, 10)
                                        .background(.quaternary.opacity(0.45), in: RoundedRectangle(cornerRadius: 10))
                                        .overlay(
                                            RoundedRectangle(cornerRadius: 10)
                                                .stroke(.separator.opacity(0.5))
                                        )
                                    }
                                    .buttonStyle(.plain)
                                    .disabled(busy)
                                }
                            }
                        }
                    }
                }
                HStack {
                    Text(tr("Бібліотека")).font(.largeTitle.bold())
                    Spacer()
                    Button(tr("Новий профіль"), systemImage: "plus", action: beginCreateProfile)
                }
                statusDetails
                if startingLibrary {
                    ProgressView(tr("Завантажуємо бібліотеку…")).controlSize(.small)
                }
                LazyVGrid(columns: nativePreferences?.compact_instance_cards == true
                          ? [GridItem(.flexible())]
                          : [GridItem(.adaptive(minimum: 132, maximum: 165), spacing: 12)], spacing: 12) {
                    ForEach(filteredProfiles) { entry in
                        Button { openProfile(entry) } label: {
                            libraryCard(entry)
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button(entry.running ? tr("Зупинити") : tr("Грати"),
                                   systemImage: entry.running ? "stop.fill" : "play.fill") {
                                mutate(entry.running ? "stop" : "play", ["id": entry.id])
                            }
                            .disabled(busy || entry.quarantined)
                            Button(tr("Відкрити папку профілю"), systemImage: "folder") {
                                Task {
                                    await perform {
                                        let folder = try await core.call("profile_folder", ["id": entry.id], as: String.self)
                                        NSWorkspace.shared.open(URL(fileURLWithPath: folder))
                                    }
                                }
                            }
                            Button(tr("Дублювати"), systemImage: "doc.on.doc") {
                                mutate("duplicate_profile", ["id": entry.id], message: tr("Дублювання додано до черги."))
                            }
                            .disabled(busy || entry.running)
                            Divider()
                            Button(tr("Видалити профіль"), systemImage: "trash", role: .destructive) {
                                profileToRemove = entry
                            }
                            .disabled(busy || entry.running)
                        }
                    }
                }
            }
            .padding(24)
        }
        .toolbar {
            ToolbarItem(placement: .automatic) { EmptyView() }
        }
        .task {
            do {
                let loaded = try await core.call("quick_play", as: [QuickEntry].self)
                var seen = Set<String>()
                quickEntries = loaded.filter { entry in
                    let key = "\(entry.profile)|\(entry.server)|\(entry.name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())"
                    return seen.insert(key).inserted
                }
            }
            catch { status = error.localizedDescription }
        }
    }

    private func libraryCard(_ entry: Profile) -> some View {
        let compact = nativePreferences?.compact_instance_cards == true
        let layout = compact ? AnyLayout(HStackLayout(spacing: 12))
                             : AnyLayout(VStackLayout(alignment: .leading, spacing: 6))
        return layout {
            Group {
                if let icon = entry.icon, let image = NSImage(contentsOfFile: icon) {
                    Image(nsImage: image).resizable().scaledToFit()
                } else {
                    Image(systemName: "cube").font(compact ? .title2 : .largeTitle)
                }
            }
            .frame(maxWidth: compact ? 32 : .infinity)
            .frame(height: compact ? 32 : 103)
            VStack(alignment: .leading, spacing: 4) {
                Text(entry.name).font(.headline).lineLimit(1)
                Text("\(entry.loader) \(entry.version)").font(.caption).foregroundStyle(.secondary)
                if nativePreferences?.show_play_time == true {
                    Text(tr("Час гри: {0} хв", String((entry.play_seconds ?? 0) / 60)))
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 12))
    }

    private var defaultAccountHead: some View {
        let url = Bundle.main.url(forResource: "PlayerHead", withExtension: "png")
            ?? Bundle.module.url(forResource: "PlayerHead", withExtension: "png")
        return Group {
            if let url, let head = NSImage(contentsOf: url) {
                Image(nsImage: head).resizable().interpolation(.none).scaledToFit()
            } else {
                Image(systemName: "person.fill")
            }
        }
    }

    private func tabKey(_ profile: Profile, _ tab: ProfileTab) -> String {
        "\(profile.id)/\(profile.running)/\(profile.quarantined)/\(tab)/\(tab == .content && showPackContent)"
    }

    @ViewBuilder private var tabContent: some View {
        switch tab {
        case .queue:
            if jobs.isEmpty { Text(tr("Черга порожня.")) }
            ForEach(jobs) { job in jobRow(job) }
        case .log:
            if let profile {
                HStack {
                    Picker(tr("Джерело логу"), selection: $selectedLog) {
                        Text(tr("Живий лог")).tag(nil as ArchivedLog?)
                        ForEach(archivedLogs, id: \.self) { source in
                            Text(source.label).tag(Optional(source))
                        }
                    }
                    Button(tr("Аналіз збою")) { analyzeCurrentLog(profile) }
                        .disabled(busy || log.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    Button(tr("Завантажити на mclo.gs")) { uploadCurrentLog(profile) }
                        .disabled(busy || log.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    Button(tr("Очистити логи")) {
                        mutate("clear_logs", ["id": profile.id], message: tr("Логи очищено."))
                        log = ""
                        archivedLogs = []
                        selectedLog = nil
                        displayedLog = nil
                        crashDiagnosis = nil
                        uploadedLogURL = nil
                    }
                    .disabled(busy || profile.running)
                }
                HStack(spacing: 10) {
                    TextField(tr("Пошук у лозі"), text: $logSearch)
                        .textFieldStyle(.roundedBorder)
                    Picker(tr("Рівень"), selection: $logLevel) {
                        Text(tr("Усі")).tag("all")
                        Text("INFO").tag("info")
                        Text("WARN").tag("warn")
                        Text("ERROR").tag("error")
                    }
                    .labelsHidden()
                    .frame(maxWidth: 120)
                    Toggle(tr("Автопрокрутка"), isOn: $logAutoScroll)
                        .toggleStyle(.checkbox)
                }
                if let uploadedLogURL {
                    HStack {
                        Link(uploadedLogURL.absoluteString, destination: uploadedLogURL)
                        Button(tr("Копіювати")) {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(uploadedLogURL.absoluteString, forType: .string)
                        }
                        .buttonStyle(.link)
                    }
                }
                if let crashDiagnosis {
                    VStack(alignment: .leading, spacing: 6) {
                        Text(crashDiagnosis.summary).font(.headline)
                        if !crashDiagnosis.details.isEmpty {
                            Text(crashDiagnosis.details)
                                .font(.system(.caption, design: .monospaced))
                                .textSelection(.enabled)
                        }
                        if !crashDiagnosis.suggestion.isEmpty {
                            Text(crashDiagnosis.suggestion).font(.callout)
                        }
                        if crashDiagnosis.kind == "memory" && !profile.running {
                            Button(tr("Збільшити RAM (+1024 МіБ)")) {
                                bumpProfileMemory(profile)
                            }
                            .buttonStyle(.borderedProminent)
                            .controlSize(.small)
                            .disabled(busy)
                        } else if crashDiagnosis.kind == "mod" || crashDiagnosis.kind == "dependency" {
                            let hint = crashDiagnosis.mod_hint ?? ""
                            let matched = hint.isEmpty ? nil : content.first {
                                $0.enabled && !$0.locked && !$0.synced && (
                                    $0.file.localizedCaseInsensitiveContains(hint)
                                    || $0.name.localizedCaseInsensitiveContains(hint)
                                )
                            }
                            HStack(spacing: 8) {
                                if let matched, !profile.running {
                                    Button(tr("Вимкнути {0}", matched.name)) {
                                        mutate("set_content_enabled", [
                                            "id": profile.id, "path": matched.path, "action": "disable"
                                        ], message: tr("Вимкнено: {0}", matched.name))
                                    }
                                    .buttonStyle(.borderedProminent)
                                    .controlSize(.small)
                                    .disabled(busy)
                                }
                                Button(tr("Відкрити контент")) {
                                    if !hint.isEmpty { contentSearch = hint }
                                    tab = .content
                                }
                                .controlSize(.small)
                            }
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .background(.quaternary, in: RoundedRectangle(cornerRadius: 10))
                }
                let displayLog = filteredLogText
                ScrollViewReader { proxy in
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            Text(displayLog.isEmpty ? tr("Лог порожній.") : displayLog)
                                .font(.system(.callout, design: .monospaced))
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                            Color.clear.frame(height: 1).id("log-bottom")
                        }
                    }
                    .frame(minHeight: 280, maxHeight: 460)
                    .onChange(of: log) {
                        if logAutoScroll {
                            proxy.scrollTo("log-bottom", anchor: .bottom)
                        }
                    }
                }
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .content, .worlds:
            if let profile {
                if tab == .content {
                    let includePack = profile.is_modpack == true && showPackContent
                    let hasUpdatable = content.contains {
                        $0.has_update && !$0.locked && !$0.synced && (includePack || $0.pack_default != true)
                    }
                    HStack(spacing: 8) {
                        TextField(tr("Пошук контенту"), text: $contentSearch)
                            .textFieldStyle(.roundedBorder)
                        Picker(tr("Фільтр контенту"), selection: $contentFilter) {
                            Text(tr("Усі")).tag("all")
                            Text(tr("Моди")).tag("mod")
                            Text(tr("Шейдери")).tag("shaderpack")
                            Text(tr("Пакети ресурсів")).tag("resourcepack")
                            Text(tr("Пакети даних")).tag("datapack")
                            Text(tr("Є оновлення")).tag("updates")
                        }
                        .labelsHidden()
                        .frame(maxWidth: 160)
                        if hasUpdatable {
                            Button(tr("Оновити все")) { updateAllContent(profile) }
                                .disabled(busy || profile.running || profile.quarantined)
                        }
                        Menu(tr("Додати файл"), systemImage: "plus") {
                            Button(tr("Мод (.jar)")) { addContentFile(profile, kind: "mod") }
                            Button(tr("Пакет ресурсів (.zip)")) { addContentFile(profile, kind: "resourcepack") }
                            Button(tr("Шейдер (.zip)")) { addContentFile(profile, kind: "shaderpack") }
                            Button(tr("Пакет даних (.zip)")) { addContentFile(profile, kind: "datapack") }
                        }
                        .fixedSize()
                        .disabled(busy || profile.running || profile.quarantined)
                    }
                }
                if loadedTab != tabKey(profile, tab) {
                    if loadingTab == tabKey(profile, tab) || busy {
                        ProgressView()
                    } else {
                        Button(tr("Повторити")) {
                            Task { await perform(loadSelection) }
                        }
                    }
                } else if tab == .content {
                    let includePack = profile.is_modpack == true && showPackContent
                    let query = contentSearch.trimmingCharacters(in: .whitespacesAndNewlines)
                    let visible = content.filter { entry in
                        if !includePack && entry.pack_default == true { return false }
                        if !query.isEmpty &&
                           !entry.name.localizedCaseInsensitiveContains(query) &&
                           !entry.file.localizedCaseInsensitiveContains(query) {
                            return false
                        }
                        switch contentFilter {
                        case "updates": return entry.has_update
                        case "all": return true
                        default: return entry.kind.caseInsensitiveCompare(contentFilter) == .orderedSame
                        }
                    }
                    if visible.isEmpty {
                        VStack(spacing: 10) {
                            Image(systemName: content.isEmpty ? "shippingbox" : "magnifyingglass")
                                .font(.system(size: 28))
                                .foregroundStyle(.secondary)
                            Text(content.isEmpty ? tr("Контенту ще немає.") : tr("Нічого не знайдено."))
                                .font(.headline)
                            if content.isEmpty {
                                Text(tr("Перетягніть .jar або .zip сюди, додайте файл або відкрийте каталог."))
                                    .font(.subheadline)
                                    .foregroundStyle(.secondary)
                                    .multilineTextAlignment(.center)
                                    .frame(maxWidth: 420)
                                HStack(spacing: 8) {
                                    Button(tr("Відкрити Каталог")) {
                                        skinSettings = false
                                        showDiscover = true
                                    }
                                    .buttonStyle(.borderedProminent)
                                    Menu(tr("Додати файл"), systemImage: "plus") {
                                        Button(tr("Мод (.jar)")) { addContentFile(profile, kind: "mod") }
                                        Button(tr("Пакет ресурсів (.zip)")) { addContentFile(profile, kind: "resourcepack") }
                                        Button(tr("Шейдер (.zip)")) { addContentFile(profile, kind: "shaderpack") }
                                        Button(tr("Пакет даних (.zip)")) { addContentFile(profile, kind: "datapack") }
                                    }
                                    .fixedSize()
                                    .disabled(busy || profile.running || profile.quarantined)
                                }
                            } else {
                                Button(tr("Скинути фільтри")) {
                                    contentSearch = ""
                                    contentFilter = "all"
                                }
                            }
                        }
                        .padding(.vertical, 28)
                        .padding(.horizontal, 20)
                        .frame(maxWidth: .infinity)
                        .background(
                            RoundedRectangle(cornerRadius: 10)
                                .fill(.quaternary.opacity(0.35))
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 10)
                                .stroke(.separator.opacity(0.5))
                        )
                    }
                    ForEach(visible) { entry in contentRow(profile, entry) }
                } else {
                    if worlds.isEmpty { Text(tr("Світів ще немає.")) }
                    ForEach(worlds) { world in worldRow(profile, world) }
                }
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .screenshots:
            if let profile {
                if loadedTab != tabKey(profile, tab) {
                    if loadingTab == tabKey(profile, tab) || busy {
                        ProgressView()
                    } else {
                        Button(tr("Повторити")) {
                            Task { await perform(loadSelection) }
                        }
                    }
                } else {
                    screenshotGallery(profile)
                }
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .files:
            if let profile {
                ProfileFilesView(core: core, profileID: profile.id, refresh: fileRefresh,
                                 editableProfile: !profile.running && !profile.quarantined).id(profile.id)
            } else {
                Text(tr("Виберіть профіль."))
            }
        case .servers:
            if let profile {
                ProfileServersView(core: core, profileID: profile.id,
                                   canPlay: !profile.running && !profile.quarantined,
                                   refresh: fileRefresh).id(profile.id)
            } else {
                Text(tr("Виберіть профіль."))
            }
        }
    }

    @ViewBuilder private func screenshotGallery(_ profile: Profile) -> some View {
        if screenshots.isEmpty {
            Text(tr("Скриншотів ще немає."))
        } else {
            HStack {
                Text(tr("{0}", String(screenshots.count)))
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(.quaternary, in: Capsule())
                Spacer()
                Button(tr("Експортувати всі у ZIP"), systemImage: "square.and.arrow.up") {
                    let panel = NSSavePanel()
                    panel.allowedContentTypes = [.zip]
                    panel.nameFieldStringValue = "screenshots.zip"
                    guard panel.runModal() == .OK, let url = panel.url else { return }
                    mutate("export_screenshots", ["id": profile.id, "path": url.path],
                           message: tr("Архів збережено."))
                }
                .disabled(busy)
            }
            let urls = screenshots.map { URL(fileURLWithPath: $0.path) }
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 220, maximum: 280), spacing: 12)], spacing: 12) {
                ForEach(Array(screenshots.enumerated()), id: \.element.id) { index, shot in
                    Button {
                        profileGallery = DiscoverView.ScreenshotGallery(urls: urls, position: index)
                    } label: {
                        Group {
                            if let img = NSImage(contentsOfFile: shot.path) {
                                Image(nsImage: img)
                                    .resizable()
                                    .scaledToFill()
                            } else {
                                Color.secondary.opacity(0.15)
                            }
                        }
                        .frame(height: 140)
                        .frame(maxWidth: .infinity)
                        .clipShape(RoundedRectangle(cornerRadius: 10))
                        .overlay(alignment: .bottomLeading) {
                            Text(shot.filename)
                                .font(.caption2)
                                .lineLimit(1)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(.ultraThinMaterial, in: Capsule())
                                .padding(8)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(shot.filename))
                }
            }
        }
    }

    private func updateScreenshotPreview() {
        let selected = screenshots.first { $0.id == selectedScreenshot }
        screenshotPreview = selected.flatMap { NSImage(contentsOfFile: $0.path) }
    }

    private func contentRow(_ profile: Profile, _ entry: ContentEntry) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(entry.name).font(.headline)
            let state = entry.enabled ? tr("Увімкнено") : tr("Вимкнено")
            let managed = entry.locked || entry.synced ? tr(" · Керований") : ""
            Text("\(entry.file) · \(entry.kind) · \(entry.version ?? "—") · \(state)\(managed)")
                .font(.callout)
            if !profile.running && !profile.quarantined && !entry.locked && !entry.synced {
                HStack {
                    Button(entry.enabled ? tr("Вимкнути") : tr("Увімкнути")) {
                        mutate("set_content_enabled", [
                            "id": profile.id, "path": entry.path,
                            "action": entry.enabled ? "disable" : "enable"
                        ])
                    }
                    Button(tr("Видалити")) { pendingRemoval = (profile.id, entry) }
                    if entry.has_update {
                        Button(tr("Оновити")) { mutate("update_content", ["id": profile.id, "path": entry.path]) }
                    }
                    if entry.can_choose_version {
                        Button(tr("Змінити версію")) {
                            modVersion = .init(profileID: profile.id, path: entry.path,
                                               name: entry.name, version: entry.version)
                        }
                    }
                }
                .disabled(busy)
            }
        }
        .padding(.vertical, 4)
    }

    private func worldRow(_ profile: Profile, _ world: WorldEntry) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(world.name).font(.headline)
            Text(tr("Остання гра · {0}", String(describing: world.last_played ?? "—"))).font(.callout)
            if !profile.running && !profile.quarantined {
                HStack {
                    Button(tr("Відкрити світ")) {
                        mutate("open_world", ["id": profile.id, "world": world.id])
                    }
                    Button(tr("Резервна копія")) {
                        mutate("backup_world", ["id": profile.id, "world": world.id],
                               message: tr("Резервну копію створено."))
                    }
                }
                .disabled(busy)
            }
        }
        .padding(.vertical, 4)
    }

    private func addContentFile(_ profile: Profile, kind: String) {
        let panel = NSOpenPanel()
        let ext = kind == "mod" ? "jar" : "zip"
        panel.allowedContentTypes = [UTType(filenameExtension: ext) ?? .data]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        mutate("add_content", ["id": profile.id, "path": url.path, "kind": kind])
    }

    private func updateAllContent(_ profile: Profile) {
        Task {
            await perform {
                status = tr("Оновлюємо контент…")
                let result = try await core.call("update_all_content", ["id": profile.id], as: UpdateAllResult.self)
                loadedTab = nil
                status = result.failed > 0
                    ? tr("Оновлено: {0}, помилок: {1}.", String(result.updated), String(result.failed))
                    : tr("Оновлено елементів: {0}.", String(result.updated))
                try await refresh()
            }
        }
    }

    private func openModpackUpdater(_ profile: Profile) {
        Task {
            await perform {
                let response = try await core.call("modpack_versions", ["id": profile.id], as: ModpackVersionsResponse.self)
                modpackVersions = response.options
                modpackCurrentVersion = response.current_id
                selectedModpackVersion = response.current_id ?? response.options.first?.id ?? ""
                modpackTarget = profile
            }
        }
    }

    private var hero: some View {
        GeometryReader { geometry in
            ZStack(alignment: .bottomLeading) {
                if let artwork = cover ?? bundledCover {
                    Image(nsImage: artwork)
                        .resizable()
                        .scaledToFill()
                        .frame(width: geometry.size.width, height: geometry.size.height)
                        .clipped()
                        .accessibilityHidden(true)
                }
                LinearGradient(stops: [
                    .init(color: tint.opacity(0), location: 0.38),
                    .init(color: tint.opacity(0.70), location: 0.76),
                    .init(color: tint, location: 1)
                ], startPoint: .top, endPoint: .bottom)
                VStack(alignment: .leading, spacing: 10) {
                    Text(profile?.name ?? tr("Бібліотека"))
                        .font(.system(size: 42, weight: .bold))
                        .lineLimit(2)
                    if let profile {
                        Text("Minecraft \(profile.version)  ·  \(formattedLoader(profile.loader))")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                    HStack(spacing: 10) {
                        Button {
                            guard let profile else { return }
                            mutate(profile.running ? "stop" : "play", ["id": profile.id])
                        } label: {
                            Label(profile?.running == true ? tr("Зупинити") : tr("Грати"),
                                  systemImage: profile?.running == true ? "stop.fill" : "play.fill")
                            .padding(.horizontal, 16)
                            .padding(.vertical, 6)
                        }
                        .buttonStyle(.borderedProminent)
                        .buttonBorderShape(.capsule)
                        .disabled(busy || profile == nil || (profile?.quarantined == true && profile?.running != true))
                        if let profile {
                            Button {
                                Task {
                                    await perform {
                                        let path = try await core.call("profile_folder", ["id": profile.id], as: String.self)
                                        if !NSWorkspace.shared.open(URL(fileURLWithPath: path, isDirectory: true)) {
                                            status = tr("Не вдалося відкрити папку профілю.")
                                        }
                                    }
                                }
                            } label: {
                                Image(systemName: "folder")
                                    .frame(width: 36, height: 36)
                                    .background(.quaternary.opacity(0.7), in: Circle())
                            }
                            .buttonStyle(.plain)
                            .help(tr("Відкрити папку профілю"))
                            .disabled(busy)

                            Button {
                                profileSettings = true
                            } label: {
                                Image(systemName: "gearshape")
                                    .frame(width: 36, height: 36)
                                    .background(.quaternary.opacity(0.7), in: Circle())
                            }
                            .buttonStyle(.plain)
                            .help(tr("Налаштування профілю"))
                            .disabled(busy || profile.running)

                            profileMenu(profile)
                        }
                    }
                }
                .padding(30)
            }
        }
        .frame(height: 350)
    }

    private var bundledCover: NSImage? {
        let url = Bundle.main.url(forResource: "Cover", withExtension: "png")
            ?? Bundle.module.url(forResource: "Cover", withExtension: "png")
        return url.flatMap(NSImage.init(contentsOf:))
    }

    private func changeProfileIcon(_ profile: Profile) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.png, .jpeg, .webP]
        if panel.runModal() == .OK, let url = panel.url {
            mutate("profile_icon", ["id": profile.id, "path": url.path])
        }
    }

    private func profileStatColumn(label: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(label)
                .font(.system(size: 10, weight: .semibold))
                .tracking(0.6)
                .foregroundStyle(.secondary)
            Text(value)
                .font(.system(size: 15, weight: .semibold))
                .lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func formattedLoader(_ loader: String) -> String {
        if loader.caseInsensitiveCompare("neoforge") == .orderedSame { return "NeoForge" }
        guard let first = loader.first else { return "—" }
        return first.uppercased() + loader.dropFirst()
    }

    private func formattedPlaytime(_ seconds: UInt64?) -> String {
        let totalMinutes = (seconds ?? 0) / 60
        if totalMinutes < 60 { return tr("{0} хв", String(totalMinutes)) }
        return tr("{0} год {1} хв", String(totalMinutes / 60), String(totalMinutes % 60))
    }

    private func profileMenu(_ profile: Profile) -> some View {
        Menu {
            Button(tr("Оновити")) {
                coverKey = nil
                loadedTab = nil
                logProfile = nil
                fileRefresh += 1
                Task { await perform { try await refresh() } }
            }
            if profile.is_modpack == true {
                Button(tr("Оновити модпак")) { openModpackUpdater(profile) }
                    .disabled(profile.running || profile.quarantined)
            }
            Divider()
            Button(tr("Видалити профіль"), role: .destructive) { profileToRemove = profile }
                .disabled(profile.running)
        } label: {
            Image(systemName: "ellipsis")
                .frame(width: 36, height: 36)
                .background(.quaternary.opacity(0.7), in: Circle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help(tr("Дії профілю"))
        .disabled(busy)
    }

    private func createProfileShortcut(_ profile: Profile) {
        let panel = NSSavePanel()
        panel.directoryURL = FileManager.default.urls(for: .desktopDirectory, in: .userDomainMask).first
        panel.allowedContentTypes = [UTType(filenameExtension: "webloc") ?? .data]
        panel.nameFieldStringValue = "Gradient Minecraft.webloc"
        guard panel.runModal() == .OK, let destination = panel.url else { return }
        Task {
            do {
                let link = try await core.call("create_profile_shortcut", ["id": profile.id], as: String.self)
                let data = try PropertyListSerialization.data(fromPropertyList: ["URL": link], format: .xml, options: 0)
                try data.write(to: destination, options: .atomic)
                status = tr("Ярлик профілю збережено.")
            } catch { status = error.localizedDescription }
        }
    }

    @MainActor private func openProfileShortcut(_ url: URL) async {
        showDiscover = false
        do {
            let target = try await core.call("resolve_profile_shortcut", ["url": url.absoluteString], as: ShortcutProfile.self)
            profiles = try await core.call("library", as: [Profile].self)
            search = ""
            selectedID = target.id
            showLibraryHome = false
            if target.quarantined {
                status = tr("Цей профіль заблоковано.")
            } else if profile?.running == true {
                status = tr("Minecraft уже запущено.")
            } else {
                shortcutProfile = target
            }
        } catch { status = error.localizedDescription }
    }

    private func beginCreateProfile() {
        Task {
            await perform {
                includeSnapshots = false
                versions = try await core.send(GameVersionsRequest(include_snapshots: false), as: [String].self)
                version = versions.first ?? ""
                profileName = ""
                loader = "vanilla"
                loaderVersions = []
                loaderVersion = ""
                librarySheet = .create
            }
        }
    }

    private func reloadGameVersions(_ snapshots: Bool) {
        Task {
            do {
                let list = try await core.send(GameVersionsRequest(include_snapshots: snapshots), as: [String].self)
                versions = list
                if !list.contains(version) { version = list.first ?? "" }
                reloadLoaderVersions()
            } catch { status = error.localizedDescription }
        }
    }

    private func reloadLoaderVersions() {
        let currentLoader = loader
        let currentGame = version
        guard currentLoader != "vanilla", !currentGame.isEmpty else {
            loaderVersions = []
            loaderVersion = ""
            return
        }
        Task {
            do {
                let list = try await core.call("loader_versions", ["loader": currentLoader, "game_version": currentGame], as: [String].self)
                guard loader == currentLoader, version == currentGame else { return }
                loaderVersions = list
                if !list.contains(loaderVersion) { loaderVersion = "" }
            } catch {
                loaderVersions = []
                loaderVersion = ""
                status = error.localizedDescription
            }
        }
    }

    private func showAccounts() {
        Task {
            await perform {
                accounts = try await core.call("accounts", as: [Account].self)
                accountToRemove = nil
                librarySheet = .accounts
            }
        }
    }

    private var accountMenu: some View {
        let active = accounts.first(where: \.selected)
        let accountName = active?.name ?? tr("Акаунти Minecraft")
        return Menu {
            if let active {
                Text(active.name)
                Divider()
            }
            Button(tr("Керувати акаунтами"), systemImage: "person.2", action: showAccounts)
            Button(tr("Скін Minecraft"), systemImage: "person.crop.square") {
                showDiscover = false
                profileSettings = false
                skinSettings = true
            }
                .disabled(active == nil)
            Divider()
            Button(tr("Увійти в Microsoft"), systemImage: "person.crop.circle", action: beginMicrosoft)
            Button(tr("Додати офлайн-акаунт"), systemImage: "person.badge.plus") { showLogin = true }
        } label: {
            HStack(spacing: 10) {
                Group {
                    if let png = active?.avatar_png, let head = NSImage(data: png) {
                        Image(nsImage: head).resizable().interpolation(.none).scaledToFill()
                    } else {
                        AsyncImage(url: active?.avatar_url) { image in
                            image.resizable().interpolation(.none).scaledToFill()
                        } placeholder: {
                            defaultAccountHead
                        }
                    }
                }
                .frame(width: 32, height: 32)
                .background(.quaternary.opacity(0.6))
                .clipShape(Circle())
                Text(accountName)
                    .font(.body.weight(.semibold))
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .menuStyle(.button)
        .buttonStyle(.plain)
        .menuIndicator(.hidden)
        .help(accountName)
        .accessibilityLabel(Text(accountName))
    }

    @ViewBuilder private func libraryEditor(_ sheet: LibrarySheet) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            if sheet == .accounts {
                Text(tr("Акаунти Minecraft")).font(.title2.bold())
                if accounts.isEmpty { Text(tr("Увійдіть у Microsoft або додайте офлайн-акаунт.")) }
                ForEach(accounts) { account in
                    HStack {
                        Text(account.name)
                        if account.needs_reauth == true {
                            Text(tr("Потрібен вхід")).font(.caption).foregroundStyle(.orange)
                        }
                        Spacer()
                        if account.selected {
                            Label(tr("Основний"), systemImage: "checkmark")
                        } else {
                            Button(tr("Зробити основним")) {
                                librarySheet = nil
                                mutate("use_account", ["id": account.id], message: tr("Основний акаунт · {0}", String(describing: account.name)))
                            }
                        }
                        Button(tr("Видалити")) { accountToRemove = account }
                    }
                }
                Button(tr("Готово")) { librarySheet = nil }.keyboardShortcut(.defaultAction)
            } else {
                Text(sheet == .create ? tr("Новий профіль") : tr("Перейменувати профіль")).font(.title2.bold())
                Form {
                    TextField(tr("Назва"), text: $profileName)
                    if sheet == .create {
                        Toggle(tr("Показувати знімки (Snapshots)"), isOn: $includeSnapshots)
                            .onChange(of: includeSnapshots) { _, next in reloadGameVersions(next) }
                        Picker("Minecraft", selection: $version) {
                            if versions.isEmpty { Text(tr("Версій немає")).tag("") }
                            ForEach(versions, id: \.self) { Text($0).tag($0) }
                        }
                        .onChange(of: version) { _, _ in reloadLoaderVersions() }
                        Picker(tr("Завантажувач"), selection: $loader) {
                            Text("Vanilla").tag("vanilla")
                            Text("Fabric").tag("fabric")
                            Text("Forge").tag("forge")
                            Text("NeoForge").tag("neoforge")
                            Text("Quilt").tag("quilt")
                        }
                        .onChange(of: loader) { _, _ in reloadLoaderVersions() }
                        if loader != "vanilla" {
                            Picker(tr("Версія завантажувача"), selection: $loaderVersion) {
                                Text(tr("Автоматично")).tag("")
                                ForEach(loaderVersions, id: \.self) { Text($0).tag($0) }
                            }
                        }
                    }
                }
                HStack {
                    Spacer()
                    Button(tr("Скасувати")) { librarySheet = nil }.keyboardShortcut(.cancelAction)
                    Button(sheet == .create ? tr("Створити") : tr("Зберегти")) {
                        librarySheet = nil
                        if sheet == .create {
                            let req = CreateProfileRequest(
                                name: profileName, version: version, loader: loader,
                                loader_version: loaderVersion.isEmpty ? nil : loaderVersion
                            )
                            Task {
                                await perform {
                                    status = tr("Профіль додано до черги.")
                                    _ = try await core.send(req, as: EmptyReply.self)
                                    loadedTab = nil
                                    try await refresh()
                                }
                            }
                        } else if let editedProfile {
                            mutate("rename_profile", ["id": editedProfile.id, "name": profileName])
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                    .disabled(profileName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                              (sheet == .create && version.isEmpty))
                }
            }
        }
        .padding(24)
        .frame(minWidth: 450)
        .alert(tr("Видалити акаунт?"), isPresented: Binding(
            get: { accountToRemove != nil },
            set: { if !$0 { accountToRemove = nil } }
        ), presenting: accountToRemove) { account in
            Button(tr("Видалити"), role: .destructive) {
                librarySheet = nil
                mutate("remove_account", ["id": account.id])
            }
            Button(tr("Скасувати"), role: .cancel) {}
        } message: { account in
            Text(account.name)
        }
    }

    private func jobRow(_ job: Job) -> some View {
        let targetName = job.instance_id.map { id in
            profiles.first { $0.id == id }?.name ?? id
        } ?? tr("Модпак")
        let statusLabel = InterfacePreferences.installLabel(job.status)
        let phaseLabel = InterfacePreferences.installLabel(job.phase)
        let showPhase = !["succeeded", "canceled"].contains(job.status)
            && !job.phase.isEmpty
            && phaseLabel != statusLabel
        let parts = showPhase ? [targetName, statusLabel, phaseLabel] : [targetName, statusLabel]
        return VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text(parts.joined(separator: " · "))
                    .frame(maxWidth: .infinity, alignment: .leading)
                if job.can_pause {
                    jobAction(job, job.paused ? "resume" : "pause", job.paused ? tr("Продовжити") : tr("Пауза"))
                }
                if job.can_cancel { jobAction(job, "cancel", tr("Скасувати")) }
                if ["failed", "interrupted"].contains(job.status) {
                    jobAction(job, "retry", tr("Повторити"))
                }
            }
            if let progress = job.progress { ProgressView(value: progress) }
            if let error = job.error { Text(error).font(.callout) }
            if ["failed", "interrupted", "canceled"].contains(job.status) {
                Button(tr("Діагностика")) { diagnosticsJob = job }
            }
        }
        .padding(.vertical, 4)
    }

    private func jobAction(_ job: Job, _ action: String, _ label: String) -> some View {
        Button(label) { mutate("job", ["id": job.id, "action": action]) }
            .disabled(busy)
    }

    @MainActor private func handleCoreEvent(_ event: CoreEvent) async {
        switch event {
        case let .job(data):
            guard let incoming = try? JSONDecoder().decode(Job.self, from: data) else { return }
            if let index = jobs.firstIndex(where: { $0.job_id == incoming.job_id }) {
                jobs[index] = incoming
            } else {
                jobs.insert(incoming, at: 0)
            }
            if ["succeeded", "failed", "canceled", "interrupted"].contains(incoming.status) {
                let targetName = incoming.instance_id.flatMap { id in
                    profiles.first { $0.id == id }?.name ?? id
                } ?? tr("Модпак")
                if incoming.status == "succeeded" {
                    SystemNotifications.notify(title: targetName, body: tr("Встановлення завершено."))
                } else if incoming.status == "failed" {
                    SystemNotifications.notify(title: targetName, body: incoming.error ?? tr("Помилка встановлення."))
                }
                await poll()
            }
        case .process, .instance:
            await poll()
        case let .log(instanceID):
            if !showDiscover && !showLibraryHome && tab == .log &&
               selectedID == instanceID && selectedLog == nil,
               let profile {
                await perform { try await loadLog(profile) }
            }
        }
    }

    @MainActor private func poll() async {
        guard !(await core.isSuspendedForUpdate) else { return }
        if busy {
            pendingRefresh = true
            return
        }
        pendingRefresh = false
        let revision = actionRevision
        defer { startingLibrary = false }
        do { try await refresh(pollRevision: revision) }
        catch {
            if actionRevision == revision && !Task.isCancelled { status = error.localizedDescription }
        }
    }

    @MainActor private func refresh(pollRevision: Int? = nil) async throws {
        let nextProfiles = try await core.call("library", as: [Profile].self)
        guard !Task.isCancelled, pollRevision == nil || pollRevision == actionRevision else { return }
        let wasPlaying = profiles.contains(where: \.running)
        let isPlaying = nextProfiles.contains(where: \.running)
        if isPlaying && !wasPlaying, nativePreferences?.hide_on_process_start == true,
           let window = NSApp.mainWindow {
            gameWindow = window
            window.miniaturize(nil)
        }
        if !isPlaying && wasPlaying {
            if nativePreferences?.refocus_on_game_close == true,
               let window = gameWindow ?? NSApp.mainWindow {
                window.deminiaturize(nil)
                NSApp.activate(ignoringOtherApps: true)
                window.makeKeyAndOrderFront(nil)
            }
            gameWindow = nil
        }
        if profiles != nextProfiles {
            profiles = nextProfiles
            appState.profiles = sortedProfiles
        }
        startingLibrary = false
        if selectedID != nil && profile == nil { returnToLibrary(); selectedID = nil }
        try await loadSelection()
        let nextJobs = try await core.call("queue", as: [Job].self)
        guard !Task.isCancelled, pollRevision == nil || pollRevision == actionRevision else { return }
        if jobs != nextJobs { jobs = nextJobs }
        refreshAccountsInBackground()
        refreshNetworkStatusInBackground()
    }

    @MainActor private func checkUpdateOnStartup() async {
        guard let reply = try? await core.call("check_update", as: UpdateCheckReply.self),
              let update = reply.available else { return }
        availableUpdate = update
        if promptedUpdateVersion != update.version {
            promptedUpdateVersion = update.version
            showUpdateBanner = true
        }
    }

    @MainActor private func triggerAppUpdate(_ update: AvailableUpdateInfo) {
        if SparkleUpdates.shared.isConfigured {
            Task {
                do { try await SparkleUpdates.shared.check(using: core) }
                catch { status = error.localizedDescription }
            }
        } else {
            NSWorkspace.shared.open(update.download_url)
        }
    }

    private func refreshNetworkStatusInBackground() {
        Task {
            guard let status = try? await core.call("network_status", as: NetworkStatus.self) else { return }
            await MainActor.run { isOffline = !status.online }
        }
    }

    private func refreshAccountsInBackground() {
        Task {
            guard let nextAccounts = try? await core.call("accounts", as: [Account].self) else { return }
            await MainActor.run {
                if accounts != nextAccounts { accounts = nextAccounts }
                if nextAccounts.first(where: \.selected)?.needs_reauth == true && status.isEmpty {
                    status = tr("Сесія Microsoft закінчилася або недоступна на цьому ПК. Увійдіть у Microsoft повторно.")
                }
            }
        }
    }

    @MainActor private func loadSelection() async throws {
        guard let profile else {
            cover = nil
            coverKey = nil
            log = ""
            logProfile = nil
            archivedLogs = []
            selectedLog = nil
            loadedTab = nil
            return
        }
        let requestedCoverKey = "\(profile.id)/\(profile.running)/\(profile.last_played ?? "")"
        if coverKey != requestedCoverKey {
            do {
                let path = try await core.call("cover", ["id": profile.id], as: String?.self)
                guard selectedID == profile.id else { return }
                cover = path.flatMap { NSImage(contentsOfFile: $0) }
                coverKey = requestedCoverKey
            } catch {
                guard selectedID == profile.id else { return }
            }
        }
        let requestedTab = tab
        let key = tabKey(profile, requestedTab)
        switch requestedTab {
        case .content where key != loadedTab:
            loadingTab = key
            defer { if loadingTab == key { loadingTab = nil } }
            let includePack = profile.is_modpack == true && showPackContent
            let request = ContentRequest(id: profile.id, include_pack: includePack)
            let entries = try await core.send(request, as: [ContentEntry].self)
            guard selectedID == profile.id, tab == requestedTab,
                  request.include_pack == (profile.is_modpack == true && showPackContent) else { return }
            content = entries
            loadedTab = key
        case .worlds where key != loadedTab:
            loadingTab = key
            defer { if loadingTab == key { loadingTab = nil } }
            let entries = try await core.call("worlds", ["id": profile.id], as: [WorldEntry].self)
            guard selectedID == profile.id, tab == requestedTab else { return }
            worlds = entries
            loadedTab = key
        case .screenshots where key != loadedTab:
            loadingTab = key
            defer { if loadingTab == key { loadingTab = nil } }
            let entries = try await core.call("screenshots", ["id": profile.id], as: [Screenshot].self)
            guard selectedID == profile.id, tab == requestedTab else { return }
            screenshots = entries
            selectedScreenshot = entries.first?.id ?? ""
            updateScreenshotPreview()
            loadedTab = key
        case .log:
            try await loadLog(profile)
        default:
            break
        }
    }

    @MainActor private func loadLog(_ profile: Profile) async throws {
        if logProfile != profile.id || logWasRunning != profile.running {
            let previous = logProfile == profile.id ? selectedLog : nil
            log = ""
            let entries = try await core.call("log_history", ["id": profile.id], as: [ArchivedLog].self)
            guard selectedID == profile.id, tab == .log else { return }
            archivedLogs = entries
            selectedLog = previous.flatMap { entries.contains($0) ? $0 : nil }
            displayedLog = nil
            logProfile = profile.id
            logWasRunning = profile.running
        }

        let source = selectedLog
        let output: String
        if let source {
            if source == displayedLog { return }
            output = try await core.call("read_log", [
                "id": profile.id, "kind": source.log_type, "filename": source.filename
            ], as: String.self)
        } else {
            output = try await core.call("log", ["id": profile.id], as: String.self)
        }
        if selectedID == profile.id, selectedLog == source {
            log = output
            displayedLog = source
            crashDiagnosis = nil
            uploadedLogURL = nil
            if source?.log_type == "CrashReport" && !output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                let req = LogTargetRequest(method: "analyze_crash", id: profile.id, kind: source?.log_type, filename: source?.filename)
                if let diagnosis = try? await core.send(req, as: CrashDiagnosis.self) {
                    crashDiagnosis = diagnosis
                }
            }
        }
    }

    private var filteredLogText: String {
        let query = logSearch.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty || logLevel != "all" else { return log }
        return log.split(separator: "\n", omittingEmptySubsequences: false).filter { line in
            let text = String(line)
            if !query.isEmpty && !text.localizedCaseInsensitiveContains(query) { return false }
            switch logLevel {
            case "info": return text.localizedCaseInsensitiveContains("/INFO") || text.localizedCaseInsensitiveContains("[INFO]")
            case "warn": return text.localizedCaseInsensitiveContains("/WARN") || text.localizedCaseInsensitiveContains("[WARN")
            case "error": return text.localizedCaseInsensitiveContains("/ERROR")
                || text.localizedCaseInsensitiveContains("/FATAL")
                || text.localizedCaseInsensitiveContains("Exception")
            default: return true
            }
        }.joined(separator: "\n")
    }

    private func bumpProfileMemory(_ profile: Profile) {
        struct LaunchValues: Decodable { let memory: String?; let java: String? }
        Task {
            await perform {
                let current = try await core.call("profile_launch_settings", ["id": profile.id], as: LaunchValues.self)
                let base = UInt32(current.memory ?? "") ?? 3072
                let next = base + 1024
                _ = try await core.call("save_profile_launch_settings", [
                    "id": profile.id,
                    "memory": String(next),
                    "java": current.java ?? ""
                ], as: EmptyReply.self)
                status = tr("Пам’ять профілю збільшено до {0} МіБ.", String(next))
            }
        }
    }

    private func analyzeCurrentLog(_ profile: Profile) {
        let source = selectedLog
        Task {
            await perform {
                let req = LogTargetRequest(method: "analyze_crash", id: profile.id, kind: source?.log_type, filename: source?.filename)
                crashDiagnosis = try await core.send(req, as: CrashDiagnosis.self)
            }
        }
    }

    private func uploadCurrentLog(_ profile: Profile) {
        let source = selectedLog
        Task {
            await perform {
                let req = LogTargetRequest(method: "upload_log", id: profile.id, kind: source?.log_type, filename: source?.filename)
                let res = try await core.send(req, as: LogUploadResult.self)
                uploadedLogURL = res.url
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(res.url.absoluteString, forType: .string)
                status = tr("Посилання на лог скопійовано: {0}", res.url.absoluteString)
            }
        }
    }

    private func handleFileDrop(_ providers: [NSItemProvider]) -> Bool {
        var handled = false
        for provider in providers where provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            handled = true
            provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                let url: URL? = if let data = item as? Data {
                    URL(dataRepresentation: data, relativeTo: nil)
                } else {
                    item as? URL
                }
                guard let url else { return }
                Task { @MainActor in
                    switch url.pathExtension.lowercased() {
                    case "mrpack":
                        requestPackImport(url)
                    case "jar":
                        if let profile, !profile.running && !profile.quarantined {
                            mutate("add_content", ["id": profile.id, "path": url.path, "kind": "mod"], message: tr("Файл додано до профілю."))
                        } else {
                            status = tr("Виберіть зупинений профіль, щоб додати файл.")
                        }
                    case "zip":
                        if let profile, !profile.running && !profile.quarantined {
                            droppedZipURL = url
                        } else {
                            status = tr("Виберіть зупинений профіль, щоб додати файл.")
                        }
                    case "png":
                        droppedSkinURL = url
                    default:
                        break
                    }
                }
            }
        }
        return handled
    }

    @MainActor private func perform(_ action: () async throws -> Void) async {
        guard !busy else { return }
        actionRevision += 1
        busy = true
        defer {
            busy = false
            if pendingRefresh {
                pendingRefresh = false
                Task { await poll() }
            }
        }
        do { try await action() } catch { status = error.localizedDescription }
    }

    private func mutate(_ method: String, _ values: [String: String], message: String = "") {
        Task {
            await perform {
                if method == "play" || method == "open_world" { status = tr("Готуємо Minecraft…") }
                _ = try await core.call(method, values, as: EmptyReply.self)
                loadedTab = nil
                status = message
                try await refresh()
            }
        }
    }

    private func importPack() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(filenameExtension: "mrpack") ?? .data]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        requestPackImport(url)
    }

    private func requestPackImport(_ url: URL) {
        if nativePreferences?.warn_on_unknown_modpacks != false {
            pendingPack = url
        } else {
            mutate("import", ["path": url.path], message: tr("Модпак додано до черги."))
        }
    }

    private func beginMicrosoft() {
        Task {
            await perform {
                let url = try await core.call("begin_login", as: URL.self)
                loginURL = url
                showMicrosoft = true
            }
        }
    }

    private func completeMicrosoft(_ code: String?, _ oauthError: String?) {
        guard let code else {
            showMicrosoft = false
            if let oauthError, !oauthError.isEmpty { status = oauthError }
            return
        }
        loginURL = nil
        showMicrosoft = false
        Task {
            do {
                _ = try await core.call("finish_login", ["code": code], as: EmptyReply.self)
                accounts = try await core.call("accounts", as: [Account].self)
                status = tr("Вхід у Microsoft виконано.")
            } catch { status = error.localizedDescription }
        }
    }

    private func cancelMicrosoft() {
        guard loginURL != nil else { return }
        loginURL = nil
        Task {
            do { _ = try await core.call("cancel_login", as: EmptyReply.self) }
            catch { status = error.localizedDescription }
        }
    }
}

private struct MicrosoftWebView: NSViewRepresentable {
    let url: URL
    let complete: (String?, String?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(complete: complete) }

    func makeNSView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let web = WKWebView(frame: .zero, configuration: configuration)
        web.navigationDelegate = context.coordinator
        web.load(URLRequest(url: url))
        return web
    }

    func updateNSView(_ web: WKWebView, context: Context) {}

    final class Coordinator: NSObject, WKNavigationDelegate {
        let complete: (String?, String?) -> Void

        init(complete: @escaping (String?, String?) -> Void) { self.complete = complete }

        private static func isAllowedOAuthURL(_ url: URL) -> Bool {
            guard url.scheme == "https", let host = url.host?.lowercased() else { return false }
            let allowed = [
                "login.live.com", "login.microsoftonline.com", "account.live.com",
                "account.microsoft.com", "sisu.xboxlive.com", "login.microsoft.com",
                "msftauth.net", "msauth.net", "aadcdn.msftauth.net", "aadcdn.msauth.net",
                "logincdn.msauth.net", "logincdn.msftauth.net"
            ]
            return allowed.contains { host == $0 || host.hasSuffix("." + $0) }
        }

        func webView(
            _ webView: WKWebView,
            decidePolicyFor navigationAction: WKNavigationAction,
            decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
        ) {
            guard let url = navigationAction.request.url, Self.isAllowedOAuthURL(url) else {
                decisionHandler(.cancel)
                return
            }
            guard url.host?.lowercased() == "login.live.com",
                  url.path == "/oauth20_desktop.srf" else {
                decisionHandler(.allow)
                return
            }
            let queryItems = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems
            let code = queryItems?.first { $0.name == "code" }?.value
            let oauthError = code == nil
                ? (queryItems?.first { $0.name == "error_description" }?.value
                    ?? queryItems?.first { $0.name == "error" }?.value)
                : nil
            decisionHandler(.cancel)
            complete(code, oauthError)
        }
    }
}
