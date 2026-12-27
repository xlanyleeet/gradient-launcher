import AppKit
import SwiftUI

private struct LaunchSettings: Codable, Equatable {
    var memory_mib: UInt32
    var fullscreen: Bool
    var width: UInt16
    var height: UInt16
    var arguments: [String]
    var discord_rpc: Bool? = nil
    var system_memory_mib: UInt64? = nil
    var recommended_memory_mib: UInt32? = nil
}

private struct SaveLaunchSettings: Encodable {
    let method = "save_launch_settings"
    let values: LaunchSettings
}

struct LaunchSettingsView: View {
    let core: CoreClient
    @AppStorage(InterfacePreferences.themeKey) private var theme = "system"
    @AppStorage(InterfacePreferences.languageKey) private var language = "uk"
    @AppStorage("interface.sidebarProfiles") private var sidebarLimit = 6

    private struct UpdateInfo: Decodable {
        struct Release: Decodable {
            let version: String
            let download_url: URL
        }
        let installed: String
        let available: Release?
    }

    private struct WhatsNewInfo: Decodable {
        let version: String
        let date: String?
        let body: String
        let url: URL?
    }

    @State private var memory = ""
    @State private var width = ""
    @State private var height = ""
    @State private var fullscreen = false
    @State private var arguments = ""
    @State private var loaded = false
    @State private var busy = false
    /// Що вже записано: завантажені значення не зберігаємо ще раз.
    @State private var saved: LaunchSettings?
    /// Затримка автозбереження після останньої зміни.
    @State private var saveTask: Task<Void, Never>?
    /// Останнє розпочате збереження: наступне чекає на нього, щоб записи не переплутались.
    @State private var activeSave: Task<Void, Never>?
    @State private var status = ""
    // Текст останньої помилки: лише він показується червоним, а не будь-який статус.
    @State private var failure = ""
    @State private var showJava = false
    @State private var updateInfo: UpdateInfo?
    @State private var updateError: String?
    @State private var checkingUpdate = false
    @State private var whatsNew: WhatsNewInfo?
    @State private var whatsNewError: String?
    @State private var loadingWhatsNew = false
    @State private var discordPresence: Bool?
    @State private var savingDiscordPresence = false
    @State private var discordError: String?
    @State private var systemMemoryMib: UInt64?
    @State private var recommendedMemoryMib: UInt32?
    @State private var copiedAddress = false

    private struct SetDiscordPresence: Encodable {
        let method = "set_discord_presence"
        let enabled: Bool
    }

    private var values: LaunchSettings? {
        guard let memory = UInt32(memory), memory > 0,
              let width = UInt16(width), width > 0,
              let height = UInt16(height), height > 0 else { return nil }
        return LaunchSettings(memory_mib: memory, fullscreen: fullscreen, width: width, height: height,
                              arguments: arguments.components(separatedBy: .newlines).filter { !$0.isEmpty })
    }

    var body: some View {
        TabView {
            Tab(LocalizedStringKey(tr("Вигляд і мова")), systemImage: "paintbrush") {
                appearanceSettings
            }
            Tab(LocalizedStringKey(tr("Запуск")), systemImage: "play.circle") {
                gameSettings
            }
            Tab(LocalizedStringKey(tr("Поведінка")), systemImage: "slider.horizontal.3") {
                NativePreferencesView(core: core)
            }
            Tab(LocalizedStringKey(tr("Сховище й діагностика")), systemImage: "internaldrive") {
                StoragePreferencesView(core: core)
            }
            Tab(LocalizedStringKey(tr("Інтеграції")), systemImage: "puzzlepiece.extension") {
                integrationSettings
            }
            Tab(LocalizedStringKey(tr("Оновлення Gradient")), systemImage: "arrow.down.circle") {
                updateSettings
            }
        }
        .frame(width: 720, height: 530)
        .task { if !loaded { await load() } }
        .sheet(isPresented: $showJava) { JavaRuntimesView(core: core) }
    }

