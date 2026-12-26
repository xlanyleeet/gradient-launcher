import AppKit
import SwiftUI
import UniformTypeIdentifiers

extension LauncherView {
    func beginCreateProfile() {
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

    func reloadGameVersions(_ snapshots: Bool) {
        Task {
            do {
                let list = try await core.send(GameVersionsRequest(include_snapshots: snapshots), as: [String].self)
                versions = list
                if !list.contains(version) { version = list.first ?? "" }
                reloadLoaderVersions()
            } catch { status = error.localizedDescription }
        }
    }

    func reloadLoaderVersions() {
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

    func showAccounts() {
        Task {
            await perform {
                accounts = try await core.call("accounts", as: [Account].self)
                accountToRemove = nil
                librarySheet = .accounts
            }
        }
    }


    @ViewBuilder func libraryEditor(_ sheet: LibrarySheet) -> some View {
        VStack(alignment: .leading, spacing: 16) {
            if sheet == .accounts {
                Text(tr("Акаунти Minecraft")).font(.title2.bold())
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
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
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 280)
                Button(tr("Готово")) { librarySheet = nil }
                    .keyboardShortcut(.cancelAction)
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
                            Text("Horizon (Rust)").tag("horizon")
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
                                    showAppToast(tr("Профіль додано до черги."))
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


    @MainActor func handleCoreEvent(_ event: CoreEvent) async {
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
                    profiles.first { $0.id == id }?.name ?? tr("Завдання встановлення")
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
            scheduleLiveLogRefresh(instanceID)
        }
    }

    /// Оновлює живий лог у фоні, без `perform`: інакше кнопки ігнорували б кліки,
    /// поки гра пише в лог. Події під час очікування об’єднуються в одне оновлення.
    @MainActor func scheduleLiveLogRefresh(_ instanceID: String) {
        guard liveLogRefresh == nil else { return }
        liveLogRefresh = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(150))
            liveLogRefresh = nil
            guard !showDiscover, !showLibraryHome, tab == .log,
                  selectedID == instanceID, selectedLog == nil, let profile else { return }
            do { try await loadLog(profile) } catch { handleError(error) }
        }
    }

    @MainActor func handleError(_ error: Error) {
        if error is CoreLockedError {
            isCoreLocked = true
            coreLockedMessage = error.localizedDescription
        } else {
            status = error.localizedDescription
        }
    }

    @MainActor func poll() async {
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
            if actionRevision == revision && !Task.isCancelled { handleError(error) }
        }
    }

    @MainActor func refresh(pollRevision: Int? = nil) async throws {
        let nextProfiles = try await core.call("library", as: [Profile].self)
        isCoreLocked = false
        coreLockedMessage = ""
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

    @MainActor func checkUpdateOnStartup() async {
        guard let reply = try? await core.call("check_update", as: UpdateCheckReply.self),
              let update = reply.available else { return }
        availableUpdate = update
        if promptedUpdateVersion != update.version {
            promptedUpdateVersion = update.version
            showUpdateBanner = true
        }
    }

    @MainActor func triggerAppUpdate(_ update: AvailableUpdateInfo) {
        if SparkleUpdates.shared.isConfigured {
            Task {
                do { try await SparkleUpdates.shared.check(using: core) }
                catch { handleError(error) }
            }
        } else if SafeURL.isAllowedExternal(update.download_url) {
            NSWorkspace.shared.open(update.download_url)
        }
    }

    func refreshNetworkStatusInBackground() {
        networkStatusTask?.cancel()
        networkStatusTask = Task {
            guard let status = try? await core.call("network_status", as: NetworkStatus.self),
                  !Task.isCancelled else { return }
            await MainActor.run { isOffline = !status.online }
        }
    }

    func refreshAccountsInBackground() {
        accountsRefreshTask?.cancel()
        accountsRefreshTask = Task {
            guard let nextAccounts = try? await core.call("accounts", as: [Account].self),
                  !Task.isCancelled else { return }
            await MainActor.run {
                if accounts != nextAccounts { accounts = nextAccounts }
                if nextAccounts.first(where: \.selected)?.needs_reauth == true && status.isEmpty && statusVisible {
                    status = tr("Сесія Microsoft закінчилася або недоступна на цьому ПК. Увійдіть у Microsoft повторно.")
                }
            }
        }
    }

    @MainActor func loadSelection() async throws {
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

    @MainActor func loadLog(_ profile: Profile) async throws {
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

    var filteredLogText: String {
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

    func bumpProfileMemory(_ profile: Profile) {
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
                showAppToast(tr("Пам’ять профілю збільшено до {0} МіБ.", String(next)))
            }
        }
    }

    func analyzeCurrentLog(_ profile: Profile) {
        let source = selectedLog
        Task {
            await perform {
                let req = LogTargetRequest(method: "analyze_crash", id: profile.id, kind: source?.log_type, filename: source?.filename)
                crashDiagnosis = try await core.send(req, as: CrashDiagnosis.self)
            }
        }
    }

    func uploadCurrentLog(_ profile: Profile) {
        let source = selectedLog
        Task {
            await perform {
                let req = LogTargetRequest(method: "upload_log", id: profile.id, kind: source?.log_type, filename: source?.filename)
                let res = try await core.send(req, as: LogUploadResult.self)
                uploadedLogURL = res.url
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(res.url.absoluteString, forType: .string)
                showAppToast(tr("Посилання на лог скопійовано: {0}", res.url.absoluteString))
            }
        }
    }

    // Останній відкритий профіль лишається вибраним і на інших сторінках,
    // тому файл додається, лише коли видно сторінку самого профілю.
    @MainActor func dropTargetProfile() -> Profile? {
        guard !showLibraryHome, !showDiscover, !showDownloads, !skinSettings else {
            showAppToast(tr("Відкрийте профіль, щоб додати .jar або .zip."), .warning)
            return nil
        }
        guard let profile, !profile.running && !profile.quarantined else {
            showAppToast(tr("Виберіть зупинений профіль, щоб додати файл."), .warning)
            return nil
        }
        return profile
    }

    func handleFileDrop(_ providers: [NSItemProvider]) -> Bool {
        let fileProviders = providers.filter { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }
        guard !fileProviders.isEmpty else { return false }
        Task { @MainActor in
            for provider in fileProviders {
                let url: URL? = await withCheckedContinuation { continuation in
                    provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                        let resolved: URL? = if let data = item as? Data {
                            URL(dataRepresentation: data, relativeTo: nil)
                        } else {
                            item as? URL
                        }
                        continuation.resume(returning: resolved)
                    }
                }
                guard let url else { continue }
                switch url.pathExtension.lowercased() {
                case "mrpack":
                    requestPackImport(url)
                case "jar":
                    if let profile = dropTargetProfile() {
                        await perform {
                            _ = try await core.call(
                                "add_content",
                                ["id": profile.id, "path": url.path, "kind": "mod"],
                                as: EmptyReply.self
                            )
                            try await refresh()
                            showAppToast(tr("Файл додано до профілю."))
                        }
                    }
                case "zip":
                    if dropTargetProfile() != nil {
                        droppedZipURL = url
                    }
                case "png":
                    droppedSkinURL = url
                default:
                    break
                }
            }
        }
        return true
    }

    @MainActor func perform(_ action: () async throws -> Void) async {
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
        do { try await action() } catch { handleError(error) }
    }

    func mutate(_ method: String, _ values: [String: String], message: String = "") {
        Task {
            await perform {
                let targetID = values["id"]
                if method == "play" {
                    preparingProfileID = targetID
                    status = ""
                } else if method == "stop" {
                    stoppingProfileID = targetID
                    status = ""
                } else if method == "open_world" {
                    showAppToast(tr("Готуємо Minecraft…"), .info)
                }
                defer {
                    if preparingProfileID == targetID { preparingProfileID = nil }
                    if stoppingProfileID == targetID { stoppingProfileID = nil }
                }
                _ = try await core.call(method, values, as: EmptyReply.self)
                loadedTab = nil
                status = ""
                if !message.isEmpty { showAppToast(message) }
                if preparingProfileID == targetID { preparingProfileID = nil }
                if stoppingProfileID == targetID { stoppingProfileID = nil }
                try await refresh()
            }
        }
    }

    func importPack() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(filenameExtension: "mrpack") ?? .data]
        guard panel.runModal() == .OK, let url = panel.url else { return }
        requestPackImport(url)
    }

    func requestPackImport(_ url: URL) {
        if nativePreferences?.warn_on_unknown_modpacks != false {
            pendingPack = url
        } else {
            mutate("import", ["path": url.path], message: tr("Модпак додано до черги."))
        }
    }

    func beginMicrosoft() {
        Task {
            await perform {
                let url = try await core.call("begin_login", as: URL.self)
                loginURL = url
                showMicrosoft = true
            }
        }
    }

    func completeMicrosoft(_ code: String?, _ oauthError: String?) {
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
                showAppToast(tr("Вхід у Microsoft виконано."))
            } catch { status = error.localizedDescription }
        }
    }

    func cancelMicrosoft() {
        guard loginURL != nil else { return }
        loginURL = nil
        Task {
            do { _ = try await core.call("cancel_login", as: EmptyReply.self) }
            catch { status = error.localizedDescription }
        }
    }
}