    private var appearanceSettings: some View {
        Form {
            Section(tr("Вигляд і мова")) {
                Stepper("\(tr("Профілів у бічній панелі")) · \(sidebarLimit)", value: $sidebarLimit, in: 1...30)
                Picker(tr("Тема"), selection: $theme) {
                    Text(tr("Системна")).tag("system")
                    Text(tr("Світла")).tag("light")
                    Text(tr("Темна")).tag("dark")
                }
                Picker(tr("Мова"), selection: $language) {
                    Text(verbatim: "Українська").tag("uk")
                    Text(verbatim: "English").tag("en")
                }
            }
        }
        .formStyle(.grouped)
    }

    private var gameSettings: some View {
        Form {
            Section(tr("Пам’ять і вікно гри")) {
                TextField(tr("Максимум пам’яті (МіБ)"), text: $memory)
                if let systemMemoryMib, let recommendedMemoryMib {
                    HStack {
                        Text(tr("ОЗП системи: {0} МіБ · Рекомендовано: {1} МіБ",
                                String(systemMemoryMib), String(recommendedMemoryMib)))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button(tr("Рекомендовано")) { memory = String(recommendedMemoryMib) }
                    }
                }
                Toggle(tr("На весь екран"), isOn: $fullscreen)
                TextField(tr("Ширина (пкс)"), text: $width)
                TextField(tr("Висота (пкс)"), text: $height)
            }
            Section("Java") {
                Button(tr("Інсталяції Java…")) { showJava = true }
            }
            Section(tr("Аргументи JVM")) {
                Menu(tr("Пресет JVM")) {
                    Button(tr("Застосувати G1GC")) { arguments = "-XX:+UseG1GC" }
                    Button(tr("Застосувати ZGC (Java 21+)")) { arguments = "-XX:+UseZGC" }
                    Button(tr("Застосувати Shenandoah (сумісна Java)")) { arguments = "-XX:+UseShenandoahGC" }
                    Button(tr("Очистити аргументи JVM")) { arguments = "" }
                }
                TextEditor(text: $arguments)
                    .font(.system(.body, design: .monospaced))
                    .frame(minHeight: 90)
                    .accessibilityLabel(Text(tr("Аргументи JVM")))
                Text(tr("Один аргумент на рядок.")).font(.caption).foregroundStyle(.secondary)
            }
            if !loaded && !busy && !status.isEmpty {
                Button(tr("Спробувати знову")) { Task { await load() } }
            }
            if loaded && values == nil {
                Text(tr("Пам’ять, ширина й висота мають бути додатними числами.")).foregroundStyle(.red)
            } else if !status.isEmpty {
                Text(status).foregroundStyle(status == failure ? Color.red : Color.secondary)
            }
        }
        .formStyle(.grouped)
        .onChange(of: memory) { _, _ in scheduleAutoSave() }
        .onChange(of: width) { _, _ in scheduleAutoSave() }
        .onChange(of: height) { _, _ in scheduleAutoSave() }
        .onChange(of: fullscreen) { _, _ in scheduleAutoSave() }
        .onChange(of: arguments) { _, _ in scheduleAutoSave() }
        .onDisappear {
            if saveTask != nil { save() }
        }
    }

    private var integrationSettings: some View {
        Form {
            Section("Discord") {
                Toggle("Discord Rich Presence", isOn: Binding(
                    get: { discordPresence == true },
                    set: { enabled in Task { await saveDiscordPresence(enabled) } }
                ))
                .disabled(discordPresence == nil || savingDiscordPresence)
                Text(tr("Показувати в Discord, коли відкрито лаунчер або запущено профіль Minecraft."))
                    .foregroundStyle(.secondary)
                if let discordError {
                    Text(discordError)
                } else if loaded && discordPresence == nil {
                    Text(tr("Для Discord Rich Presence потрібне оновлення ядра."))
                }
            }
        }
        .formStyle(.grouped)
    }

    @MainActor private func saveDiscordPresence(_ enabled: Bool) async {
        guard let previous = discordPresence, previous != enabled, !savingDiscordPresence else { return }
        savingDiscordPresence = true
        discordError = nil
        discordPresence = enabled
        defer { savingDiscordPresence = false }
        do {
            _ = try await core.send(SetDiscordPresence(enabled: enabled), as: EmptyReply.self)
        } catch {
            discordPresence = previous
            discordError = error.localizedDescription
        }
    }

    private var updateSettings: some View {
        let appVersion = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "—"
        return Form {
            Section(tr("Про програму")) {
                DisclosureGroup {
                    HStack(spacing: 10) {
                        Button(tr("Перевірити оновлення")) { Task { await checkForUpdate() } }
                            .disabled(checkingUpdate)
                        if let repoURL = URL(string: "https://github.com/xlanyleeet/gradient-launcher"),
                           SafeURL.isAllowedExternal(repoURL) {
                            Link(tr("Репозиторій GitHub"), destination: repoURL)
                        }
                        Spacer()
                    }
                    .padding(.vertical, 4)
                    if checkingUpdate {
                        ProgressView(tr("Перевіряємо оновлення…")).controlSize(.small)
                    } else if let updateInfo {
                        Text(tr("Встановлено {0}.", String(describing: updateInfo.installed)))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        if let release = updateInfo.available,
                           SafeURL.isAllowedExternal(release.download_url) {
                            Link(tr("Завантажити {0}", String(describing: release.version)), destination: release.download_url)
                        } else if updateInfo.available == nil {
                            Text(tr("Новішого релізу для цієї платформи немає."))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    } else if let updateError {
                        Text(updateError)
                            .font(.caption)
                            .foregroundStyle(.red)
                    }
                } label: {
                    HStack(spacing: 12) {
                        Image(nsImage: NSApp.applicationIconImage)
                            .resizable()
                            .frame(width: 28, height: 28)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Gradient Launcher").fontWeight(.semibold)
                            Text("Gradient Native").font(.caption).foregroundStyle(.secondary)
                        }
                        Spacer()
                        Text(tr("Версія {0}", appVersion))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 4)
                }
            }
            Section(tr("Інші проєкти")) {
                HStack(spacing: 12) {
                    if let img = bundledImage("GradientMC") {
                        Image(nsImage: img)
                            .resizable()
                            .scaledToFill()
                            .frame(width: 28, height: 28)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text("gradient-mc").fontWeight(.semibold)
                        Text(tr("Сервер мініігор · gg.gradient-mc.com"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button(copiedAddress ? tr("Скопійовано") : tr("Копіювати IP")) {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString("gg.gradient-mc.com", forType: .string)
                        copiedAddress = true
                        Task {
                            try? await Task.sleep(for: .seconds(2))
                            copiedAddress = false
                        }
                    }
                    if let site = URL(string: "https://gradient-mc.com/"),
                       SafeURL.isAllowedExternal(site) {
                        Link(tr("Сайт"), destination: site)
                    }
                }
                .padding(.vertical, 2)

                HStack(spacing: 12) {
                    if let img = bundledImage("GradientMonitoring") {
                        Image(nsImage: img)
                            .resizable()
                            .scaledToFill()
                            .frame(width: 28, height: 28)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Gradient Monitoring").fontWeight(.semibold)
                        Text(tr("Моніторинг майнкрафт проєктів"))
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    if let site = URL(string: "https://monitoring.gradient-mc.com/"),
                       SafeURL.isAllowedExternal(site) {
                        Link(tr("Відкрити"), destination: site)
                    }
                }
                .padding(.vertical, 2)
            }
            Section(tr("Що нового")) {
                if let whatsNew {
                    HStack {
                        Text(whatsNew.version).fontWeight(.semibold)
                        if let date = whatsNew.date, !date.isEmpty {
                            Text("· \(date)").foregroundStyle(.secondary)
                        }
                        Spacer()
                        if let releaseURL = whatsNew.url,
                           SafeURL.isAllowedExternal(releaseURL) {
                            Link(tr("Релізи на GitHub"), destination: releaseURL)
                        }
                    }
                    ProjectDescription(whatsNew.body)
                } else if loadingWhatsNew {
                    ProgressView().controlSize(.small)
                } else if let whatsNewError {
                    VStack(alignment: .leading, spacing: 8) {
                        Text(whatsNewError)
                            .font(.caption)
                            .foregroundStyle(.red)
                        Button(tr("Спробувати знову")) {
                            Task { await loadWhatsNew() }
                        }
                        .controlSize(.small)
                    }
                } else {
                    ProgressView().controlSize(.small)
                }
            }
        }
        .formStyle(.grouped)
        .task {
            if whatsNew == nil && !loadingWhatsNew {
                await loadWhatsNew()
            }
        }
    }

    @MainActor private func loadWhatsNew() async {
        guard !loadingWhatsNew else { return }
        loadingWhatsNew = true
        whatsNewError = nil
        defer { loadingWhatsNew = false }
        do {
            whatsNew = try await core.call("whats_new", as: WhatsNewInfo.self)
        } catch {
            whatsNewError = error.localizedDescription
        }
    }

    private func bundledImage(_ name: String) -> NSImage? {
        Bundle.appResourceURL(forResource: name, withExtension: "png")
            .flatMap { NSImage(contentsOf: $0) }
    }

    @MainActor private func checkForUpdate() async {
        guard !checkingUpdate else { return }
        checkingUpdate = true
        updateInfo = nil
        updateError = nil
        defer { checkingUpdate = false }
        do {
            if SparkleUpdates.shared.isConfigured {
                try await SparkleUpdates.shared.check(using: core)
            } else {
                updateInfo = try await core.call("check_update", as: UpdateInfo.self)
            }
        } catch {
            updateError = error.localizedDescription
        }
    }

    @MainActor private func load() async {
        busy = true
        defer { busy = false }
        do {
            let settings = try await core.call("launch_settings", as: LaunchSettings.self)
            memory = String(settings.memory_mib)
            systemMemoryMib = settings.system_memory_mib
            recommendedMemoryMib = settings.recommended_memory_mib
            width = String(settings.width)
            height = String(settings.height)
            fullscreen = settings.fullscreen
            if !savingDiscordPresence { discordPresence = settings.discord_rpc }
            arguments = settings.arguments.joined(separator: "\n")
            saved = LaunchSettings(memory_mib: settings.memory_mib, fullscreen: settings.fullscreen,
                                   width: settings.width, height: settings.height,
                                   arguments: settings.arguments.filter { !$0.isEmpty })
            loaded = true
            status = ""
        } catch {
            failure = error.localizedDescription
            status = failure
        }
    }

    @MainActor private func scheduleAutoSave() {
        saveTask?.cancel()
        saveTask = nil
        guard loaded, let values, values != saved else { return }
        saveTask = Task {
            try? await Task.sleep(for: .milliseconds(800))
            guard !Task.isCancelled else { return }
            save()
        }
    }

    /// Запам’ятовує значення форми одразу, тому збереження завершиться і після закриття вікна.
    @MainActor private func save() {
        saveTask?.cancel()
        saveTask = nil
        guard loaded, let values, values != saved else { return }
        saved = values
        let previousSave = activeSave
        activeSave = Task { @MainActor in
            await previousSave?.value
            do {
                _ = try await core.send(SaveLaunchSettings(values: values), as: EmptyReply.self)
                status = tr("Налаштування збережено.")
            } catch {
                // Наступна зміна спробує зберегти ще раз.
                saved = nil
                failure = error.localizedDescription
                status = failure
            }
        }
    }
}
